extern crate alloc;
extern crate filascan_formats as formats;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

#[cfg(not(target_arch = "wasm32"))]
use std::{
    io::{self, BufRead, Write},
    time::Instant,
};
#[cfg(target_arch = "wasm32")]
use web_time::Instant;
#[cfg(target_arch = "wasm32")]
mod browser;

#[cfg(not(target_arch = "wasm32"))]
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
#[path = "../../core/src/app/labels.rs"]
mod labels;
mod printer;
#[path = "../../core/src/app/match_choices.rs"]
mod match_choices;
#[cfg(test)]
#[path = "../../core/src/filaman/import_payload.rs"]
mod import_payload;
#[cfg(test)]
#[path = "../../core/src/filaman/web_protocol.rs"]
mod web_protocol;
#[cfg(test)]
#[path = "../../core/src/filaman/mode.rs"]
mod filaman_mode;
#[cfg(test)]
#[allow(dead_code)]
#[path = "../../core/src/filaman/catalog_parse.rs"]
mod catalog_parse;
mod wizard;
#[cfg(test)]
#[path = "../../core/src/filaman_details.rs"]
mod filaman_details;
#[cfg(test)]
#[path = "../../core/src/app/ota_progress.rs"]
mod ota_progress;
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
#[path = "../../shared/src/type2_write.rs"]
mod type2_write;
#[cfg(test)]
mod ui_tests;

use model::{Fault, Message, Mode, Model, MoveResult, Spool, Tag};

slint::include_modules!();

const WIDTH: u32 = 480;
const HEIGHT: u32 = 320;
const LOCATIONS: &[&str] = &[
    "Regal A2",
    "Regal C1",
    "Trockenbox 1",
    "Trockenbox 2",
    "Werkstatt",
    "Materialschrank · Fach 3",
    "Lager im Keller",
];

