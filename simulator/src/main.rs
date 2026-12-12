extern crate alloc;
extern crate filascan_formats as formats;

use std::{
    cell::RefCell,
    io::{self, BufRead, Write},
    rc::Rc,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use slint::{
    ComponentHandle, LogicalPosition, ModelRc, PhysicalSize, PlatformError, Rgb8Pixel,
    SharedPixelBuffer, VecModel,
    platform::{
        self, Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

mod fixtures;
mod model;
#[path = "../../core/src/spool.rs"]
mod spool;
#[path = "../../core/src/app/spool_view.rs"]
mod spool_view;
// This module is independent of the embedded reader drivers.
#[path = "../../shared/src/type2.rs"]
#[allow(dead_code)]
mod type2;
#[cfg(test)]
mod ui_tests;

use model::{Fault, Mode, Model, Spool, Tag};

slint::include_modules!();

const WIDTH: u32 = 480;
const HEIGHT: u32 = 320;

struct SoftwarePlatform(Rc<MinimalSoftwareWindow>);

impl Platform for SoftwarePlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
enum Action {
    Snapshot,
    Tag { value: Tag },
    Mode { value: Mode },
    Fault { value: Fault },
    Tap { x: f32, y: f32 },
    Reset,
}

#[derive(Serialize)]
struct Snapshot {
    frame: String,
    message: String,
    mode: Mode,
    fault: Fault,
    tag: Tag,
    written: bool,
    bound: bool,
    scanned_spool_id: Option<u64>,
    bound_spool_id: Option<u64>,
    image_loaded: bool,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let display = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    platform::set_platform(Box::new(SoftwarePlatform(display.clone())))?;
    let view = AppWindow::new()?;
    let model = Rc::new(RefCell::new(Model::default()));
    connect(&view, &model);
    let state = view.global::<ReaderState>();
    state.set_german(true);
    state.set_reader_available(true);
    state.set_current_version("Simulator".into());
    state.set_locations(ModelRc::new(VecModel::from(vec![
        LocationChoice {
            id: 1,
            name: "Regal A2".into(),
        },
        LocationChoice {
            id: 2,
            name: "Regal C1".into(),
        },
    ])));
    scan(&state, &mut model.borrow_mut());
    display.set_size(PhysicalSize::new(WIDTH, HEIGHT));
    view.show()?;

    let mut output = io::stdout().lock();
    let mut pixels = SharedPixelBuffer::<Rgb8Pixel>::new(WIDTH, HEIGHT);
    for line in io::stdin().lock().lines() {
        match serde_json::from_str::<Action>(&line?) {
            Ok(action) => {
                apply_action(action, &view, &state, &model);
                platform::update_timers_and_animations();
                view.window().request_redraw();
                display.draw_if_needed(|renderer| {
                    renderer.render(pixels.make_mut_slice(), WIDTH as usize);
                });
                let model = model.borrow();
                let message = if state.get_tag_dialog() || state.get_spool_picker() {
                    state.get_tag_prompt()
                } else {
                    state.get_status_text()
                };
                serde_json::to_writer(
                    &mut output,
                    &Snapshot {
                        frame: encode_frame(&pixels)?,
                        message: message.to_string(),
                        mode: model.mode,
                        fault: model.fault,
                        tag: model.tag,
                        written: model.written(),
                        bound: model.bound_spool().is_some(),
                        scanned_spool_id: model.scanned_spool().map(Spool::id),
                        bound_spool_id: model.bound_spool().map(Spool::id),
                        image_loaded: state.get_has_spool() && state.get_has_spool_image(),
                    },
                )?;
            }
            Err(error) => serde_json::to_writer(
                &mut output,
                &serde_json::json!({ "error": error.to_string() }),
            )?,
        }
        writeln!(output)?;
        output.flush()?;
    }
    Ok(())
}

fn encode_frame(pixels: &SharedPixelBuffer<Rgb8Pixel>) -> Result<String, png::EncodingError> {
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, WIDTH, HEIGHT);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_compression(png::Compression::Fast);
    encoder
        .write_header()?
        .write_image_data(pixels.as_bytes())?;
    Ok(STANDARD.encode(png))
}

fn apply_action(action: Action, view: &AppWindow, state: &ReaderState, model: &RefCell<Model>) {
    match action {
        Action::Snapshot => {}
        Action::Fault { value } => model.borrow_mut().fault = value,
        Action::Mode { value } => {
            let mut model = model.borrow_mut();
            model.mode = value;
            if value != Mode::Offline {
                model.sync_locations();
            }
            if value != Mode::Online {
                state.set_spool_picker(false);
            }
            scan(state, &mut model);
        }
        Action::Tag { value } => {
            let mut model = model.borrow_mut();
            if model.tag != value {
                state.set_choosing_location(false);
            }
            model.tag = value;
            scan(state, &mut model);
        }
        Action::Tap { x, y }
            if (0.0..WIDTH as f32).contains(&x) && (0.0..HEIGHT as f32).contains(&y) =>
        {
            let position = LogicalPosition::new(x, y);
            let button = PointerEventButton::Left;
            view.window()
                .dispatch_event(WindowEvent::PointerMoved { position });
            view.window()
                .dispatch_event(WindowEvent::PointerPressed { position, button });
            view.window()
                .dispatch_event(WindowEvent::PointerReleased { position, button });
        }
        Action::Tap { .. } => {}
        Action::Reset => {
            let mut model = model.borrow_mut();
            *model = Model::default();
            state.set_choosing_location(false);
            state.set_update_page_visible(false);
            close_dialog(state, &mut model);
        }
    }
}

fn scan(state: &ReaderState, model: &mut Model) {
    let nfc = model.mode == Mode::Online;
    state.set_filaman_offline(model.mode == Mode::Offline);
    state.set_can_choose_tag_spool(nfc);
    state.set_can_write_spool(nfc);
    if state.get_tag_dialog() {
        let (message, confirm) = model.preview();
        state.set_tag_prompt(message.into());
        state.set_tag_can_confirm(confirm);
    } else if !state.get_spool_picker() {
        let spool = model.scanned_spool();
        state.set_has_spool(spool.is_some());
        state.set_has_location_action(spool.is_some());
        state.set_offline_pending(false);
        if let Some(spool) = spool {
            spool_view::render(state, &fixtures::spool_data(spool), state.get_german());
            let image = fixtures::spool_image(spool);
            state.set_has_spool_image(image.is_some());
            state.set_spool_image(image.unwrap_or_default());
            let (location_id, pending) = model.location(spool);
            state.set_offline_pending(pending);
            let location = if location_id == 1 {
                "Regal A2"
            } else {
                "Regal C1"
            };
            let prefix = if pending {
                "Auf SD vorgemerkt"
            } else {
                "Standort"
            };
            state.set_current_location_label(format!("{prefix}: {location}").into());
        }
        let message = if spool.is_some() {
            if model.mode == Mode::Offline {
                "Spule aus dem SD-Cache"
            } else {
                "Spule in FilaMan zugeordnet"
            }
        } else {
            match model.tag {
                Tag::Ntag if model.written() => "Sticker ist in FilaMan noch nicht zugeordnet",
                Tag::Ntag | Tag::Locked => "Leerer NFC-Sticker",
                _ => "Spule oder NFC-Tag auflegen",
            }
        };
        state.set_status_text(message.into());
    }
}

fn open_write(state: &ReaderState, model: &mut Model, spool: Spool) {
    if model.mode != Mode::Online {
        return;
    }
    model.start_session(spool);
    state.set_choosing_location(false);
    state.set_spool_picker(false);
    state.set_tag_dialog(true);
    state.set_tag_target(format!("FilaMan #{} · {}", spool.id(), spool.name()).into());
    scan(state, model);
}

fn close_dialog(state: &ReaderState, model: &mut Model) {
    model.reset_session();
    state.set_tag_dialog(false);
    state.set_spool_picker(false);
    state.set_tag_can_confirm(false);
    scan(state, model);
}

fn connect(view: &AppWindow, model: &Rc<RefCell<Model>>) {
    let state = view.global::<ReaderState>();
    let weak = view.as_weak();
    state.on_choose_tag_spool(move || {
        let view = weak.unwrap();
        let state = view.global::<ReaderState>();
        state.set_tag_dialog(false);
        state.set_spool_picker(true);
        state.set_spool_choices(ModelRc::new(VecModel::from(
            Spool::ALL
                .map(|spool| SpoolChoice {
                    id: spool.id() as i32,
                    name: format!("#{} · {}", spool.id(), spool.name()).into(),
                })
                .to_vec(),
        )));
        state.set_tag_prompt("Vorhandene FilaMan-Spule auswählen".into());
    });

    let (weak, model_ref) = (view.as_weak(), model.clone());
    state.on_tag_spool_selected(move |id, _| {
        if let Some(spool) = u64::try_from(id).ok().and_then(Spool::by_id) {
            open_write(
                &weak.unwrap().global::<ReaderState>(),
                &mut model_ref.borrow_mut(),
                spool,
            );
        }
    });
    let (weak, model_ref) = (view.as_weak(), model.clone());
    state.on_begin_tag_write(move || {
        let mut model = model_ref.borrow_mut();
        if let Some(spool) = model.scanned_spool() {
            open_write(&weak.unwrap().global::<ReaderState>(), &mut model, spool);
        }
    });
    let (weak, model_ref) = (view.as_weak(), model.clone());
    state.on_cancel_tag_write(move || {
        close_dialog(
            &weak.unwrap().global::<ReaderState>(),
            &mut model_ref.borrow_mut(),
        );
    });

    let (weak, model_ref) = (view.as_weak(), model.clone());
    state.on_confirm_tag_write(move || {
        let view = weak.unwrap();
        let state = view.global::<ReaderState>();
        let message = model_ref
            .borrow_mut()
            .confirm()
            .map_or_else(|error| error, |_| "Sticker verifiziert und zugeordnet");
        state.set_tag_can_confirm(false);
        state.set_tag_prompt(message.into());
    });

    let weak = view.as_weak();
    state.on_manage_location(move || {
        let view = weak.unwrap();
        let state = view.global::<ReaderState>();
        state.set_choosing_location(true);
        state.set_moving_existing_spool(true);
        state.set_location_prompt("Neuen Lagerort auswählen".into());
    });
    let (weak, model_ref) = (view.as_weak(), model.clone());
    state.on_location_selected(move |id| {
        if matches!(id, 1 | 2) {
            let view = weak.unwrap();
            let state = view.global::<ReaderState>();
            let mut model = model_ref.borrow_mut();
            if let Some(spool) = model.scanned_spool() {
                model.set_location(spool, id);
            }
            state.set_choosing_location(false);
            scan(&state, &mut model);
        }
    });
    let weak = view.as_weak();
    state.on_cancel_import(move || {
        weak.unwrap()
            .global::<ReaderState>()
            .set_choosing_location(false);
    });
    let weak = view.as_weak();
    state.on_update_page_opened(move || {
        let view = weak.unwrap();
        let state = view.global::<ReaderState>();
        state.set_update_error(true);
        state.set_update_error_text("Firmware-Updates sind im Simulator nicht verfügbar.".into());
    });
}
