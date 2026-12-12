use super::*;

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
    let act = |action| apply_action(action, &view, &state, &model);

    act(Action::Reset);
    assert!(state.get_can_choose_tag_spool());
    assert!(state.get_can_archive_spool());
    act(Action::Tap { x: 410., y: 26. });
    assert!(state.get_status_visible());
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
    }
    // The connection stays in place on the detail page. Only the left side goes back.
    act(Action::Tap { x: 410., y: 26. });
    assert!(state.get_status_visible());
    act(Action::Tap { x: 20., y: 28. });
    assert!(!state.get_status_visible());
    act(Action::Tap { x: 337., y: 42. });
    assert!(state.get_status_visible());
    act(Action::Tap { x: 125., y: 19. });
    assert!(!state.get_status_visible());
    act(Action::Tap { x: 220., y: 260. });
    assert!(!state.get_spool_picker());
    act(Action::Language {
        value: Language::En,
    });
    assert!(state.get_status_text().contains("Place a spool"));
    act(Action::Reset);
    act(Action::Tag { value: Tag::Bambu });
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
    assert!(state.get_identifier_parameters().contains("Tag UID"));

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

    state.invoke_manage_location();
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
    state.invoke_choose_tag_spool();
    assert!(state.get_spool_picker());
    state.invoke_tag_spool_selected(73, "Prusament PLA Galaxy Black".into());
    assert!(state.get_tag_dialog());
    assert!(!state.get_tag_can_confirm());

    act(Action::Tag { value: Tag::Ntag });
    assert!(state.get_tag_can_confirm());
    act(Action::Fault {
        value: Fault::Interrupted,
    });
    state.invoke_confirm_tag_write();
    assert!(state.get_tag_prompt().contains("unterbrochen"));
    assert!(model.borrow().bound_spool().is_none());
    assert!(!state.get_tag_can_confirm());

    act(Action::Tag { value: Tag::Ntag });
    assert!(state.get_tag_prompt().contains("fortsetzen"));
    act(Action::Fault {
        value: Fault::Readback,
    });
    state.invoke_confirm_tag_write();
    assert!(
        state
            .get_tag_prompt()
            .contains("Rücklesekontrolle fehlgeschlagen")
    );
    assert!(model.borrow().written());
    assert!(model.borrow().bound_spool().is_none());

    act(Action::Tag { value: Tag::Ntag });
    state.invoke_confirm_tag_write();
    assert_eq!(state.get_tag_prompt(), "Sticker verifiziert und zugeordnet");
    act(Action::Language {
        value: Language::En,
    });
    assert_eq!(state.get_tag_prompt(), "Sticker verified and assigned");
    assert!(!state.get_tag_can_confirm());
    assert_eq!(model.borrow().bound_spool(), Some(Spool::Prusament));
    state.invoke_cancel_tag_write();
    assert_eq!(state.get_material_name(), "Prusament PLA Galaxy Black");
}
