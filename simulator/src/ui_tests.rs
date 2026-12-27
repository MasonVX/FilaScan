use super::*;
use slint::Model as _;

#[test]
fn displays_spool_details_and_completes_an_interrupted_nfc_write() {
    let display = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    platform::set_platform(Box::new(SoftwarePlatform(display.clone()))).unwrap();
    let view = AppWindow::new().unwrap();
    let model = Rc::new(RefCell::new(Model::default()));
    connect(&view, &model);
    let state = view.global::<ReaderState>();
    state.set_german(true);
    state.set_reader_available(true);
    display.set_size(PhysicalSize::new(WIDTH, HEIGHT));
    view.show().unwrap();
    let act = |action| {
        let before = panels(&state);
        apply_action(action, &view, &state, &model);
        if before != panels(&state) {
            start_panel_animation(&view);
            DRAG_TIME.set(DRAG_TIME.get() + Duration::from_millis(190));
            platform::update_timers_and_animations();
        }
    };

    let tap = |x, y| act(Action::Tap { x, y });
    let swipe = |y, end_y| {
        act(Action::Swipe {
            x: 240.,
            y,
            end_x: 240.,
            end_y,
        })
    };
    let advance = |ms| {
        view.get_status_offset();
        DRAG_TIME.set(DRAG_TIME.get() + Duration::from_millis(ms));
        platform::update_timers_and_animations();
        view.get_status_offset()
    };
    let open_menu = || {
        advance(190); // Settle a previous reset or simulated update restart.
        swipe(315., 145.);
        assert!(state.get_status_visible());
        assert_eq!(advance(230), 0.);
        assert!(!state.get_update_page_visible());
    };
    let close_menu = || {
        swipe(10., 155.);
        assert!(!state.get_status_visible());
        assert_eq!(advance(190), HEIGHT as f32);
    };

    assert_eq!(view.get_status_offset(), HEIGHT as f32);
    swipe(315., 145.);
    assert!((1.0..319.0).contains(&advance(100)));
    tap(220., 285.);
    assert_eq!(state.get_wizard_step(), 0);
    assert_eq!(advance(130), 0.);
    swipe(10., 155.);
    assert!((1.0..319.0).contains(&advance(80)));
    assert_eq!(advance(110), HEIGHT as f32);

    act(Action::Reset);
    let saved = labels::Preferences { automatic: true, template: "preset:42".into() };
    let caps = labels::Capabilities::parse(serde_json::json!({"api_version":1,"configured":true,
        "templates":[{"id":"default","name":"Standard"}],"default_template_id":"default"})).unwrap();
    caps.apply(&state, &saved);
    assert!(!state.get_label_auto());
    assert_eq!(state.get_label_index(), -1, "do not substitute the default after a revocation");
    act(Action::Reset);
    assert!(!state.get_label_auto());
    state.set_printer_status("Nicht geprüft".into());
    open_menu();
    assert_eq!(state.get_printer_status().as_str(), "Bereit");
    apply_action(Action::Tap { x: 200., y: 140. }, &view, &state, &model);
    assert!(state.get_features_page());
    start_panel_animation(&view);
    advance(80);
    assert!((1.0..479.0).contains(&view.get_features_offset()));
    advance(110);
    assert_eq!(view.get_features_offset(), 0.);
    tap(350., 68.);
    assert!(state.get_connection_tab());
    assert_eq!(screen_name(&state), "connection");
    act(Action::Swipe { x: 80., y: 170., end_x: 390., end_y: 170. });
    assert!(!state.get_connection_tab());
    assert!(!state.get_feature_detail());
    for i in 0..7 {
        tap(180., 105. + i as f32 * 33.);
        assert_eq!(screen_name(&state), "feature-detail");
        assert_eq!(state.get_feature_index(), i);
        if i == 6 {
            act(Action::Printer { value: "missing".into() });
            assert!(state.get_printer_missing());
            tap(200., 285.);
            assert!(state.get_printer_page());
            assert!(!state.get_printer_configured());
            tap(24., 24.);
            assert_eq!(screen_name(&state), "feature-detail");
            act(Action::Printer { value: "ready".into() });
            assert!(!state.get_printer_missing());
        }
        tap(24., 24.);
        assert_eq!(screen_name(&state), "features");
    }
    tap(24., 24.);
    assert!(!state.get_features_page());
    assert_eq!(view.get_features_offset(), WIDTH as f32);
    tap(100., 202.);
    assert!(state.get_printer_page());
    tap(315.,282.);
    assert!(state.get_label_auto());
    tap(25.,26.);
    close_menu();
    act(Action::Tag { value: Tag::Bambu });
    open_menu();
    tap(200., 140.);
    tap(180., 303.);
    tap(200., 285.);
    assert!(state.get_printer_page() && state.get_feature_detail());
    close_menu();
    assert!(!state.get_features_page() && !state.get_feature_detail() && !state.get_printer_page());
    assert_eq!(screen_name(&state), "spool");
    assert!(!state.get_label_notice());
    tap(440.,262.);
    tap(350.,69.);
    assert_eq!(state.get_label_target(),"#42");
    tap(160.,194.);
    assert_eq!(state.get_label_once(),1);
    assert_eq!(state.get_label_index(),0);
    act(Action::Printer {value:"timeout".into()});
    tap(220.,282.);
    assert!(state.get_label_result().contains("unklar"));
    tap(360.,28.);
    act(Action::Mode { value: Mode::Offline });
    act(Action::Mode { value: Mode::Online });
    assert!(!state.get_label_notice());
    act(Action::Printer {value:"removed".into()});
    assert!(!state.get_label_auto());
    assert_eq!(state.get_label_index(),-1);
    for unavailable in ["missing","denied","unconfigured"] {
        act(Action::Printer {value:unavailable.into()});
        assert!(!state.get_printer_configured());
    }
    for (mode, expected) in [("confirmed","bestätigt"),("offline","offline"),("busy","belegt")] {
        act(Action::Printer {value:mode.into()});
        state.invoke_label_save(0,true);
        printer::automatic(&state,77);
        assert!(state.get_label_result().contains(expected));
        state.set_label_notice(false);
    }
    act(Action::Mode { value: Mode::Offline });
    printer::automatic(&state,78);
    act(Action::Mode { value: Mode::Online });
    assert!(!state.get_label_notice());
    act(Action::Reset);
    act(Action::Mode { value: Mode::Basic });
    act(Action::WebWrite);
    assert!(!state.get_tag_dialog());
    act(Action::Mode { value: Mode::Sticker });
    assert!(state.get_can_choose_tag_spool());
    assert!(!state.get_can_create_spool());
    act(Action::WebWrite);
    assert!(!state.get_tag_dialog());
    act(Action::Mode { value: Mode::Online });
    act(Action::WebWrite);
    assert!(state.get_tag_dialog());
    assert!(state.get_tag_target().contains("#42"));
    assert!(!state.get_tag_can_confirm());
    act(Action::Tag { value: Tag::Ntag });
    assert!(state.get_tag_can_confirm());
    assert!(!model.borrow().written());
    state.invoke_cancel_tag_write();
    assert!(!model.borrow().written());
    act(Action::Reset);
    assert!(state.get_can_choose_tag_spool());
    assert!(state.get_can_archive_spool());
    act(Action::Tap { x: 410., y: 26. });
    swipe(200., 55.);
    swipe(313., 295.);
    assert!(!state.get_status_visible());
    open_menu();
    assert!(
        !state.get_update_error(),
        "status alone started an OTA check"
    );
    act(Action::Tap { x: 424., y: 265. });
    assert!(state.get_update_page_visible());
    assert!(!state.get_update_beta());
    assert!(!state.get_update_available());
    assert_eq!(state.get_available_version(), "0.2.11 (Demo)");
    tap(389., 119.);
    assert!(state.get_update_beta());
    assert!(state.get_update_available());
    assert_eq!(state.get_available_version(), "0.3.0-beta.3 (Demo)");
    assert!(!state.get_update_confirming());
    assert!(!state.get_update_installing());
    tap(50., 28.);
    tap(424., 265.);
    assert!(state.get_update_beta());
    state.set_update_checking(true);
    tap(235., 119.);
    assert!(state.get_update_beta());
    state.set_update_checking(false);
    tap(235., 119.);
    assert!(!state.get_update_beta());
    assert!(!state.get_update_available());
    assert_eq!(state.get_available_version(), "0.2.11 (Demo)");
    tap(389., 119.);
    tap(100., 280.);
    assert!(state.get_update_confirming());
    tap(235., 119.);
    assert!(state.get_update_beta());
    tap(100., 280.);
    assert!(!state.get_update_confirming());
    tap(100., 280.);
    tap(345., 280.);
    assert!(!state.get_update_error());
    assert!(state.get_update_installing());
    let tick = |seconds| {
        let start = model.borrow().update_started.unwrap();
        advance_update(&state, &mut model.borrow_mut(), start + Duration::from_secs(seconds));
    };
    assert_eq!(state.get_update_progress(), -1);
    tick(1);
    assert_eq!(state.get_update_progress(), 0);
    tick(5);
    assert_eq!(state.get_update_progress(), 50);
    tap(235., 119.);
    assert!(state.get_update_beta());
    tap(50., 28.);
    assert!(state.get_update_page_visible());
    swipe(12., 150.);
    assert!(state.get_update_page_visible());
    for seconds in 9..=13 {
        tick(seconds);
        assert_eq!(state.get_update_progress(), 100);
        assert_eq!(state.get_update_countdown(), 14 - seconds as i32);
        if seconds == 10 {
            swipe(5., 155.);
            assert!(state.get_update_installing() && state.get_update_page_visible());
        }
    }
    tick(14);
    assert!(!state.get_update_installing());
    assert!(!state.get_update_page_visible());
    assert_eq!(state.get_current_version(), "0.3.0-beta.3 (Demo)");
    open_menu();
    tap(424., 265.);
    assert!(!state.get_update_available());
    act(Action::Reset);
    assert_eq!(state.get_current_version(), "Simulator");
    act(Action::UpdateFailure { value: true });
    open_menu();
    tap(424., 265.);
    tap(389., 119.);
    tap(100., 280.);
    tap(345., 280.);
    tick(9);
    assert!(state.get_update_error());
    assert!(!state.get_update_installing());
    assert!(!state.get_update_available());
    assert!(!model.borrow().update_failure);
    tap(235., 280.);
    assert!(!state.get_update_error());
    assert!(state.get_update_available());
    tap(100., 280.);
    assert!(state.get_update_confirming());
    swipe(12., 150.);
    assert!(!state.get_update_confirming());
    assert!(!state.get_update_page_visible());
    assert!(!state.get_status_visible());
    open_menu();
    assert_eq!(model.borrow().plugin_version(), Some("Demo"));
    for (mode, link) in [
        (Mode::Basic, LinkState::Basic),
        (Mode::Checking, LinkState::Checking),
        (Mode::Denied, LinkState::Denied),
        (Mode::Offline, LinkState::Offline),
        (Mode::Nowifi, LinkState::NoWifi),
        (Mode::Legacy, LinkState::Plugin),
    ] {
        act(Action::Mode { value: mode });
        assert_eq!(state.get_device().link, link);
        assert!(state.get_status_visible());
        assert!(!state.get_can_choose_tag_spool());
        assert_eq!(state.get_can_archive_spool(), mode == Mode::Legacy);
        assert!(state.get_reader_available());
        let expected = match mode {
            Mode::Legacy => Some("Demo-Legacy"),
            Mode::Offline | Mode::Nowifi => None,
            Mode::Basic | Mode::Checking | Mode::Denied => None,
            Mode::Sticker => Some("Demo-NFC"),
            Mode::Online => Some("Demo"),
        };
        assert_eq!(model.borrow().plugin_version(), expected);
        assert_eq!(state.get_device().plugin_version.as_str(), expected.unwrap_or(""));
        assert_eq!(state.get_device().plugin_outdated, mode == Mode::Legacy);
    }
    act(Action::Mode { value: Mode::Offline });
    assert_eq!(model.borrow().plugin_version(), Some("Demo-Legacy"));
    assert_eq!(state.get_device().plugin_version.as_str(), "Demo-Legacy");
    assert!(!state.get_device().import_enabled);
    assert!(!state.get_can_choose_tag_spool());
    tap(100., 202.);
    assert!(!state.get_printer_page());
    tap(200., 140.);
    assert!(state.get_features_page());
    tap(350., 68.);
    assert!(state.get_connection_tab());
    close_menu();
    assert!(!state.get_features_page());
    open_menu();
    act(Action::Tap { x: 60., y: 18. });
    assert!(!state.get_status_visible());
    advance(190);
    tap(220., 285.);
    assert!(!state.get_spool_picker());
    act(Action::Language {
        value: Language::En,
    });
    assert!(state.get_status_text().contains("Place a spool"));
    act(Action::Reset);
    act(Action::Tag { value: Tag::Bambu });
    act(Action::Tag { value: Tag::None });
    assert!(model.borrow().tag == Tag::None);
    assert_eq!(model.borrow().scanned_spool(), Some(Spool::Bambu));
    open_menu();
    close_menu();
    assert!(state.get_has_spool());
    assert_eq!(state.get_material_name(), "PLA Basic");
    assert!(state.get_show_bambu_color_code());
    assert_eq!(state.get_bambu_color_code(), "10101");
    assert!(
        state
            .get_temperature_parameters()
            .contains("Düse 190–230 °C")
    );
    assert!(state.get_drying_parameters().contains("55 °C"));
    assert_eq!(state.get_tag_uid(), "04213243");
    assert_eq!(state.get_external_id(), "102132435465768798A9BACBDCEDFE0F");
    assert_eq!(state.get_filaman_spool_id(), "#42");

    let pixels = || {
        let mut frame = SharedPixelBuffer::<Rgb8Pixel>::new(WIDTH, HEIGHT);
        platform::update_timers_and_animations();
        view.window().request_redraw();
        display.draw_if_needed(|renderer| {
            renderer.render(frame.make_mut_slice(), WIDTH as usize);
        });
        frame
    };
    // A solid test image makes the zoom test independent of downloaded product photos.
    let mut image = SharedPixelBuffer::<Rgb8Pixel>::new(20, 20);
    image.make_mut_bytes().fill(240);
    state.set_spool_image(slint::Image::from_rgb8(image));
    state.set_has_spool_image(true);
    let summary = pixels();
    tap(100., 110.);
    let zoom = pixels();
    let center = ((HEIGHT / 2 * WIDTH + WIDTH / 2) * 3) as usize;
    assert_eq!(&zoom.as_bytes()[center..center + 3], &[240; 3]);
    tap(310., 185.);
    assert_eq!(pixels().as_bytes(), summary.as_bytes());
    tap(100., 110.);
    tap(452., 26.);
    assert_eq!(pixels().as_bytes(), summary.as_bytes());
    state.set_has_spool_image(false);
    let missing = pixels();
    tap(100., 110.);
    assert_eq!(pixels().as_bytes(), missing.as_bytes());

    // Two visibly distinct colors exercise both halves of the full-screen preview.
    let mut sample = fixtures::spool_data(Spool::Bambu);
    sample.colors = vec![[247, 78, 2, 128]];
    spool_view::render(&state, &sample, true);
    assert!(state.get_spool_details().iter().any(|row| row.value == "#F74E0280 · Deckkraft 50 %"));
    sample.colors = vec![[255, 170, 0, 255], [0, 85, 255, 255]];
    spool_view::render(&state, &sample, true);
    assert!(state.get_spool_details().iter().any(|row| row.value == "#0055FFFF"));
    let details = pixels();
    tap(340., 95.);
    let preview = pixels();
    let row = &preview.as_bytes()[150 * WIDTH as usize * 3..];
    assert_eq!(&row[300..303], &[255, 170, 0]);
    assert_eq!(&row[1080..1083], &[0, 85, 255]);
    // The hint stays legible on a bright photo and on both swatch colors.
    for frame in [&zoom, &preview] {
        let hint = &frame.as_bytes()[(283 * WIDTH * 3) as usize..(307 * WIDTH * 3) as usize];
        assert!(hint.chunks_exact(3).any(|rgb| rgb.iter().all(|&v| v > 220)));
    }
    tap(240., 295.);
    assert_eq!(pixels().as_bytes(), details.as_bytes());
    tap(340., 95.);
    open_menu();
    close_menu();
    assert_eq!(pixels().as_bytes(), preview.as_bytes());
    tap(200., 260.);
    assert!(!state.get_choosing_location());
    assert_eq!(pixels().as_bytes(), details.as_bytes());

    tap(440., 262.);
    assert!(!state.get_tag_dialog());
    tap(110., 265.); // Tap outside the actions without activating the location underneath.
    assert!(!state.get_choosing_location());
    tap(440., 262.);
    tap(350., 206.);
    assert!(state.get_tag_dialog());
    assert!(state.get_tag_target().contains("#42"));
    assert!(!state.get_tag_can_confirm());
    tap(452., 26.);
    assert!(!state.get_tag_dialog());
    tap(140., 262.);
    assert!(state.get_choosing_location());
    tap(120., 285.);
    assert!(state.get_confirming_archive());
    assert!(state.get_location_prompt().contains("Bestand"));
    tap(100., 285.);
    assert!(!state.get_confirming_archive());
    assert!(state.get_choosing_location());
    assert!(state.get_location_prompt().is_empty());
    swipe(240., 55.);
    assert!(state.get_choosing_location());
    assert!(!state.get_status_visible());
    tap(210., 230.);
    assert!(!state.get_choosing_location());
    assert!(state.get_current_location_label().contains("Lager im Keller"));
    sample.colors.clear();
    spool_view::render(&state, &sample, true);
    assert!(state.get_color_code().is_empty());
    assert!(!state.get_has_secondary_color());
    assert!(!state.get_spool_details().iter().any(|row| row.label == "Farbe (RGBA)"));

    act(Action::Tag {
        value: Tag::Prusament,
    });
    assert_eq!(state.get_material_name(), "Prusament PLA Galaxy Black");
    assert!(!state.get_show_bambu_color_code());
    assert!(
        state
            .get_temperature_parameters()
            .contains("Düse 205–220 °C")
    );
    assert!(
        state.get_drying_parameters().is_empty(),
        "previous spool data remained visible"
    );

    act(Action::Mode {
        value: Mode::Offline,
    });
    assert!(state.get_filaman_offline());
    assert!(state.get_has_spool());
    assert!(!state.get_can_choose_tag_spool());
    assert!(!state.get_can_write_spool());

    let offline_summary = pixels();
    tap(265., 115.);
    let uniform = pixels();
    let sample = &uniform.as_bytes()[center..center + 3];
    assert_eq!(sample, &[0x3D, 0x3E, 0x3D]);
    // Only the bottom hint may shade the original filament color.
    assert!(uniform.as_bytes()[..(266 * WIDTH * 3) as usize]
        .chunks_exact(3)
        .all(|rgb| rgb == sample));
    tap(215., 100.);
    assert_eq!(pixels().as_bytes(), offline_summary.as_bytes());
    tap(440., 262.);
    tap(340., 162.);
    let table = pixels();
    assert!(table.as_bytes() != offline_summary.as_bytes());
    // The device can deliver a complete drag before Slint's delayed press fires.
    let drag_table = |start: f32, end: f32| {
        let window = view.window();
        let button = PointerEventButton::Left;
        let pos = |y| LogicalPosition::new(220., y);
        window.dispatch_event(WindowEvent::PointerPressed { position: pos(start), button });
        for i in 1..=4 {
            DRAG_TIME.set(DRAG_TIME.get() + Duration::from_millis(18));
            platform::update_timers_and_animations();
            let position = pos(start + (end - start) * i as f32 / 4.);
            window.dispatch_event(WindowEvent::PointerMoved { position });
        }
        window.dispatch_event(WindowEvent::PointerReleased { position: pos(end), button });
        window.dispatch_event(WindowEvent::PointerExited);
        DRAG_TIME.set(DRAG_TIME.get() + Duration::from_millis(500));
        platform::update_timers_and_animations();
    };
    drag_table(240., 65.);
    let scrolled = pixels();
    let body = (54 * WIDTH * 3) as usize..(306 * WIDTH * 3) as usize;
    assert!(!state.get_status_visible());
    assert!(table.as_bytes()[body.clone()] != scrolled.as_bytes()[body.clone()], "fast swipe did not scroll");
    drag_table(75., 250.);
    assert!(pixels().as_bytes() == table.as_bytes(), "cannot return to first row");
    swipe(240., 65.);
    assert!(pixels().as_bytes() != table.as_bytes(), "slow swipe did not scroll");
    drag_table(75., 250.);
    assert!(pixels().as_bytes() == table.as_bytes());
    drag_table(294., 95.);
    assert!(!state.get_status_visible(), "list drag opened device status");
    let scrolled = pixels();
    assert!(table.as_bytes()[body.clone()] != scrolled.as_bytes()[body], "bottom row swipe did not scroll");
    open_menu();
    close_menu();
    assert_eq!(pixels().as_bytes(), scrolled.as_bytes());
    tap(452., 26.);
    assert_eq!(pixels().as_bytes(), offline_summary.as_bytes());
    state.invoke_manage_location();
    open_menu();
    close_menu();
    assert!(state.get_choosing_location());
    state.invoke_location_selected(1);
    assert_eq!(state.get_device().pending, 1);
    act(Action::Mode {
        value: Mode::Checking,
    });
    assert_eq!(state.get_device().pending, 1);
    assert!(!state.get_has_location_action());
    act(Action::Mode {
        value: Mode::Online,
    });
    assert_eq!(state.get_device().pending, 0);
    act(Action::Tag { value: Tag::None });
    assert!(state.get_has_spool());
    assert_eq!(model.borrow().scanned_spool(), Some(Spool::Prusament));
    tap(452., 26.);
    assert!(!state.get_has_spool());
    assert_eq!(model.borrow().scanned_spool(), None);
    tap(220., 235.);
    assert!(state.get_tag_kind_picker());
    tap(240., 105.);
    assert!(state.get_spool_picker());
    let step = Rc::new(std::cell::Cell::new(0));
    let observed = step.clone();
    state.on_spool_choice_step(move |direction| observed.set(direction));
    tap(345., 235.);
    assert_eq!(step.get(), 0);
    state.set_spool_choice_next(true);
    tap(345., 235.);
    assert_eq!(step.get(), 1);
    state.set_spool_choice_next(false);
    state.set_spool_choice_previous(true);
    tap(125., 235.);
    assert_eq!(step.get(), -1);
    state.set_spool_choice_previous(false);
    open_menu();
    close_menu();
    assert!(state.get_spool_picker());
    tap(235., 155.);
    assert!(state.get_tag_target().contains("#73"));
    assert!(state.get_tag_dialog());
    assert!(!state.get_tag_can_confirm());

    act(Action::Tag { value: Tag::Ntag });
    state.set_tag_busy(true);
    swipe(312., 125.);
    assert!(!state.get_status_visible());
    state.set_tag_busy(false);
    open_menu();
    close_menu();
    assert!(state.get_tag_dialog());
    assert!(!model.borrow().written());
    assert!(state.get_tag_can_confirm());
    act(Action::Fault {
        value: Fault::Interrupted,
    });
    tap(310., 283.);
    assert!(!state.get_tag_assigned());
    assert!(state.get_tag_prompt().contains("unterbrochen"));
    assert!(model.borrow().bound_spool().is_none());
    assert!(!state.get_tag_can_confirm());

    act(Action::Tag { value: Tag::Ntag });
    assert!(state.get_tag_prompt().contains("fortsetzen"));
    act(Action::Fault {
        value: Fault::Readback,
    });
    tap(310., 283.);
    assert!(
        state
            .get_tag_prompt()
            .contains("Rücklesekontrolle fehlgeschlagen")
    );
    assert!(model.borrow().written());
    assert!(model.borrow().bound_spool().is_none());

    act(Action::Tag { value: Tag::Ntag });
    tap(310., 283.);
    assert_eq!(state.get_tag_prompt(), "Sticker verifiziert und zugeordnet");
    act(Action::Language {
        value: Language::En,
    });
    assert_eq!(state.get_tag_prompt(), "Sticker verified and assigned");
    assert!(!state.get_tag_can_confirm());
    assert_eq!(model.borrow().bound_spool(), Some(Spool::Prusament));
    state.invoke_cancel_tag_write();
    assert_eq!(state.get_material_name(), "Prusament PLA Galaxy Black");
    assert_eq!(state.get_tag_uid(), "04213243546576");
    assert_eq!(state.get_filaman_spool_id(), "#73");

    // Home is reachable even with a sticker present. Archiving leaves its UID usable.
    tap(452., 26.);
    assert!(!state.get_has_spool());
    assert!(state.get_can_create_spool());
    act(Action::Tag { value: Tag::Ntag });
    tap(204., 262.);
    state.invoke_archive_spool();
    state.invoke_archive_spool();
    assert!(state.get_archived());
    assert_eq!(state.get_filaman_spool_id(), "#73");
    assert!(!state.get_has_location_action());
    assert!(!state.get_can_write_spool());
    act(Action::Tag { value: Tag::None });
    act(Action::Tag { value: Tag::Ntag });
    assert!(state.get_archived());
    act(Action::Mode { value: Mode::Sticker });
    assert!(!state.get_can_clear_sticker());
    act(Action::Mode { value: Mode::Online });
    act(Action::Tag { value: Tag::None });
    assert!(state.get_has_spool() && state.get_can_clear_sticker());
    tap(440., 262.);
    tap(340., 210.);
    assert!(state.get_clearing_sticker());
    assert!(!state.get_tag_can_confirm());
    assert!(state.get_tag_prompt().contains("same sticker"));
    act(Action::Tag { value: Tag::Locked });
    assert!(!state.get_tag_can_confirm());
    assert!(state.get_tag_prompt().contains("Wrong sticker"));
    act(Action::Tag { value: Tag::Ntag });
    assert!(state.get_tag_can_confirm());
    act(Action::Tag { value: Tag::None });
    assert!(!state.get_tag_can_confirm());
    tap(452., 26.);
    assert!(model.borrow().written());
    assert!(!state.get_clearing_sticker());
    assert!(state.get_archived());
    state.invoke_clear_sticker();
    act(Action::Tag { value: Tag::Ntag });
    tap(452., 26.); // A destructive confirmation has an explicit Cancel button.
    assert!(state.get_clearing_sticker());
    tap(92., 283.);
    assert!(!state.get_clearing_sticker());
    assert!(model.borrow().written());
    state.invoke_clear_sticker();
    tap(310., 283.);
    assert!(state.get_tag_assigned());
    tap(240., 285.);
    assert!(!state.get_has_spool());
    assert!(!model.borrow().written());
    tap(220., 235.);
    tap(240., 104.);
    tap(240., 110.);
    tap(310., 283.);
    assert!(state.get_tag_assigned());
    state.invoke_cancel_tag_write();
    assert_eq!(state.get_filaman_spool_id(), "#42");
    model.borrow_mut().archived.clear();

    // An assigned sticker gets its display data from FilaMan, including after a cache round trip.
    use crate::filaman_details::NativeDetails;
    let item: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/filaman-sticker.json")).unwrap();
    let details = NativeDetails::parse(&item).unwrap();
    assert_eq!(details.choice_label(), "Bambu Lab PLA Translucent · Orange (13301)");
    let cached: NativeDetails = serde_json::from_slice(&serde_json::to_vec(&details).unwrap()).unwrap();
    assert_eq!(cached, details);
    let data = cached.to_spool(item["external_id"].as_str().unwrap(), item["rfid_uid"].as_str().unwrap());
    assert_eq!(data.empty_container_weight_g, None);
    assert!(matches!(&data.product_reference, spool::ProductReference::FilaMan {
        article_number: Some(code), image_url: Some(url)
    } if code == "13301" && url.starts_with("https://store.bblcdn.eu/")));
    state.set_german(true);
    state.set_filaman_spool_id("#66".into());
    state.set_has_spool_image(false);
    spool_view::render(&state, &data, true);
    assert_eq!(state.get_material_name(), "Bambu Lab PLA Translucent");
    assert_eq!(state.get_color_code(), "#F74E02FF");
    assert_eq!(state.get_color_name(), "Orange (13301)");
    assert_eq!(state.get_tag_uid(), data.tag_uid.as_str());
    assert_eq!(state.get_external_id(), data.external_id.as_str());
    assert!(state.get_physical_parameters().contains("Rest 1000 g"));
    assert_eq!(state.get_temperature_parameters(), "Düse 200–240 °C · Bett 35 °C");
    assert_eq!(state.get_drying_parameters(), "Trocknen 55 °C / 8.0 h");
    assert!(state.get_spool_details().iter().any(|row| row.value == "345 m"));

    // Review the wizard in both languages and verify that a blank sticker is
    // checked before the simulated spool is created.
    act(Action::Reset);
    state.invoke_start_spool_wizard();
    assert_eq!(state.get_wizard_step(), 1);
    tap(100., 96.);
    // A long material list must not leave the short maker list scrolled off screen.
    let rows = (1..=16).map(|id| WizardChoice {
        id, name: format!("Material {id}").into(), ..Default::default()
    }).collect::<Vec<_>>();
    state.set_wizard_choices(ModelRc::new(VecModel::from(rows)));
    let before = pixels();
    drag_table(224., 80.);
    assert!(before.as_bytes() != pixels().as_bytes(), "material list did not scroll");
    tap(26., 26.);
    assert_eq!(state.get_wizard_step(), 1);
    pixels();
    tap(100., 96.);
    assert_eq!(state.get_wizard_step(), 2);
    tap(100., 96.);
    assert_eq!(state.get_wizard_step(), 3);
    tap(100., 96.);
    assert_eq!(state.get_wizard_step(), 4);
    act(Action::Language { value: Language::En });
    tap(270., 177.);
    assert_eq!(state.get_wizard_step(), 5);
    tap(100., 283.);
    assert_eq!(state.get_wizard_step(), 6);
    tap(100., 145.);
    assert_eq!(state.get_wizard_step(), 4);
    assert_eq!(state.get_wizard_location(), "Trockenbox 1");
    tap(380., 285.);
    assert!(state.get_creating_spool());
    assert!(state.get_tag_prompt().contains("Place a blank NFC sticker"));
    tap(26., 26.);
    assert_eq!(state.get_wizard_step(), 4);
    assert_eq!(state.get_wizard_location(), "Trockenbox 1");
    tap(452., 26.);
    assert_eq!(state.get_wizard_step(), 0);
    assert!(!state.get_tag_dialog());
    assert!(model.borrow().created.is_empty());
    state.invoke_start_spool_wizard();
    for _ in 0..3 { tap(100., 96.); }
    tap(270., 177.);
    tap(100., 283.);
    tap(100., 145.);
    tap(380., 285.);
    assert!(state.get_tag_dialog());
    assert!(model.borrow().created.is_empty());
    assert!(!state.get_tag_can_confirm());
    act(Action::Tag { value: Tag::Locked });
    assert!(!state.get_tag_can_confirm());
    act(Action::Tag { value: Tag::Ntag });
    assert!(state.get_tag_can_confirm());
    state.invoke_label_save(0, true);
    tap(310., 283.);
    assert!(state.get_tag_assigned());
    assert_eq!(state.get_tag_prompt(), "Spool created and sticker assigned");
    assert!(state.get_label_result().contains("#100"));
    state.set_label_notice(false);
    state.invoke_label_save(0, false);
    assert_eq!(model.borrow().created.len(), 1);
    assert_eq!(model.borrow().bound_spool(), Some(Spool::Created(100)));
    state.invoke_cancel_tag_write();
    assert_eq!(state.get_filaman_spool_id(), "#100");
    assert!(state.get_current_location_label().contains("Trockenbox 1"));
    // A created spool remains selectable, including beyond the first page.
    {
        let mut model = model.borrow_mut();
        let data = model.created.get(&100).unwrap().clone();
        for _ in 0..9 {
            model.create_spool(data.clone(), 1);
        }
    }
    connect(&view, &model);
    state.invoke_choose_tag_spool();
    assert!(state.get_spool_choice_next());
    assert!(!state.get_spool_choice_previous());
    state.invoke_spool_choice_step(1);
    assert!(!state.get_spool_choice_next());
    assert!(state.get_spool_choice_previous());
    state.invoke_spool_choice_step(-1);
    assert!(!state.get_spool_choice_previous());
    state.invoke_cancel_tag_write();
    act(Action::Tag { value: Tag::Ntag });
    state.invoke_clear_sticker();
    assert!(state.get_clearing_sticker());
    tap(310., 283.);
    assert!(state.get_tag_assigned());
    assert!(!model.borrow().written());
    tap(240., 285.);
    assert!(!state.get_has_spool());

    // A location tag consumes the selected spool, including on a no-op.
    act(Action::Reset);
    act(Action::Tag { value: Tag::Bambu });
    act(Action::Tag { value: Tag::None });
    act(Action::Mode { value: Mode::Offline });
    act(Action::Tag { value: Tag::Location });
    assert_eq!(model.borrow().location(Spool::Bambu), (3, true));
    act(Action::Tag { value: Tag::None });
    act(Action::Tag { value: Tag::Location });
    assert!(state.get_status_text().contains("zuerst"));
    act(Action::Tag { value: Tag::Bambu });
    act(Action::Tag { value: Tag::Location });
    assert!(state.get_status_text().contains("bereits"));
    act(Action::Mode { value: Mode::Online });
    state.invoke_manage_location();
    state.invoke_archive_spool();
    state.invoke_archive_spool();
    act(Action::Tag { value: Tag::Bambu });
    act(Action::Tag { value: Tag::Location });
    assert_eq!(model.borrow().location(Spool::Bambu).0, 3);
    assert!(state.get_status_text().contains("nicht verschoben"));

    // Location stickers use the same confirmation and verification path.
    act(Action::Reset);
    tap(220., 235.);
    tap(240., 175.);
    assert!(state.get_writing_location() && state.get_spool_picker());
    tap(200., 211.);
    act(Action::Tag { value: Tag::Ntag });
    assert!(state.get_tag_can_confirm());
    state.invoke_confirm_tag_write(false);
    assert!(state.get_tag_assigned());
    assert_eq!(model.borrow().written_location(), Some(4));
    state.invoke_cancel_tag_write();
    assert!(!state.get_writing_location());
    act(Action::Tag { value: Tag::Bambu });
    act(Action::Tag { value: Tag::Ntag });
    assert_eq!(model.borrow().location(Spool::Bambu).0, 4);
    act(Action::Tag { value: Tag::None });
    act(Action::Tag { value: Tag::Ntag });
    assert_eq!(state.get_sticker_location(), "Trockenbox 2");
    assert_eq!(state.get_location_count(), 1);
    tap(452., 26.);
    assert!(state.get_sticker_location().is_empty());
    act(Action::Tag { value: Tag::None });
    act(Action::Tag { value: Tag::Ntag });
    assert_eq!(state.get_sticker_location(), "Trockenbox 2");
    act(Action::Tag { value: Tag::None });
    tap(440., 262.);
    tap(340., 207.); // Tapping the location card only dismisses the menu.
    assert!(!state.get_clearing_sticker());
    tap(440., 262.);
    tap(210., 263.);
    assert!(state.get_clearing_sticker() && !state.get_tag_can_confirm());
    act(Action::Tag { value: Tag::Location });
    assert!(!state.get_tag_can_confirm());
    act(Action::Tag { value: Tag::Ntag });
    assert!(state.get_tag_can_confirm());
    state.invoke_confirm_tag_write(true);
    assert!(state.get_tag_assigned());
    assert_eq!(model.borrow().written_location(), None);
    assert_eq!(model.borrow().location(Spool::Bambu).0, 4);
    state.invoke_cancel_tag_write();
    assert!(state.get_sticker_location().is_empty());
    act(Action::Tag { value: Tag::Location });
    act(Action::Mode { value: Mode::Offline });
    assert_eq!(state.get_sticker_location(), "Trockenbox 1");
    assert!(!state.get_can_clear_sticker());
    act(Action::Mode { value: Mode::Online });
    tap(440., 262.);
    tap(210., 263.);
    assert!(state.get_tag_can_confirm());
    state.invoke_confirm_tag_write(true);
    assert!(state.get_tag_assigned());
    assert!(model.borrow().location_tag(Tag::Location).is_none());
    state.invoke_cancel_tag_write();
    state.invoke_choose_location_tag();
    state.invoke_tag_spool_selected(2, "Regal C1".into());
    assert!(state.get_tag_can_confirm());
    state.invoke_confirm_tag_write(false);
    assert_eq!(model.borrow().location_tag(Tag::Location), Some(2));

    act(Action::Reset);
    act(Action::Review { empty: false });
    assert_eq!(state.get_candidates().row_count(), 2);
    tap(140., 113.);
    assert_eq!(state.get_review_id(), 114);
    tap(26., 26.);
    assert_eq!(state.get_review_id(), -1);
    assert!(state.get_reviewing());
    tap(452., 26.);
    assert!(!state.get_reviewing());
    assert!(state.get_status_text().contains("abgebrochen"));
    assert!(match_choices::decision("revision", -1).is_none());
    act(Action::Review { empty: true });
    assert_eq!(state.get_candidates().row_count(), 0);
    tap(112., 280.);
    assert_eq!(state.get_wizard_step(), 3);
    tap(26., 26.);
    assert!(state.get_reviewing());
    assert_eq!(state.get_wizard_step(), 0);
    tap(112., 280.);
    tap(452., 26.);
    assert!(!state.get_reviewing());
    assert_eq!(state.get_wizard_step(), 0);
    assert!(state.get_status_text().contains("abgebrochen"));
    act(Action::Review { empty: true });
    tap(112., 280.);
    tap(170., 98.);
    assert!(state.get_review_id() > 0);
    tap(396., 280.);
    assert_eq!(state.get_status_text(), "Spule angelegt");
    act(Action::Review { empty: true });
    tap(398., 280.);
    assert_eq!(state.get_review_id(), 0);
    assert!(state.get_reviewing());
    tap(398., 280.);
    assert_eq!(state.get_status_text(), "Filament und Spule angelegt");
}

#[test]
fn sticker_handles_sparse_and_multicolor_filaments() {
    use crate::filaman_details::NativeDetails;
    use serde_json::json;
    assert!(NativeDetails::parse(&json!({"id": 1})).is_none());
    let item = json!({"remaining_weight_g": 0, "filament": {
        "designation": "Two colors", "image_url": "https://store.bblcdn.eu.example/product.jpg",
        "colors": [
            {"position": 2, "color": {"hex_code": "#FF0000"}},
            {"position": 1, "color": {"hex_code": "#00220080"}},
            {"position": 3, "color": {"hex_code": "bad"}}
        ]
    }});
    let data = NativeDetails::parse(&item).unwrap().to_spool("", "04010203040506");
    assert_eq!(data.display_name(), "Two colors");
    assert_eq!(data.remaining_weight_g, Some(0.0));
    assert_eq!(data.colors, [[0, 34, 0, 128], [255, 0, 0, 255]]);
    assert!(matches!(data.product_reference, spool::ProductReference::FilaMan { image_url: None, .. }));
}