// The browser delivers a drag as one command, without intermediate event-loop ticks.
thread_local! {
    static START: Instant = Instant::now();
    static DRAG_TIME: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

struct SoftwarePlatform(Rc<MinimalSoftwareWindow>);

impl Platform for SoftwarePlatform {
    fn duration_since_start(&self) -> Duration {
        START.with(Instant::elapsed) + DRAG_TIME.get()
    }

    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
enum Action {
    Language {
        value: Language,
    },
    Snapshot,
    #[cfg(not(target_arch = "wasm32"))]
    UpdateAt { seconds: u8 },
    WebWrite,
    Review { empty: bool },
    Tag {
        value: Tag,
    },
    Mode {
        value: Mode,
    },
    Printer { value: String },
    Fault {
        value: Fault,
    },
    #[cfg(target_arch = "wasm32")]
    Pointer {
        phase: PointerPhase,
        x: f32,
        y: f32,
        #[serde(default)]
        delta: f32,
    },
    Tap {
        x: f32,
        y: f32,
    },
    Swipe {
        x: f32,
        y: f32,
        end_x: f32,
        end_y: f32,
    },
    Reset,
    UpdateFailure { value: bool },
}

#[cfg(target_arch = "wasm32")]
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum PointerPhase {
    Down,
    Move,
    Up,
    Cancel,
    Wheel,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Language {
    De,
    En,
}

#[derive(Serialize)]
struct Snapshot {
    #[cfg(target_arch = "wasm32")]
    animating: bool,
    #[cfg(target_arch = "wasm32")]
    changed: bool,
    language: Language,
    #[cfg(not(target_arch = "wasm32"))]
    frame: String,
    #[cfg(not(target_arch = "wasm32"))]
    screen: &'static str,
    message: String,
    mode: Mode,
    plugin_version: Option<&'static str>,
    printer: String,
    fault: Fault,
    supports_swipe: bool,
    tag: Tag,
    written: bool,
    bound: bool,
    scanned_spool_id: Option<u64>,
    bound_spool_id: Option<u64>,
    written_location: Option<&'static str>,
    image_loaded: bool,
    update_installing: bool,
    update_progress: i32,
    update_countdown: i32,
    current_version: String,
    update_failure: bool,
}

// Expose the active view to native screenshot and navigation checks.
// SpoolView's private overlays share the "spool" state.
#[cfg(not(target_arch = "wasm32"))]
fn screen_name(s: &ReaderState) -> &'static str {
    if s.get_printer_page() { return if s.get_label_target().is_empty() { "printer" } else { "print-label" }; }
    if s.get_label_notice() { return "print-result"; }
    if s.get_update_page_visible() {
        return match () {
            _ if s.get_update_countdown() > 0 => "countdown",
            _ if s.get_update_installing() => "installing",
            _ if s.get_update_confirming() => "update-confirm",
            _ if s.get_update_beta() => "beta",
            _ => "update",
        };
    }
    if s.get_feature_detail() { return "feature-detail"; }
    if s.get_features_page() { return if s.get_connection_tab() { "connection" } else { "features" }; }
    if s.get_status_visible() {
        return "status";
    }
    if s.get_wizard_step() > 0 {
        return match s.get_wizard_step() {
            1 => "wizard-maker",
            2 => "wizard-material",
            3 => "wizard-filament",
            4 => "wizard-details",
            5 => "wizard-location",
            6 => "wizard-location-tag",
            _ => "unknown",
        };
    }
    if s.get_reviewing() { return if s.get_review_id() >= 0 { "review-confirm" } else { "review" }; }
    if s.get_tag_kind_picker() { return "nfc-kind"; }
    if s.get_spool_picker() {
        return "nfc-picker";
    }
    if s.get_tag_dialog() {
        return match (s.get_clearing_sticker(), s.get_tag_assigned(), s.get_tag_can_confirm()) {
            (true, true, _) => "clear-result",
            (true, false, true) => "clear-ready",
            (true, false, false) => "clear-wait",
            (false, true, _) => "nfc-success",
            (_, _, true) if s.get_creating_spool() => "wizard-ready",
            (_, _, false) if s.get_creating_spool() => "wizard-wait",
            (_, _, true) => "nfc-ready",
            _ => "nfc-wait",
        };
    }
    if s.get_choosing_location() {
        return if s.get_confirming_archive() { "archive-confirm" } else { "location" };
    }
    if !s.get_sticker_location().is_empty() { return "location-detail"; }
    if s.get_archived() { "archived" } else if s.get_has_spool() { "spool" } else { "home" }
}

struct Simulator {
    display: Rc<MinimalSoftwareWindow>,
    view: AppWindow,
    model: Rc<RefCell<Model>>,
    pixels: SharedPixelBuffer<Rgb8Pixel>,
}

impl Simulator {
    fn new() -> Result<Self, PlatformError> {
        let display = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        platform::set_platform(Box::new(SoftwarePlatform(display.clone())))
            .map_err(|error| error.to_string())?;
        let view = AppWindow::new()?;
        let model = Rc::new(RefCell::new(Model::default()));
        connect(&view, &model);
        let state = view.global::<ReaderState>();
        state.set_german(true);
        state.set_reader_available(true);
        state.set_current_version("Simulator".into());
        scan(&state, &mut model.borrow_mut());
        display.set_size(PhysicalSize::new(WIDTH, HEIGHT));
        view.show()?;

        Ok(Self {
            display,
            view,
            model,
            pixels: SharedPixelBuffer::new(WIDTH, HEIGHT),
        })
    }

    fn execute(&mut self, action: Action) -> Result<Snapshot, Box<dyn std::error::Error>> {
        let state = self.view.global::<ReaderState>();
        #[cfg(not(target_arch = "wasm32"))]
        let before = (state.get_status_visible(), panels(&state));
        apply_action(action, &self.view, &state, &self.model);
        // The native snapshot protocol returns one settled frame per command.
        #[cfg(not(target_arch = "wasm32"))]
        if before != (state.get_status_visible(), panels(&state)) {
            start_panel_animation(&self.view);
            self.view.get_status_offset();
            DRAG_TIME.set(DRAG_TIME.get() + Duration::from_millis(230));
        }
        advance_update(&state, &mut self.model.borrow_mut(), Instant::now());
        platform::update_timers_and_animations();
        #[cfg(not(target_arch = "wasm32"))]
        self.view.window().request_redraw();
        let _changed = self.display.draw_if_needed(|renderer| {
            renderer.render(self.pixels.make_mut_slice(), WIDTH as usize);
        });

        let model = self.model.borrow();
        let message = if state.get_label_notice() {
            state.get_label_result()
        } else if state.get_tag_dialog() || state.get_spool_picker() {
            state.get_tag_prompt()
        } else {
            state.get_status_text()
        };
        Ok(Snapshot {
            #[cfg(target_arch = "wasm32")]
            animating: self.view.window().has_active_animations(),
            #[cfg(target_arch = "wasm32")]
            changed: _changed,
            language: if state.get_german() {
                Language::De
            } else {
                Language::En
            },
            #[cfg(not(target_arch = "wasm32"))]
            frame: encode_frame(&self.pixels)?,
            #[cfg(not(target_arch = "wasm32"))]
            screen: screen_name(&state),
            message: message.to_string(),
            mode: model.mode,
            plugin_version: model.plugin_version(),
            printer: state.get_simulated_printer().to_string(),
            fault: model.fault,
            supports_swipe: true,
            tag: model.tag,
            written: model.written(),
            written_location: model.written_location().and_then(|id| LOCATIONS.get(id as usize - 1)).copied(),
            bound: model.bound_spool().is_some(),
            scanned_spool_id: model.scanned_spool().map(Spool::id),
            bound_spool_id: model.bound_spool().map(Spool::id),
            image_loaded: state.get_has_spool() && state.get_has_spool_image(),
            update_installing: state.get_update_installing(),
            update_progress: state.get_update_progress(),
            update_countdown: state.get_update_countdown(),
            current_version: state.get_current_version().to_string(),
            update_failure: model.update_failure,
        })
    }

    fn dispatch(&mut self, input: &str) -> Result<String, Box<dyn std::error::Error>> {
        match serde_json::from_str(input) {
            Ok(action) => Ok(serde_json::to_string(&self.execute(action)?)?),
            Err(error) => Ok(serde_json::json!({ "error": error.to_string() }).to_string()),
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut simulator = Simulator::new()?;
    let mut output = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        writeln!(output, "{}", simulator.dispatch(&line?)?)?;
        output.flush()?;
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
fn panels(state: &ReaderState<'_>) -> (bool, bool, bool, bool) {
    (state.get_features_page(), state.get_feature_detail(), state.get_printer_page(), state.get_update_page_visible())
}

#[cfg(not(target_arch = "wasm32"))]
fn start_panel_animation(view: &AppWindow) {
    view.get_features_offset();
    view.get_detail_offset();
    view.get_printer_offset();
    view.get_update_offset();
}

fn apply_action(action: Action, view: &AppWindow, state: &ReaderState, model: &RefCell<Model>) {
    match action {
        Action::Snapshot => {}
        #[cfg(not(target_arch = "wasm32"))]
        Action::UpdateAt { seconds } => {
            // Drive the normal OTA state machine at a reproducible point in the demo.
            if let Some(started) = &mut model.borrow_mut().update_started {
                *started = Instant::now() - Duration::from_secs(seconds.into());
            }
        }
        Action::Review { empty } => {
            if state.get_wizard_step() != 0 || state.get_tag_dialog() || !state.get_can_create_spool() { return; }
            let mut preview = serde_json::json!({"candidates":[
                {"filament_id":114, "name":"Matte · Lemon Yellow", "reason":"code", "differences":["colors"],"codes":["11400"],"colors":["#F7D959"]},
                {"filament_id":104, "name":"Basic · Sunflower Yellow", "reason":"near", "differences":["variant","code"],"codes":["10402"],"colors":["#FEC600"]}
            ]});
            if empty { preview["candidates"] = serde_json::json!([]); }
            state.set_candidates(ModelRc::new(VecModel::from(match_choices::choices(&preview,state.get_german()))));
            state.set_review_scan("Bambu Lab PLA Matte · Lemon Yellow 11400 · #F6D858FF · Regal A2".into());
            state.set_review_create(true);
            state.set_review_search(true);
            state.set_review_id(-1);
            state.set_reviewing(true);
        }
        Action::WebWrite => {
            if state.get_can_create_spool() && state.get_can_choose_tag_spool() && state.get_wizard_step() == 0
                && !state.get_tag_dialog() && !state.get_spool_picker() && !state.get_choosing_location()
                && !state.get_status_visible() && !state.get_update_page_visible() && !state.get_update_installing()
            {
                let mut model = model.borrow_mut();
                open_write(state, &mut model, Spool::Bambu);
                model.web_request = true;
                scan(state, &mut model);
                if model.tag == Tag::None {
                    state.set_tag_prompt(Message("Webauftrag · Sticker auflegen", "Web request · Place sticker").text(state.get_german()).into());
                }
            }
        }
        Action::UpdateFailure { value } => model.borrow_mut().update_failure = value,
        Action::Language { value } => {
            state.set_german(matches!(value, Language::De));
            if state.get_update_error() {
                state.set_update_error_text(simulated_update_error(state.get_german()).into());
            }
            scan(state, &mut model.borrow_mut());
        }
        Action::Printer { value } => {
            state.set_simulated_printer(value.into());
            printer::refresh(state);
        }
        Action::Fault { value } => model.borrow_mut().fault = value,
        Action::Mode { value } => {
            let mut model = model.borrow_mut();
            model.set_mode(value);
            if !value.connected() { state.set_printer_page(false); }
            if value.connected() {
                model.sync_locations();
            }
            if !value.connected() && !value.offline() {
                state.set_choosing_location(false);
            }
            if value != Mode::Online && (state.get_wizard_step() > 0 || model.pending_creation.is_some()) {
                close_dialog(state, &mut model);
                return;
            }
            if !value.can_write() {
                state.set_spool_picker(false);
            }
            scan(state, &mut model);
        }
        Action::Tag { value } => {
            let mut model = model.borrow_mut();
            let location = model.location_tag(value);
            if let Some(id) = location.filter(|_| matches!(state.get_wizard_step(), 5 | 6)) {
                model.tag = value;
                state.set_wizard_location(LOCATIONS[id as usize - 1].into());
                state.set_wizard_step(4);
                return;
            }
            if state.get_tag_kind_picker() || (location.is_some() && state.get_confirming_archive()) {
                return;
            }
            if let Some(location) = location.filter(|id| (1..=LOCATIONS.len() as i32).contains(id)) {
                if !state.get_tag_dialog() && !state.get_spool_picker() && state.get_wizard_step() == 0 && model.tag != value {
                    if !model.move_armed && !state.get_archived() {
                        model.displayed_tag = value;
                    }
                    model.move_to_tag(location);
                    model.tag = value;
                    state.set_choosing_location(false);
                    scan(state, &mut model);
                    return;
                }
            }
            if value != Tag::None { model.move_result = None; }
            if value != Tag::None && !state.get_tag_dialog() && !state.get_spool_picker() && state.get_wizard_step() == 0 {
                if model.tag != value {
                    state.set_choosing_location(false);
                }
                model.displayed_tag = value;
                model.move_armed = model.scanned_spool().is_some();
            }
            model.write_result = None;
            model.tag = value;
            scan(state, &mut model);
        }
        #[cfg(target_arch = "wasm32")]
        Action::Pointer { phase, x, y, delta } => {
            platform::update_timers_and_animations();
            let window = view.window();
            let position = LogicalPosition::new(x, y);
            let button = PointerEventButton::Left;
            let send = |event| window.dispatch_event(event);
            match phase {
                PointerPhase::Down => {
                    send(WindowEvent::PointerMoved { position });
                    send(WindowEvent::PointerPressed { position, button });
                }
                PointerPhase::Move => send(WindowEvent::PointerMoved { position }),
                PointerPhase::Up | PointerPhase::Cancel => {
                    let position = if matches!(phase, PointerPhase::Cancel) {
                        LogicalPosition::new(-1., HEIGHT as f32 + 1.)
                    } else {
                        position
                    };
                    send(WindowEvent::PointerMoved { position });
                    send(WindowEvent::PointerReleased { position, button });
                    send(WindowEvent::PointerExited);
                }
                PointerPhase::Wheel => send(WindowEvent::PointerScrolled {
                    position,
                    delta_x: 0.,
                    delta_y: delta,
                }),
            }
        }
        Action::Tap { x, y } => dispatch_pointer_path(view, x, y, x, y),
        Action::Swipe { x, y, end_x, end_y } => dispatch_pointer_path(view, x, y, end_x, end_y),
        Action::Reset => {
            printer::reset(state);
            let mut model = model.borrow_mut();
            *model = Model::default();
            state.set_reviewing(false);
            state.set_current_version("Simulator".into());
            state.set_german(true);
            state.set_status_visible(false);
            state.set_features_page(false);
            state.set_feature_detail(false);
            state.set_connection_tab(false);
            state.set_choosing_location(false);
            state.set_update_page_visible(false);
            state.set_update_beta(false);
            state.set_update_confirming(false);
            state.set_update_available(false);
            state.set_available_version("".into());
            state.set_update_error(false);
            state.set_update_error_text("".into());
            state.set_update_installing(false);
            state.set_update_progress(-1);
            state.set_update_countdown(0);
            close_dialog(state, &mut model);
        }
    }
}

fn in_bounds(x: f32, y: f32) -> bool {
    (0.0..WIDTH as f32).contains(&x) && (0.0..HEIGHT as f32).contains(&y)
}

fn dispatch_pointer_path(view: &AppWindow, x: f32, y: f32, end_x: f32, end_y: f32) {
    if !in_bounds(x, y) || !in_bounds(end_x, end_y) {
        return;
    }
    let window = view.window();
    let button = PointerEventButton::Left;
    let position = LogicalPosition::new(x, y);
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    let end = LogicalPosition::new(end_x, end_y);
    if position != end {
        // Slint delays the press while the outer swipe handler checks for an edge gesture.
        DRAG_TIME.set(DRAG_TIME.get() + Duration::from_millis(110));
        platform::update_timers_and_animations();
        window.dispatch_event(WindowEvent::PointerMoved { position: end });
    }
    window.dispatch_event(WindowEvent::PointerReleased {
        position: end,
        button,
    });
    window.dispatch_event(WindowEvent::PointerExited);
}

fn simulated_update_error(german: bool) -> &'static str {
    Message(
        "Simulierter Abbruch. Bitte erneut prüfen.",
        "Simulated interruption. Check for updates again.",
    )
    .text(german)
}

fn scan(state: &ReaderState, model: &mut Model) {
    let de = state.get_german();
    let text = |german, english| Message(german, english).text(de);
    let mode = model.mode;
    printer::refresh(state);
    state.set_creating_spool(model.pending_creation.is_some());
    state.set_can_create_spool(mode == Mode::Online);
    let plugin = matches!(mode, Mode::Online | Mode::Sticker | Mode::Legacy);
    let cached = mode.offline() || mode.connected();
    state.set_device(DeviceStatus {
        wifi_connected: mode != Mode::Nowifi,
        wifi_ip: if mode != Mode::Nowifi { "192.168.1.42".into() } else { "".into() },
        inventory_spool_count: if cached { 24 } else { -1 },
        inventory_location_count: if cached { 4 } else { -1 },
        inventory_sync_age: if cached { "3 min".into() } else { "".into() },
        link: match mode {
            Mode::Online | Mode::Sticker | Mode::Legacy => LinkState::Plugin,
            Mode::Basic => LinkState::Basic,
            Mode::Checking => LinkState::Checking,
            Mode::Offline => LinkState::Offline,
            Mode::Nowifi => LinkState::NoWifi,
            Mode::Denied => LinkState::Denied,
        },
        has_inventory: cached,
        can_queue: mode.offline(),
        import_enabled: mode == Mode::Online || model.cached_import(),
        archive_enabled: plugin,
        move_enabled: plugin,
        binding_enabled: mode.can_write(),
        pending: model.pending_count(),
        plugin_version: model.plugin_version().unwrap_or_default().into(),
        plugin_outdated: model.plugin_version() == Some("Demo-Legacy"),
    });
    if !state.get_can_archive_spool() || !state.get_choosing_location() {
        state.set_confirming_archive(false);
    }
    state.set_can_write_spool(false);
    state.set_can_clear_sticker(mode == Mode::Online && model.displayed_tag == Tag::Ntag && model.bound_spool().is_some());
    update_location_prompt(state);
    if state.get_wizard_step() > 0 { return; }
    if state.get_spool_picker() {
        if state.get_writing_location() {
            state.set_tag_prompt(text("Lagerort ohne Sticker auswählen", "Select a location without a sticker").into());
        } else {
        state.set_tag_prompt(
            text(
                "Vorhandene FilaMan-Spule auswählen",
                "Select a FilaMan spool",
            )
            .into(),
        );
        }
    }
    if state.get_tag_dialog() {
        if model.write_result.is_none() {
            state.set_tag_assigned(false);
        }
        let (message, confirm) = match model.write_result {
            Some(result) => (result, false),
            None => model.preview(),
        };
        state.set_tag_prompt(message.text(de).into());
        state.set_tag_can_confirm(confirm);
    } else if !state.get_spool_picker() {
        state.set_sticker_location("".into());
        if let Some(id) = model.location_tag(model.displayed_tag).filter(|_| mode.connected() || cached) {
            state.set_has_spool(false);
            state.set_archived(false);
            state.set_has_location_action(false);
            state.set_sticker_location(LOCATIONS[id as usize - 1].into());
            state.set_location_count(model.location_count(id));
            state.set_can_clear_sticker(mode == Mode::Online);
            state.set_status_text(text("Zum Umlagern zuerst Spule scannen", "Scan a spool first to move it").into());
            return;
        }
        let spool = model.scanned_spool();
        state.set_native_sticker(model.displayed_tag == Tag::Ntag && model.bound_spool().is_some());
        let archived = spool.is_some_and(|s| model.archived.contains(&s.id()));
        state.set_archived(archived);
        state.set_has_spool(spool.is_some());
        let registered = spool.filter(|_| mode.connected() || cached);
        state.set_filaman_spool_id(
            registered
                .map(|s| format!("#{}", s.id()))
                .unwrap_or_default()
                .into(),
        );
        state.set_has_location_action(registered.is_some() && !archived);
        state.set_offline_pending(false);
        if let Some(spool) = spool {
            let mut data = match spool {
                Spool::Created(id) => model.created.get(&id).expect("known created spool").clone(),
                _ => fixtures::spool_data(spool),
            };
            if let Some(uid) = model.displayed_tag.uid() {
                data.tag_uid = hex::encode_upper(uid);
            }
            spool_view::render(state, &data, state.get_german());
            let image = match spool {
                Spool::Created(_) => wizard::sample_image(data.brand.as_deref().unwrap_or_default(), &data.material_type, &data.color_name),
                _ => fixtures::spool_image(spool),
            };
            state.set_has_spool_image(image.is_some());
            state.set_spool_image(image.unwrap_or_default());
            let (location_id, pending) = model.location(spool);
            state.set_offline_pending(pending);
            state.set_can_write_spool(state.get_can_choose_tag_spool() && !pending && !archived);
            let location = LOCATIONS[location_id as usize - 1];
            let choices = LOCATIONS
                .iter()
                .enumerate()
                .map(|(index, name)| LocationChoice {
                    id: index as i32 + 1,
                    current: index as i32 + 1 == location_id,
                    name: (*name).into(),
                })
                .collect::<Vec<_>>();
            state.set_locations(ModelRc::new(VecModel::from(choices)));
            let prefix = match (pending, de) {
                (true, true) => "Auf SD vorgemerkt",
                (true, false) => "Queued on SD",
                (false, true) => "Standort",
                (false, false) => "Location",
            };
            state.set_current_location_label(format!("{prefix}: {location}").into());
        }
        let message = if archived {
            if state.get_native_sticker() {
                text("Sticker bleibt zugeordnet. Optionen unter • • •", "Sticker still assigned. See more actions.").to_owned()
            } else {
                text("Aus dem aktiven Bestand entfernt", "Removed from active inventory").to_owned()
            }
        } else if let Some(spool) = spool {
            let source = match mode {
                Mode::Offline | Mode::Nowifi => text("SD-Cache", "SD cache"),
                Mode::Checking => text("FilaMan wird geprüft", "Checking FilaMan"),
                Mode::Denied => text("Zugriff verweigert", "Access denied"),
                Mode::Basic => text("FilaMan Basis", "FilaMan basic"),
                _ => "FilaMan",
            };
            if state.get_has_location_action() {
                format!("{source} · {} #{}", text("Spule", "Spool"), spool.id())
            } else {
                source.to_owned()
            }
        } else {
            match model.tag {
                Tag::Ntag if model.written() => {
                    text("Sticker noch nicht zugeordnet", "Sticker not assigned yet")
                }
                Tag::Ntag => text("Leerer NFC-Sticker", "Blank NFC sticker"),
                Tag::Locked => text("Schreibgeschützter NFC-Sticker", "Locked NFC sticker"),
                _ => text(
                    "Spule oder NFC-Tag auflegen",
                    "Place a spool or NFC tag on the reader",
                ),
            }
            .to_owned()
        };
        let message = match model.move_result {
            Some(MoveResult::ScanFirst) => text("Bitte zuerst eine Spule scannen", "Scan a spool first").into(),
            Some(MoveResult::Unavailable) => text("Spule kann nicht verschoben werden", "Spool cannot be moved").into(),
            Some(MoveResult::AlreadyHere) => text("Spule befindet sich bereits hier", "Spool is already here").into(),
            Some(MoveResult::Moved(_)) if mode.offline() =>
                text("Offline gespeichert; Standort wird später synchronisiert", "Stored offline; location will be synchronized later").into(),
            Some(MoveResult::Moved(id)) => {
                let name = LOCATIONS[id as usize - 1];
                if de { format!("Spule nach {name} verschoben") } else { format!("Spool moved to {name}") }
            }
            None => message,
        };
        state.set_status_text(message.into());
    }
}

fn open_write(state: &ReaderState, model: &mut Model, spool: Spool) {
    if !model.mode.can_write() {
        return;
    }
    model.start_session(spool);
    state.set_choosing_location(false);
    state.set_spool_picker(false);
    state.set_tag_kind_picker(false);
    state.set_writing_location(false);
    state.set_tag_dialog(true);
    let name = model.created.get(&spool.id()).map(|data| format!("{} · {}", data.display_name(), data.color_name))
        .unwrap_or_else(|| spool.name().to_owned());
    state.set_tag_target(format!("FilaMan #{} · {name}", spool.id()).into());
    scan(state, model);
}

fn close_dialog(state: &ReaderState, model: &mut Model) {
    state.set_reviewing(false);
    if state.get_tag_dialog() && state.get_tag_assigned() {
        if !state.get_writing_location() {
            model.displayed_tag = if state.get_clearing_sticker() { Tag::None } else { Tag::Ntag };
        }
    }
    state.set_wizard_step(0);
    state.set_clearing_sticker(false);
    state.set_writing_location(false);
    state.set_tag_kind_picker(false);
    state.set_release_retry(false);
    model.reset_session();
    state.set_tag_dialog(false);
    state.set_spool_picker(false);
    state.set_tag_can_confirm(false);
    scan(state, model);
}

fn update_location_prompt(state: &ReaderState) {
    let prompt = if state.get_confirming_archive() {
        Message(
            "Entfernen aus dem aktiven FilaMan-Bestand bestätigen",
            "Confirm removal from the active FilaMan inventory",
        )
    } else {
        Message("", "")
    };
    state.set_location_prompt(prompt.text(state.get_german()).into());
}

fn show_spool_choices(state: &ReaderState, model: &Model) {
    const PAGE_SIZE: usize = 10;
    let mut entries: Vec<_> = Spool::ALL
        .into_iter()
        .map(|spool| (spool.id(), spool.name().to_owned()))
        .collect();
    entries.extend(model.created.iter().map(|(id, data)| (*id, data.display_name())));
    entries.retain(|(id, _)| !model.archived.contains(id));
    let start = model.choice_page.saturating_mul(PAGE_SIZE);
    state.set_spool_choice_previous(model.choice_page > 0);
    state.set_spool_choice_next(start + PAGE_SIZE < entries.len());
    state.set_spool_choices(ModelRc::new(VecModel::from(
        entries.into_iter().skip(start).take(PAGE_SIZE).map(|(id, name)| SpoolChoice {
            id: id as i32,
            name: format!("#{id} · {name}").into(),
        }).collect::<Vec<_>>(),
    )));
}

fn connect(view: &AppWindow, model: &Rc<RefCell<Model>>) {
    printer::connect(view);
    wizard::connect_wizard(view, model);
    let state = view.global::<ReaderState>();
    let (weak, model_ref) = (view.as_weak(), model.clone());
    let home_model = model.clone();
    state.on_go_home(move || {
        home_model.borrow_mut().displayed_tag = Tag::None;
        home_model.borrow_mut().move_armed = false;
        home_model.borrow_mut().move_result = None;
        let v = weak.unwrap();
        let state = v.global::<ReaderState>();
        state.set_has_spool(false);
        state.set_has_location_action(false);
        state.set_can_write_spool(false);
        state.set_native_sticker(false);
        state.set_archived(false);
        state.set_can_clear_sticker(false);
        state.set_sticker_location("".into());
        state.set_filaman_spool_id("".into());
        state.set_status_text(Message("Spule oder NFC-Tag auflegen", "Place a spool or NFC tag on the reader").text(state.get_german()).into());
    });
    let weak = view.as_weak();
    let clear_model = model.clone();
    state.on_clear_sticker(move || {
        let v = weak.unwrap();
        let state = v.global::<ReaderState>();
        let mut model = clear_model.borrow_mut();
        if !state.get_can_clear_sticker() { return; }
        if let Some(id) = model.location_tag(model.displayed_tag) {
            model.reset_session();
            model.target_location = Some(id);
            state.set_tag_target(format!("{} · {}", if state.get_german() {"Lagerort"} else {"Location"}, state.get_sticker_location()).into());
        } else {
            let Some(spool) = model.bound_spool() else { return };
            model.start_session(spool);
            state.set_tag_target(format!("{} #{} · {}", if state.get_german() {"Spule"} else {"Spool"}, spool.id(), state.get_material_name()).into());
        }
        model.clearing = true;
        state.set_clearing_sticker(true);
        state.set_tag_dialog(true);
        scan(&state, &mut model);
    });
    let weak = view.as_weak();
    state.on_choose_tag_spool(move || {
        let view = weak.unwrap();
        let state = view.global::<ReaderState>();
        state.set_tag_dialog(false);
        state.set_tag_kind_picker(false);
        state.set_writing_location(false);
        state.set_spool_picker(true);
        let mut model = model_ref.borrow_mut();
        model.choice_page = 0;
        show_spool_choices(&state, &model);
        state.set_tag_prompt(
            if state.get_german() {
                "Vorhandene FilaMan-Spule auswählen"
            } else {
                "Select a FilaMan spool"
            }
            .into(),
        );
    });

    let weak = view.as_weak();
    let picker_model = model.clone();
    state.on_choose_location_tag(move || {
        let assigned = picker_model.borrow().written_location();
        let shelf = picker_model.borrow().location_tag(Tag::Location);
        let view = weak.unwrap();
        let state = view.global::<ReaderState>();
        state.set_tag_kind_picker(false);
        state.set_writing_location(true);
        state.set_spool_picker(true);
        state.set_tag_prompt(Message("Lagerort ohne Sticker auswählen", "Select a location without a sticker").text(state.get_german()).into());
        state.set_spool_choices(ModelRc::new(VecModel::from(LOCATIONS.iter().enumerate().map(|(index, name)| SpoolChoice {
            id: index as i32 + 1, name: format!("#{} · {name}", index + 1).into(),
        }).filter(|choice| Some(choice.id) != shelf && Some(choice.id) != assigned).collect::<Vec<_>>())));
        state.set_spool_choice_previous(false);
        state.set_spool_choice_next(false);
    });
    let (weak, model_ref) = (view.as_weak(), model.clone());
    state.on_spool_choice_step(move |direction| {
        let view = weak.unwrap();
        let state = view.global::<ReaderState>();
        let mut model = model_ref.borrow_mut();
        if direction < 0 && state.get_spool_choice_previous() {
            model.choice_page = model.choice_page.saturating_sub(1);
        } else if direction > 0 && state.get_spool_choice_next() {
            model.choice_page += 1;
        }
        show_spool_choices(&state, &model);
    });
    let (weak, model_ref) = (view.as_weak(), model.clone());
    state.on_tag_spool_selected(move |id, _| {
        let view = weak.unwrap();
        let state = view.global::<ReaderState>();
        if state.get_writing_location() {
            if model_ref.borrow().location_tag(Tag::Location) != Some(id) && (1..=LOCATIONS.len() as i32).contains(&id) {
                let mut model = model_ref.borrow_mut();
                model.reset_session();
                model.target_location = Some(id);
                state.set_spool_picker(false);
                state.set_tag_dialog(true);
                state.set_tag_target(format!("{} · #{id} · {}", if state.get_german() {"Lagerort"} else {"Location"}, LOCATIONS[id as usize - 1]).into());
                scan(&state, &mut model);
            }
            return;
        }
        let spool = u64::try_from(id).ok().and_then(|id| model_ref.borrow().spool_by_id(id));
        if let Some(spool) = spool {
            open_write(
                &state,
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
    state.on_confirm_tag_write(move |clear| {
        let view = weak.unwrap();
        let state = view.global::<ReaderState>();
        let mut model = model_ref.borrow_mut();
        let creating = model.pending_creation.is_some();
        let clearing = model.clearing;
        let location_write = model.target_location.is_some();
        let release_failed = clearing && model.fault == Fault::Binding;
        let before = model.created.len();
        let result = model.confirm_write(clear);
        if model.created.len() > before {
            printer::automatic(&state, 99 + model.created.len() as u64);
        }
        state.set_tag_assigned(result.is_ok());
        let message = match result {
            Ok(()) if clearing && location_write => Message("Sticker geleert. Lagerort und Spulen bleiben erhalten.",
                "Sticker cleared. Location and spools kept."),
            Ok(()) if location_write => Message("Lagerort-Sticker verifiziert und zugeordnet.", "Location sticker verified and assigned."),
            Ok(()) if clearing => Message("Sticker geleert und freigegeben. Spule bleibt erhalten.",
                "Sticker cleared and released. Spool kept."),
            Ok(()) if creating => Message(
                "Spule angelegt und Sticker zugeordnet",
                "Spool created and sticker assigned",
            ),
            Ok(()) => Message(
                "Sticker verifiziert und zugeordnet",
                "Sticker verified and assigned",
            ),
            Err(error) => error,
        };
        state.set_creating_spool(model.pending_creation.is_some());
        let retry = release_failed && !model.written() && model.preview().1;
        state.set_release_retry(retry);
        let message = if retry {
            Message("Sticker leer. Freigabe nicht bestätigt. Erneut versuchen oder UID in FilaMan prüfen.",
                "Sticker empty. FilaMan release not confirmed. Retry or check the UID in FilaMan.")
        } else { message };
        model.write_result = Some(message);
        state.set_tag_can_confirm(retry);
        state.set_tag_prompt(message.text(state.get_german()).into());
    });

    let weak = view.as_weak();
    state.on_manage_location(move || {
        let view = weak.unwrap();
        let state = view.global::<ReaderState>();
        if !state.get_has_location_action() {
            return;
        }
        state.set_choosing_location(true);
        state.set_moving_existing_spool(true);
        update_location_prompt(&state);
    });
    let (weak, model_ref) = (view.as_weak(), model.clone());
    state.on_location_selected(move |id| {
        if (1..=LOCATIONS.len() as i32).contains(&id) {
            let view = weak.unwrap();
            let state = view.global::<ReaderState>();
            let mut model = model_ref.borrow_mut();
            if let Some(spool) = model.scanned_spool() {
                model.set_location(spool, id);
                model.move_armed = false;
                model.move_result = None;
            }
            state.set_choosing_location(false);
            scan(&state, &mut model);
        }
    });
    let weak = view.as_weak();
    let archive_model = model.clone();
    state.on_archive_spool(move || {
        let view = weak.unwrap();
        let state = view.global::<ReaderState>();
        if !state.get_can_archive_spool() {
            return;
        }
        if !state.get_confirming_archive() {
            state.set_confirming_archive(true);
            update_location_prompt(&state);
            return;
        }
        state.set_confirming_archive(false);
        state.set_choosing_location(false);
        let mut model = archive_model.borrow_mut();
        if let Some(spool) = model.scanned_spool() {
            model.archived.push(spool.id());
            scan(&state, &mut model);
        }
    });
    let weak = view.as_weak();
    state.on_cancel_import(move || {
        let view = weak.unwrap();
        let state = view.global::<ReaderState>();
        if state.get_confirming_archive() {
            state.set_confirming_archive(false);
            update_location_prompt(&state);
        } else {
            state.set_choosing_location(false);
        }
    });
    let weak = view.as_weak();
    state.on_select_update_channel(move |beta| {
        let view = weak.unwrap();
        let state = view.global::<ReaderState>();
        state.set_update_beta(beta);
        state.invoke_update_page_opened();
    });
    let weak = view.as_weak();
    state.on_update_page_opened(move || {
        let view = weak.unwrap();
        let state = view.global::<ReaderState>();
        let beta = state.get_update_beta();
        let version = if beta { "0.3.0-beta.3 (Demo)" } else { "0.2.11 (Demo)" };
        state.set_update_available(beta && state.get_current_version() != version);
        state.set_available_version(version.into());
        state.set_update_confirming(false);
        state.set_update_error(false);
        state.set_update_error_text("".into());
    });
    let weak = view.as_weak();
    let model = model.clone();
    state.on_update_install_confirmed(move || {
        let view = weak.unwrap();
        let state = view.global::<ReaderState>();
        state.set_update_confirming(false);
        state.set_update_available(false);
        state.set_update_error(false);
        state.set_update_installing(true);
        state.set_update_progress(-1);
        state.set_update_countdown(0);
        model.borrow_mut().update_started = Some(Instant::now());
    });
}

fn advance_update(state: &ReaderState, model: &mut Model, now: Instant) {
    let Some(started) = model.update_started else { return };
    let elapsed = now.duration_since(started);
    // One second of preparation, eight seconds writing, then a five-second countdown.
    match elapsed.as_secs() {
        0 => return,
        1..=8 => {
            state.set_update_progress(((elapsed.as_millis() - 1000) / 80) as i32);
            return;
        }
        _ if model.update_failure => {
            model.update_failure = false;
            state.set_update_error(true);
            state.set_update_error_text(simulated_update_error(state.get_german()).into());
        }
        9..=13 => {
            state.set_update_progress(100);
            state.set_update_countdown(14 - elapsed.as_secs() as i32);
            return;
        }
        _ => {
            state.set_current_version(state.get_available_version());
            state.set_update_page_visible(false);
            state.set_status_visible(false);
            state.set_choosing_location(false);
            close_dialog(state, model);
        }
    }
    model.update_started = None;
    state.set_available_version("".into());
    state.set_update_countdown(0);
    state.set_update_progress(-1);
    state.set_update_installing(false);
}
