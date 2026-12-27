use alloc::{
    format,
    rc::{Rc, Weak},
    string::String,
    vec::Vec,
};
use core::cell::RefCell;

use embedded_hal_bus::spi::ExclusiveDevice;
use framework::framework::{Framework, FrameworkObserver, WebConfigMode};
use framework::utils::SpawnerHeapExt;
use hashbrown::HashMap;
use log::{error, info, warn};
use shared::reader::{ReaderEvent, ReaderKind, RfidReader, RfidReaderObserver, TagFormat, TagPayload, TagProtocol};
use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel};

use crate::{
    bambu_spool::BambuSpool,
    catalog::Catalog,
    diagnostics::LogBuffer,
    filaman::{ArchiveOutcome, FilaManLocation, FilaManScope, FilaManService, SpoolRegistration, StorageOutcome},
    image_loader,
    localization::{self, Language, LocalizationService},
    openprinttag_catalog,
    spool::{FilamentSpool, ProductReference},
};

mod nfc;
mod labels;
mod printer;
mod wizard;
mod review;
mod match_choices;
mod ota_progress;
mod spool_view;

slint::include_modules!();

fn device_status(service: &FilaManService) -> DeviceStatus {
    let link = if !service.integration_enabled() {
        LinkState::Disabled
    } else if !service.has_network() {
        LinkState::NoWifi
    } else if service.checking_connection() {
        LinkState::Checking
    } else if service.access_denied() {
        LinkState::Denied
    } else if service.is_offline() {
        LinkState::Offline
    } else {
        match service.integration_mode() {
            "plugin" => LinkState::Plugin,
            "native" => LinkState::Basic,
            _ => LinkState::Checking,
        }
    };
    let version = service.plugin_version().unwrap_or_default();
    // Only the advertised capabilities grant access. The version is a hint for older releases.
    let outdated = version.strip_prefix("0.")
        .and_then(|v| v.split_once('.'))
        .and_then(|(minor, _)| minor.parse::<u32>().ok())
        .is_some_and(|minor| minor < 3);
    let address = service.local_ipv4_address();
    let counts = service.inventory_counts();
    DeviceStatus {
        link,
        wifi_connected: address.is_some(),
        wifi_ip: address.unwrap_or_default().into(),
        inventory_spool_count: counts.map(|v| v.0 as i32).unwrap_or(-1),
        inventory_location_count: counts.map(|v| v.1 as i32).unwrap_or(-1),
        inventory_sync_age: service.inventory_sync_minutes().map(|minutes| format!("{minutes} min")).unwrap_or_default().into(),
        plugin_version: version.into(),
        plugin_outdated: outdated,
        has_inventory: service.has_inventory(),
        can_queue: service.can_queue_location(),
        import_enabled: service.can_import(),
        archive_enabled: service.can_archive(),
        move_enabled: service.plugin_moves(),
        binding_enabled: service.can_write_tags(),
        pending: service.pending_count() as i32,
    }
}

pub fn create_slint_app() -> AppWindow {
    AppWindow::new().expect("Failed to load Spool Scanner UI")
}

pub struct ReaderController {
    ui: slint::Weak<AppWindow>,
    framework: Rc<RefCell<Framework>>,
    diagnostics: Rc<RefCell<LogBuffer>>,
    catalog: Rc<RefCell<Catalog>>,
    filaman: Rc<FilaManService>,
    localization: Rc<LocalizationService>,
    ota: Rc<crate::ota::OtaService>,
    self_ref: Weak<RefCell<ReaderController>>,
    active_tray_uid: String,
    active_spool: Option<FilamentSpool>,
    pending_spool: Option<FilamentSpool>,
    pending_locations: Vec<FilaManLocation>,
    registered_spool_id: Option<u64>,
    inventory_scope: Option<FilaManScope>,
    armed_for_location: bool,
    nfc_session: Option<nfc::WriteSession>,
    wizard: Option<wizard::Wizard>,
    review: Option<review::Review>,
    displayed_sticker_uid: Option<[u8; 7]>,
    present_sticker: Option<([u8; 7], Vec<u8>)>,
    completed_creation: Option<(FilaManScope, u64, [u8; 7])>,
    spool_choice_page: u16,
    spool_choice_scope: Option<FilaManScope>,
    current_location_id: Option<u64>,
    offline_pending: bool,
    import_retry: bool,
    printer: printer::Printer,
    connectivity_timer: slint::Timer,
    _reader: Rc<RefCell<RfidReader>>,
}

pub fn init_app(
    ui: slint::Weak<AppWindow>,
    framework: Rc<RefCell<Framework>>,
    diagnostics: Rc<RefCell<LogBuffer>>,
    catalog: Rc<RefCell<Catalog>>,
    filaman: Rc<FilaManService>,
    localization: Rc<LocalizationService>,
    ota: Rc<crate::ota::OtaService>,
    spi_device: ExclusiveDevice<esp_hal::spi::master::SpiDmaBus<'static, esp_hal::Async>, esp_hal::gpio::Output<'static>, embassy_time::Delay>,
    signal: esp_hal::gpio::Input<'static>,
    reset: esp_hal::gpio::Output<'static>,
    reader_mode: shared::reader::ReaderMode,
) -> Rc<RefCell<ReaderController>> {
    let reader = shared::reader::init(spi_device, signal, reset, reader_mode, framework.borrow().spawner);
    let controller = Rc::new(RefCell::new(ReaderController {
        ui: ui.clone(),
        framework: framework.clone(),
        diagnostics,
        catalog,
        filaman,
        localization,
        ota,
        self_ref: Weak::new(),
        active_tray_uid: String::new(),
        active_spool: None,
        pending_spool: None,
        pending_locations: Vec::new(),
        registered_spool_id: None,
        inventory_scope: None,
        armed_for_location: false,
        nfc_session: None,
        wizard: None,
        review: None,
        displayed_sticker_uid: None,
        present_sticker: None,
        completed_creation: None,
        spool_choice_page: 1,
        spool_choice_scope: None,
        current_location_id: None,
        offline_pending: false,
        import_retry: false,
        printer: printer::Printer::default(),
        connectivity_timer: slint::Timer::default(),
        _reader: reader.clone(),
    }));
    controller.borrow_mut().self_ref = Rc::downgrade(&controller);
    let initial_language = controller.borrow().language();
    let initial_window = ui.unwrap();
    let initial_state = initial_window.global::<ReaderState>();
    initial_state.set_german(initial_language == Language::German);
    initial_state.set_status_text(localization::text(initial_language, "Starting RFID reader…", "RFID-Leser wird gestartet…").into());
    initial_state.set_current_version(env!("CARGO_PKG_VERSION").into());
    initial_state.set_update_beta(controller.borrow().ota.channel() == crate::ota::Channel::Beta);

    {
        let service = controller.borrow().filaman.clone();
        let weak_ui = ui.clone();
        let weak_controller = Rc::downgrade(&controller);
        initial_state.set_device(device_status(&service));
        controller.borrow().connectivity_timer.start(
            slint::TimerMode::Repeated,
            core::time::Duration::from_millis(500),
            move || {
                if let Some(window) = weak_ui.upgrade() {
                    let state = window.global::<ReaderState>();
                    state.set_device(device_status(&service));
                    state.set_can_create_spool(state.get_can_choose_tag_spool() && service.can_create_spool());
                    if let Some(controller) = weak_controller.upgrade() {
                        let mut controller = controller.borrow_mut();
                        controller.poll_printer();
                        controller.poll_web_write();
                        let scope_is_current = controller.inventory_scope.is_some()
                            && controller.inventory_scope == service.scope() && service.integration_enabled();
                        if controller.inventory_scope.is_some() && !scope_is_current {
                            controller.reset_filaman_context();
                        }
                        state.set_can_clear_sticker(scope_is_current && controller.displayed_sticker_uid.is_some()
                            && ((controller.registered_spool_id.is_some() && service.can_clear_sticker())
                                || (!state.get_sticker_location().is_empty() && service.can_clear_location()))
                            && state.get_can_choose_tag_spool());
                        state.set_can_write_spool(!state.get_archived() && scope_is_current && controller.registered_spool_id.is_some()
                            && !controller.offline_pending && state.get_can_choose_tag_spool());
                    }
                }
            },
        );
    }

    {
        let weak = Rc::downgrade(&controller);
        ui.unwrap().global::<ReaderState>().on_location_selected(move |location_id| {
            if let Some(controller) = weak.upgrade() {
                controller.borrow_mut().select_location(location_id);
            }
        });
    }
    {
        let weak = Rc::downgrade(&controller);
        ui.unwrap().global::<ReaderState>().on_cancel_import(move || {
            if let Some(controller) = weak.upgrade() {
                controller.borrow_mut().cancel_import();
            }
        });
    }
    {
        let weak = Rc::downgrade(&controller);
        ui.unwrap().global::<ReaderState>().on_manage_location(move || {
            if let Some(controller) = weak.upgrade() {
                controller.borrow_mut().open_location_management();
            }
        });
    }
    {
        let weak = Rc::downgrade(&controller);
        ui.unwrap().global::<ReaderState>().on_go_home(move || {
            if let Some(controller) = weak.upgrade() {
                let mut controller = controller.borrow_mut();
                controller.active_tray_uid.clear();
                controller.active_spool = None;
                controller.reset_filaman_context();
                controller.show_status(controller.t("Place a spool or NFC tag on the reader", "Spule oder NFC-Tag auflegen"));
            }
        });
    }
    {
        let weak = Rc::downgrade(&controller);
        ui.unwrap().global::<ReaderState>().on_archive_spool(move || {
            if let Some(controller) = weak.upgrade() {
                controller.borrow_mut().archive_spool();
            }
        });
    }
    {
        let weak = Rc::downgrade(&controller);
        ui.unwrap().global::<ReaderState>().on_select_update_channel(move |beta| {
            if let Some(controller) = weak.upgrade() {
                controller.borrow_mut().select_update_channel(beta);
            }
        });
    }
    {
        let weak = Rc::downgrade(&controller);
        ui.unwrap().global::<ReaderState>().on_update_page_opened(move || {
            if let Some(controller) = weak.upgrade() {
                controller.borrow_mut().check_for_firmware_update();
            }
        });
    }
    {
        let weak = Rc::downgrade(&controller);
        ui.unwrap().global::<ReaderState>().on_update_install_confirmed(move || {
            if let Some(controller) = weak.upgrade() {
                controller.borrow_mut().install_firmware_update();
            }
        });
    }

    nfc::connect_ui(&controller, &initial_window);
    wizard::connect(&controller);
    review::connect(&controller);
    printer::connect(&controller);

    let reader_observer: Rc<RefCell<dyn RfidReaderObserver>> = controller.clone();
    reader.borrow_mut().subscribe(Rc::downgrade(&reader_observer));

    let framework_observer: Rc<RefCell<dyn FrameworkObserver>> = controller.clone();
    framework.borrow_mut().subscribe(Rc::downgrade(&framework_observer));

    controller
}

impl ReaderController {
    fn language(&self) -> Language {
        self.localization.language()
    }

    fn t(&self, english: &'static str, german: &'static str) -> &'static str {
        localization::text(self.language(), english, german)
    }
    fn log_info(&self, message: &str) {
        info!("{}", message);
        self.diagnostics.borrow_mut().info(message);
    }

    fn log_warn(&self, message: &str) {
        warn!("{}", message);
        self.diagnostics.borrow_mut().warn(message);
    }

    fn log_error(&self, message: &str) {
        error!("{}", message);
        self.diagnostics.borrow_mut().error(message);
    }

    fn select_update_channel(&mut self, beta: bool) {
        use crate::ota::Channel;
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        if state.get_update_checking() || state.get_update_installing() || state.get_update_confirming() {
            return;
        }
        let channel = if beta { Channel::Beta } else { Channel::Stable };
        if self.ota.channel() == channel {
            return;
        }
        if let Err(error) = self.ota.set_channel(channel) {
            self.log_warn(&error);
            state.set_update_available(false);
            state.set_available_version("".into());
            state.set_update_error(true);
            state.set_update_error_text(self.t("Could not change channel. Try again.", "Kanalwechsel fehlgeschlagen. Bitte erneut versuchen.").into());
            return;
        }
        state.set_update_beta(beta);
        self.check_for_firmware_update();
    }

    fn check_for_firmware_update(&mut self) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_update_checking(true);
        state.set_update_available(false);
        state.set_update_error(false);
        state.set_update_installing(false);
        state.set_update_confirming(false);
        state.set_available_version("".into());
        state.set_update_error_text("".into());
        state.set_update_progress(-1);
        state.set_update_countdown(0);
        self.log_info("Checking for a firmware update from the device display");
        if let Err(error) = self.ota.check() {
            self.on_ota_failed(&error);
        }
    }

    fn install_firmware_update(&mut self) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        if !state.get_update_available() || state.get_update_installing() {
            state.set_update_confirming(false);
            return;
        }

        state.set_update_confirming(false);
        state.set_update_installing(true);
        state.set_update_progress(-1);
        state.set_update_countdown(0);
        self.log_info("Firmware update confirmed from the device display");
        if let Err(error) = self.ota.install(state.get_available_version().as_str()) {
            self.on_ota_failed(&error);
        }
    }

    fn close_location_selection(&self) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_choosing_location(false);
        state.set_moving_existing_spool(false);
        state.set_confirming_archive(false);
        state.set_filaman_busy(false);
        state.set_location_prompt("".into());
    }

    fn reset_filaman_context(&mut self) {
        self.close_review();
        self.pending_spool = None;
        self.pending_locations.clear();
        self.registered_spool_id = None;
        self.inventory_scope = None;
        self.armed_for_location = false;
        self.current_location_id = None;
        self.import_retry = false;
        self.offline_pending = false;
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_archived(false);
        state.set_native_sticker(false);
        self.displayed_sticker_uid = None;
        state.set_sticker_location("".into());
        state.set_can_clear_sticker(false);
        state.set_has_location_action(false);
        state.set_can_write_spool(false);
        state.set_offline_pending(false);
        state.set_current_location_label("".into());
        state.set_filaman_spool_id("".into());
        state.set_locations(ModelRc::new(VecModel::from(Vec::<LocationChoice>::new())));
        self.close_location_selection();
    }

    fn update_location_choices(&self) {
        let choices: Vec<LocationChoice> = self
            .pending_locations
            .iter()
            .filter(|location| location.id <= i32::MAX as u64)
            .map(|location| LocationChoice {
                id: location.id as i32,
                current: Some(location.id) == self.current_location_id,
                name: SharedString::from(location.name.clone()),
            })
            .collect();
        self.ui
            .unwrap()
            .global::<ReaderState>()
            .set_locations(ModelRc::new(VecModel::from(choices)));
    }

    fn start_filaman_preparation(&mut self, spool: FilamentSpool) {
        self.reset_filaman_context();
        let Some(scope) = self.filaman.scope().filter(|_| self.filaman.integration_enabled()) else {
            return;
        };

        self.inventory_scope = Some(scope.clone());
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_filaman_busy(true);
        state.set_status_text(self.t("Checking FilaMan inventory…", "FilaMan-Bestand wird geprüft…").into());

        let service = self.filaman.clone();
        let weak = self.self_ref.clone();
        let spawner = self.framework.borrow().spawner;
        if spawner
            .spawn_heap(async move {
                let result = service.prepare_spool(&spool).await;
                if let Some(controller) = weak.upgrade() {
                    controller.borrow_mut().finish_filaman_preparation(spool, scope, result);
                }
            })
            .is_err()
        {
            state.set_filaman_busy(false);
            state.set_status_text(
                self.t("Could not start FilaMan lookup", "FilaMan-Abfrage konnte nicht gestartet werden")
                    .into(),
            );
            self.log_warn("Could not start FilaMan spool lookup task");
        }
    }

    fn finish_filaman_preparation(&mut self, spool: FilamentSpool, scope: FilaManScope, result: Result<SpoolRegistration, String>) {
        if spool.external_id != self.active_tray_uid || self.filaman.scope().as_ref() != Some(&scope) {
            self.log_info(&format!("Ignoring stale FilaMan lookup for external ID {}", spool.external_id));
            return;
        }

        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_filaman_busy(false);
        match result {
            Ok(SpoolRegistration::Archived(id)) => self.show_archived_spool(id),
            Ok(SpoolRegistration::Existing {
                spool_id,
                location_id,
                location_name,
                locations,
                offline,
            }) => {
                self.show_registered_spool(spool_id, scope, location_id, location_name, locations, offline);
            }
            Ok(SpoolRegistration::New {
                locations,
                offline,
                inventory_known,
            }) => {
                if !self.filaman.can_import() {
                    state.set_status_text(if offline && !inventory_known {
                        self.t("Offline inventory is not available yet", "Offline-Inventar ist noch nicht verfügbar")
                    } else {
                        self.t("Update the scanner plugin for filament matching.", "Für den Filamentabgleich das Scanner-Plugin aktualisieren.")
                    }.into());
                    return;
                }
                self.offline_pending = false;
                state.set_offline_pending(false);
                self.pending_spool = Some(spool);
                self.armed_for_location = true;
                self.pending_locations = locations;
                self.update_location_choices();
                state.set_location_prompt(
                    if self.pending_locations.is_empty() {
                        if offline && !inventory_known {
                            self.t(
                                "Offline inventory is not available yet",
                                "Offline-Inventar ist noch nicht verfügbar",
                            )
                        } else {
                            self.t(
                            "No eligible FilaMan locations are available",
                            "Keine geeigneten FilaMan-Standorte verfügbar",
                            )
                        }
                    } else {
                        if offline {
                            self.t(
                                "Offline: select or scan a location to sync later",
                                "Offline: Lagerort wählen oder Sticker scannen",
                            )
                        } else {
                            self.t("Choose a location or scan its sticker", "Lagerort wählen oder Sticker scannen")
                        }
                    }
                    .into(),
                );
                state.set_choosing_location(true);
                state.set_status_text(
                    if offline {
                        self.t("Offline mode: choose a storage location", "Offline-Modus: Lagerort auswählen")
                    } else {
                        self.t("New spool: choose a storage location", "Neue Spule: Lagerort auswählen")
                    }
                    .into(),
                );
                self.framework.borrow().undim_display();
            }
            Ok(SpoolRegistration::Pending {
                location_id,
                location_name,
                locations,
            }) => {
                self.offline_pending = true;
                state.set_offline_pending(true);
                self.pending_spool = Some(spool);
                self.armed_for_location = true;
                self.pending_locations = locations;
                self.registered_spool_id = None;
                self.current_location_id = self.pending_locations.iter()
                    .find(|location| location.id == location_id && location.name == location_name)
                    .map(|location| location.id);
                self.update_location_choices();
                if !self.filaman.is_offline() && self.filaman.can_import() {
                    state.set_choosing_location(true);
                    if self.current_location_id.is_some() {
                        self.select_location(location_id as i32);
                    } else {
                        state.set_location_prompt(self.t(
                            "Location changed. Choose a location again.",
                            "Lagerort geändert. Bitte erneut auswählen.",
                        ).into());
                    }
                    return;
                }
                state.set_current_location_label(
                    format!("{}: {}", self.t("Pending synchronization", "Synchronisierung ausstehend"), location_name).into(),
                );
                state.set_has_location_action(self.filaman.can_import());
                self.close_location_selection();
                state.set_status_text(if self.registered_spool_id.is_none() {
                    self.t("Saved offline. If pending, scan again online.", "Offline gespeichert. Falls ausstehend, online neu scannen.")
                } else {
                    self.t("Stored offline; location will be synchronized later", "Offline gespeichert; Standort wird später synchronisiert")
                }.into());
            }
            Err(error) => {
                self.reset_filaman_context();
                state.set_status_text(
                    self.t(
                        "FilaMan lookup failed; spool was not added",
                        "FilaMan-Abfrage fehlgeschlagen; Spule wurde nicht hinzugefügt",
                    )
                    .into(),
                );
                self.log_warn(&format!("FilaMan location selection unavailable: {error}"));
            }
        }
    }

    fn show_registered_spool(
        &mut self,
        spool_id: u64,
        scope: FilaManScope,
        location_id: Option<u64>,
        location_name: Option<String>,
        locations: Vec<FilaManLocation>,
        offline: bool,
    ) {
        let pending_location = self.filaman.pending_spool_location(&scope, spool_id);
        self.offline_pending = pending_location.is_some();
        let (location_id, location_name) = match pending_location {
            Some((id, name)) => (Some(id), Some(name)),
            None => (location_id, location_name),
        };
        self.pending_spool = None;
        self.pending_locations = locations;
        self.registered_spool_id = Some(spool_id);
        if !offline && !self.offline_pending && self.filaman.can_auto_assign() {
            let service = self.filaman.clone();
            let scan_scope = scope.clone();
            let spawner = self.framework.borrow().spawner;
            if spawner.spawn_heap(async move {
                service.auto_assign_scan(&scan_scope, spool_id).await;
            }).is_err() {
                self.log_warn("Could not start FilaMan auto-assignment");
            }
        }
        self.inventory_scope = Some(scope);
        self.armed_for_location = true;
        self.current_location_id = location_id;
        self.update_location_choices();
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_filaman_spool_id(format!("#{spool_id}").into());
        state.set_offline_pending(self.offline_pending);
        state.set_has_location_action(true);
        state.set_can_write_spool(self.filaman.can_write_tags() && !offline && !self.offline_pending);
        let location_label = if self.offline_pending {
            self.t("Pending synchronization", "Synchronisierung ausstehend")
        } else {
            self.t("Location", "Standort")
        };
        state.set_current_location_label(format!("{location_label}: {}",
            location_name.as_deref().unwrap_or(self.t("Not assigned", "Nicht zugewiesen"))).into());
        self.close_location_selection();
        let label = if offline {
            self.t("Offline inventory", "Offline-Inventar")
        } else if self.filaman.integration_mode() == "native" {
            self.t("FilaMan basic", "FilaMan Basis")
        } else {
            "FilaMan"
        };
        state.set_status_text(format!("{label} · {} #{spool_id}", self.t("Spool", "Spule")).into());
    }

    fn open_location_management(&mut self) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        if state.get_filaman_busy() || (self.registered_spool_id.is_none() && self.pending_spool.is_none()) {
            return;
        }
        self.update_location_choices();
        state.set_moving_existing_spool(true);
        state.set_confirming_archive(false);
        state.set_choosing_location(true);
        state.set_location_prompt(
            if self.pending_locations.is_empty() {
                self.t(
                    "No eligible FilaMan locations are available",
                    "Keine geeigneten FilaMan-Standorte verfügbar",
                )
            } else {
                ""
            }
            .into(),
        );
        self.framework.borrow().undim_display();
    }

    fn select_location(&mut self, location_id: i32) {
        self.save_location(location_id, None);
    }

    fn save_location(&mut self, location_id: i32, decision: Option<serde_json::Value>) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        let Some(scope) = self.inventory_scope.clone() else { return };
        if state.get_filaman_busy() || location_id <= 0 || !self.filaman.integration_enabled()
            || self.filaman.scope().as_ref() != Some(&scope) {
            return;
        }
        let Some(location) = self.pending_locations.iter().find(|location| location.id == location_id as u64).cloned() else {
            self.log_warn(&format!("Ignoring unknown FilaMan location selection {location_id}"));
            return;
        };
        if self.current_location_id == Some(location.id) && !(self.offline_pending && self.registered_spool_id.is_none()) {
            self.armed_for_location = false;
            self.close_location_selection();
            state.set_status_text(self.t("Spool is already here", "Spule befindet sich bereits hier").into());
            return;
        }
        state.set_filaman_busy(true);
        state.set_location_prompt(
            if self.language() == Language::German {
                format!("Standort {} wird gespeichert…", location.name)
            } else {
                format!("Saving location {}…", location.name)
            }
            .into(),
        );
        let service = self.filaman.clone();
        let weak = self.self_ref.clone();
        let spawner = self.framework.borrow().spawner;
        let existing = self.registered_spool_id;
        let spool = self.pending_spool.clone().or_else(|| self.active_spool.clone());
        if existing.is_none() && spool.is_none() {
            state.set_filaman_busy(false);
            self.log_warn("Ignoring FilaMan location selection without an active spool");
            return;
        }
        let active_id = self.active_tray_uid.clone();
        let immediate = !self.offline_pending && !self.import_retry && !service.is_offline();
        let spawn_result = spawner.spawn_heap(async move {
            let result = service
                .store_spool_at(
                    spool.as_ref(),
                    existing,
                    &scope,
                    location.id,
                    &location.name,
                    decision,
                )
                .await;
            if let Some(controller) = weak.upgrade() {
                let mut controller = controller.borrow_mut();
                if let Ok(StorageOutcome::Applied { spool_id, created, .. }) = &result {
                    controller.auto_label(&scope, *spool_id, *created, immediate);
                }
                if controller.active_tray_uid == active_id && controller.filaman.scope().as_ref() == Some(&scope) {
                    controller.finish_spool_storage(spool, Some(scope), location, result);
                }
            }
        });
        if spawn_result.is_err() {
            state.set_filaman_busy(false);
            state.set_location_prompt(
                self.t(
                    "Could not start FilaMan location update",
                    "FilaMan-Standortänderung konnte nicht gestartet werden",
                )
                .into(),
            );
            self.log_warn("Could not start FilaMan location task");
        }
    }

    fn finish_spool_storage(&mut self, spool: Option<FilamentSpool>, scope: Option<FilaManScope>, location: FilaManLocation, result: Result<StorageOutcome, String>) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_filaman_busy(false);
        match result {
            Ok(StorageOutcome::Review(preview)) => {
                self.pending_spool = spool;
                self.open_review(location, preview);
            }
            Ok(StorageOutcome::Applied {
                created: _,
                spool_id,
                location_id,
                location_name,
            }) => {
                self.offline_pending = false;
                state.set_offline_pending(false);
                self.pending_spool = None;
                let moved = self.registered_spool_id.is_some();
                self.armed_for_location = false;
                self.registered_spool_id = Some(spool_id);
                state.set_filaman_spool_id(format!("#{spool_id}").into());
                self.inventory_scope = scope;
                state.set_can_write_spool(self.filaman.can_write_tags() && !self.filaman.is_offline());
                self.current_location_id = Some(location_id);
                self.update_location_choices();
                state.set_current_location_label(
                    format!("{}: {}", self.t("Location", "Standort"), location_name).into(),
                );
                state.set_has_location_action(true);
                self.close_location_selection();
                state.set_status_text(
                    match (moved, self.language() == Language::German) {
                        (true, true) => format!("Spule nach {location_name} verschoben"),
                        (true, false) => format!("Spool moved to {location_name}"),
                        (false, true) => format!("Spule #{spool_id} bei {location_name} gespeichert"),
                        (false, false) => format!("Stored spool #{spool_id} at {location_name}"),
                    }
                    .into(),
                );
            }
            Ok(StorageOutcome::Queued {
                location_id,
                location_name,
            }) => {
                self.armed_for_location = false;
                self.offline_pending = true;
                state.set_offline_pending(true);
                self.pending_spool = spool;
                state.set_can_write_spool(false);
                self.current_location_id = Some(location_id);
                self.update_location_choices();
                state.set_current_location_label(
                    format!("{}: {}", self.t("Pending synchronization", "Synchronisierung ausstehend"), location_name).into(),
                );
                state.set_has_location_action(true);
                self.close_location_selection();
                state.set_status_text(if self.registered_spool_id.is_none() {
                    self.t("Saved offline. If pending, scan again online.", "Offline gespeichert. Falls ausstehend, online neu scannen.")
                } else {
                    self.t("Stored offline; location will be synchronized later", "Offline gespeichert; Standort wird später synchronisiert")
                }.into());
            }
            Err(error) => {
                self.import_retry = true;
                self.pending_spool = spool;
                state.set_choosing_location(true);
                state.set_location_prompt(if error == "FilaMan returned HTTP 409" && self.registered_spool_id.is_none() {
                    self.t("Data changed. Select location to review again.", "Daten geändert. Lagerort für erneute Prüfung wählen.")
                } else {
                    self.t("Storage failed. Choose a location to retry or cancel",
                        "Speichern fehlgeschlagen. Standort erneut wählen oder abbrechen")
                }.into());
                state.set_status_text(self.t("FilaMan storage failed", "FilaMan-Speichern fehlgeschlagen").into());
                self.log_warn(&format!("FilaMan storage at {} can be retried: {error}", location.name));
            }
        }
    }

    fn archive_spool(&mut self) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        if state.get_filaman_busy() || !self.filaman.can_archive() {
            return;
        }
        let Some((spool_id, scope)) = self.registered_spool_id.zip(self.inventory_scope.clone()) else {
            self.log_warn("Ignoring archive request without a registered FilaMan spool");
            return;
        };
        if !state.get_confirming_archive() {
            state.set_confirming_archive(true);
            state.set_location_prompt(
                self.t(
                    "Confirm removal from the active FilaMan inventory",
                    "Entfernen aus dem aktiven FilaMan-Bestand bestätigen",
                )
                .into(),
            );
            self.framework.borrow().undim_display();
            return;
        }

        state.set_filaman_busy(true);
        state.set_location_prompt(self.t("Archiving spool in FilaMan…", "Spule wird in FilaMan archiviert…").into());
        let service = self.filaman.clone();
        let weak = self.self_ref.clone();
        let spawner = self.framework.borrow().spawner;
        if spawner
            .spawn_heap(async move {
                let result = service.archive_spool(spool_id, &scope).await;
                if let Some(controller) = weak.upgrade() {
                    let mut controller = controller.borrow_mut();
                    if controller.inventory_scope.as_ref() == Some(&scope) {
                        controller.finish_spool_archive(spool_id, result);
                    }
                }
            })
            .is_err()
        {
            state.set_filaman_busy(false);
            state.set_location_prompt(
                self.t(
                    "Could not start FilaMan archive request",
                    "FilaMan-Archivierung konnte nicht gestartet werden",
                )
                .into(),
            );
            self.log_warn("Could not start FilaMan spool archive task");
        }
    }

    fn show_archived_spool(&mut self, spool_id: u64) {
        self.armed_for_location = false;
        self.pending_locations.clear();
        self.current_location_id = None;
        self.offline_pending = false;
        self.registered_spool_id = Some(spool_id);
        self.close_location_selection();
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_has_location_action(false);
        state.set_can_write_spool(false);
        state.set_offline_pending(false);
        state.set_archived(true);
        state.set_filaman_spool_id(format!("#{spool_id}").into());
        state.set_status_text(if state.get_native_sticker() {
            self.t("Sticker still assigned. See more actions.", "Sticker bleibt zugeordnet. Optionen unter • • •")
        } else {
            self.t("Removed from active inventory", "Aus dem aktiven Bestand entfernt")
        }.into());
    }

    fn finish_spool_archive(&mut self, spool_id: u64, result: Result<ArchiveOutcome, String>) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_filaman_busy(false);
        if self.registered_spool_id != Some(spool_id) {
            self.log_info(&format!("Ignoring stale FilaMan archive result for spool {spool_id}"));
            return;
        }
        match result {
            Ok(outcome) => {
                self.show_archived_spool(outcome.spool_id);
            }
            Err(error) => {
                state.set_moving_existing_spool(true);
                state.set_confirming_archive(true);
                state.set_choosing_location(true);
                state.set_location_prompt(
                    self.t("Archive failed. Retry or go back", "Archivierung fehlgeschlagen. Wiederholen oder zurück")
                        .into(),
                );
                state.set_status_text(self.t("FilaMan archive failed", "FilaMan-Archivierung fehlgeschlagen").into());
                self.log_warn(&format!("FilaMan spool archive can be retried: {error}"));
            }
        }
    }

    fn cancel_import(&mut self) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        if state.get_filaman_busy() {
            return;
        }
        if state.get_confirming_archive() {
            self.open_location_management();
            return;
        }
        if self.offline_pending {
            self.log_info("FilaMan offline location change cancelled by user");
            self.close_location_selection();
            state.set_status_text(
                self.t(
                    "Offline location unchanged; synchronization remains pending",
                    "Offline-Standort unverändert; Synchronisierung bleibt ausstehend",
                )
                .into(),
            );
            return;
        }
        if self.pending_spool.is_some() {
            self.log_info("FilaMan spool import cancelled by user");
            self.reset_filaman_context();
            state.set_status_text(
                self.t(
                    "FilaMan import cancelled; spool was not added",
                    "FilaMan-Import abgebrochen; Spule wurde nicht hinzugefügt",
                )
                .into(),
            );
        } else if self.registered_spool_id.is_some() {
            self.log_info("FilaMan location change cancelled by user");
            self.close_location_selection();
            state.set_status_text(self.t("Location unchanged", "Standort unverändert").into());
        } else {
            self.close_location_selection();
        }
    }

    fn show_spool(&mut self, spool: &FilamentSpool) {
        self.active_tray_uid = spool.external_id.clone();
        self.active_spool = Some(spool.clone());
        let ui = self.ui.unwrap();
        let state = ui.global::<ReaderState>();
        state.set_reading(false);
        state.set_has_spool(true);
        state.set_status_text(self.t("Spool read successfully", "Spule erfolgreich gelesen").into());

        self.render_spool_details(spool);
        state.set_spool_image(Image::default());
        state.set_has_spool_image(false);
        state.set_spool_image_loading(false);

        self.framework.borrow().undim_display();
        self.start_product_image_load(spool);
    }

    fn render_spool_details(&self, spool: &FilamentSpool) {
        let window = self.ui.unwrap();
        spool_view::render(&window.global::<ReaderState>(), spool, self.language() == Language::German);
    }

    fn start_product_image_load(&self, spool: &FilamentSpool) {
        match &spool.product_reference {
            ProductReference::Bambu { color_code, .. } if !color_code.is_empty() => self.start_catalog_image(Some(color_code.clone()), None),
            ProductReference::Bambu { .. } => {
                self.log_info("No Bambu product image mapping for this spool");
            }
            ProductReference::FilaMan { article_number, image_url } => {
                let code = article_number.as_ref().filter(|code| {
                    spool.brand.as_deref().is_some_and(|name| name.eq_ignore_ascii_case("Bambu Lab"))
                        && code.len() == 5 && code.bytes().all(|b| b.is_ascii_digit())
                });
                if image_url.is_some() || code.is_some() {
                    self.start_catalog_image(code.cloned(), image_url.clone());
                }
            }
            ProductReference::OpenPrintTag {
                brand_uuid,
                material_uuid,
                gtin,
                brand_name,
                ndef_uri,
                ..
            } => {
                self.log_info(&format!(
                    "OpenPrintTag catalog lookup: brand {}, brand UUID {}, material UUID {}, GTIN {}, NDEF URI {}",
                    brand_name.as_deref().unwrap_or("unknown"),
                    if brand_uuid.is_some() { "present" } else { "missing" },
                    if material_uuid.is_some() { "present" } else { "missing" },
                    gtin.map(|value| format!("{value}")).as_deref().unwrap_or("missing"),
                    ndef_uri.as_deref().unwrap_or("missing")
                ));
                self.start_openprinttag_catalog_load(spool.clone());
            }
        }
    }

    fn start_catalog_image(&self, product_code: Option<String>, image_url: Option<String>) {
        let active_id = self.active_tray_uid.clone();
        let weak = self.self_ref.clone();
        let ui = self.ui.clone();
        let diagnostics = self.diagnostics.clone();
        let (framework, spawner) = {
            let framework = self.framework.borrow();
            (self.framework.clone(), framework.spawner)
        };
        ui.unwrap().global::<ReaderState>().set_spool_image_loading(true);

        let future = async move {
            let result = image_loader::load_product_image(framework, product_code.as_deref(), image_url.as_deref()).await;
            let Some(controller) = weak.upgrade() else { return };
            let window = ui.unwrap();
            let state = window.global::<ReaderState>();
            if !state.get_has_spool() || controller.borrow().active_tray_uid != active_id {
                return;
            }

            state.set_spool_image_loading(false);
            match result {
                Ok(loaded) => {
                    state.set_spool_image(loaded.image);
                    state.set_has_spool_image(true);
                    let source = match loaded.source {
                        image_loader::ProductImageSource::SdCard => "SD cache",
                        image_loader::ProductImageSource::BambuCdn => "Bambu CDN",
                        image_loader::ProductImageSource::OpenPrintTagCdn => "OpenPrintTag CDN",
                    };
                    let message = format!("Product image loaded from {source}");
                    info!("{}", message);
                    diagnostics.borrow_mut().info(&message);
                }
                Err(detail) => {
                    let message = format!("Product image unavailable: {detail}");
                    warn!("{}", message);
                    diagnostics.borrow_mut().warn(&message);
                }
            }
        };

        if spawner.spawn_heap(future).is_err() {
            self.ui.unwrap().global::<ReaderState>().set_spool_image_loading(false);
            self.log_warn("Could not start product image download task");
        }
    }

    fn start_openprinttag_catalog_load(&self, spool: FilamentSpool) {
        let external_id = spool.external_id.clone();
        let weak = self.self_ref.clone();
        let (framework, spawner) = {
            let framework = self.framework.borrow();
            (self.framework.clone(), framework.spawner)
        };
        self.ui.unwrap().global::<ReaderState>().set_spool_image_loading(true);
        if spawner
            .spawn_heap(async move {
                let result = openprinttag_catalog::load(framework, &spool).await;
                if let Some(controller) = weak.upgrade() {
                    controller.borrow_mut().finish_openprinttag_catalog_load(external_id, spool, result);
                }
            })
            .is_err()
        {
            self.ui.unwrap().global::<ReaderState>().set_spool_image_loading(false);
            self.log_warn("Could not start OpenPrintTag catalog lookup task");
        }
    }

    fn finish_openprinttag_catalog_load(
        &mut self,
        external_id: String,
        mut spool: FilamentSpool,
        result: Result<openprinttag_catalog::CatalogEnrichment, String>,
    ) {
        if self.active_tray_uid != external_id {
            self.log_info(&format!("Ignoring stale OpenPrintTag catalog result for {external_id}"));
            return;
        }
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_spool_image_loading(false);
        match result {
            Ok(enrichment) => {
                self.log_info(&format!(
                    "OpenPrintTag catalog entry loaded from {}: {}",
                    enrichment.source.label(),
                    enrichment.material.log_summary()
                ));
                enrichment.material.apply_to(&mut spool);
                self.render_spool_details(&spool);
                if let Some(loaded) = enrichment.image {
                    let source = match loaded.source {
                        image_loader::ProductImageSource::SdCard => "SD cache",
                        image_loader::ProductImageSource::OpenPrintTagCdn => "OpenPrintTag CDN",
                        image_loader::ProductImageSource::BambuCdn => "Bambu CDN",
                    };
                    state.set_spool_image(loaded.image);
                    state.set_has_spool_image(true);
                    self.log_info(&format!("OpenPrintTag product image loaded from {source}"));
                }
                if let Some(error) = enrichment.image_error {
                    self.log_warn(&format!("OpenPrintTag product image unavailable: {error}"));
                }
            }
            Err(error) => self.log_warn(&format!("OpenPrintTag catalog lookup unavailable; using tag data: {error}")),
        }
        self.start_filaman_preparation(spool);
    }

    fn render_status(&self, text: &str) {
        let ui = self.ui.unwrap();
        let state = ui.global::<ReaderState>();
        state.set_reading(false);
        state.set_has_spool(false);
        state.set_status_text(text.into());
    }

    fn show_status(&self, text: &str) {
        self.render_status(text);
        self.framework.borrow().undim_display();
    }

    fn log_spool_dump(&self, spool: &BambuSpool, blocks: &HashMap<i32, alloc::vec::Vec<u8>>) {
        self.log_info("RFID decoded data:");
        self.log_info(&format!("  Tag UID: {}", spool.tag_uid));
        self.log_info(&format!("  Tray UID: {}", spool.tray_uid));
        self.log_info(&format!("  Material ID: {}", spool.material_id));
        self.log_info(&format!("  Variant ID: {}", spool.variant_id));
        self.log_info(&format!(
            "  Filament: {} / {} / mapped as {}",
            spool.filament_type, spool.detailed_filament_type, spool.official_material_name
        ));
        self.log_info(&format!(
            "  Color: {} / #{} / Bambu code {}",
            spool.color_name, spool.color_hex, spool.bambu_color_code
        ));
        self.log_info(&format!(
            "  Physical: {} g / diameter {:?} mm / length {:?} m",
            spool.weight_g, spool.diameter_mm, spool.filament_length_m
        ));
        self.log_info(&format!(
            "  Temperatures: nozzle {}-{} C / bed {} C / drying {} C for {} h",
            spool.nozzle_temperature_min_c, spool.nozzle_temperature_max_c, spool.bed_temperature_c, spool.drying_temperature_c, spool.drying_time_h
        ));
        self.log_info(&format!("  Production date: {}", spool.production_date));

        let mut block_numbers: alloc::vec::Vec<i32> = blocks.keys().copied().collect();
        block_numbers.sort_unstable();
        self.log_info(&format!("RFID raw block dump ({} blocks):", block_numbers.len()));
        for block_number in block_numbers {
            if let Some(bytes) = blocks.get(&block_number) {
                self.log_info(&format!("  Block {block_number:02}: {}", hex::encode_upper(bytes)));
            }
        }
    }

    fn log_openprinttag_dump(&self, spool: &FilamentSpool, tag: &formats::openprinttag::OpenPrintTag) {
        self.log_info("OpenPrintTag decoded data:");
        self.log_info(&format!("  Tag UID: {}", spool.tag_uid));
        self.log_info(&format!("  Instance ID: {}", spool.external_id));
        self.log_info(&format!("  NDEF URI: {}", tag.ndef_uri.as_deref().unwrap_or("not provided")));
        self.log_info(&format!("  Brand: {}", spool.brand.as_deref().unwrap_or("not provided")));
        self.log_info(&format!("  Material: {} / {}", spool.material_name, spool.material_type));
        self.log_info(&format!("  Colors: {}", spool.colors.len()));
        self.log_info(&format!(
            "  Weight: nominal {:?} g / remaining {:?} g / empty container {:?} g",
            spool.nominal_weight_g, spool.remaining_weight_g, spool.empty_container_weight_g
        ));
        self.log_info(&format!("  Diameter: {:?} mm / length: {:?} m", spool.diameter_mm, spool.length_m));
        self.log_info(&format!(
            "  Material UUID present: {} / Brand UUID present: {} / GTIN: {:?}",
            tag.material_uuid.is_some(),
            tag.brand_uuid.is_some(),
            tag.gtin
        ));
    }
}

impl RfidReaderObserver for ReaderController {
    fn needs_sticker_window(&self) -> bool {
        self.nfc_session.is_some()
    }

    fn on_reader_available(&mut self, reader: Option<ReaderKind>) {
        let ui = self.ui.unwrap();
        let state = ui.global::<ReaderState>();
        state.set_reader_available(reader.is_some());
        if let Some(reader) = reader {
            self.log_info(&format!("{} reader initialized and ready for FilaMan NFC stickers", reader.name()));
            state.set_status_text(
                self.t("Hold a filament spool near the reader", "Halte eine Filamentspule an den Leser")
                    .into(),
            );
        } else {
            self.log_error("RFID reader initialization failed");
            self.show_status(self.t("RFID reader unavailable", "RFID-Leser nicht verfügbar"));
        }
    }

    fn on_reader_event(&mut self, event: &ReaderEvent) {
        if self.handle_nfc_event(event) {
            return;
        }
        match event {
            ReaderEvent::Reading { tag, format } => {
                self.armed_for_location = false;
                let protocol = match tag.protocol {
                    TagProtocol::Iso14443A { atqa, sak } => {
                        format!("ISO-A, ATQA {:02X}{:02X}, SAK {:02X}", atqa[0], atqa[1], sak)
                    }
                    TagProtocol::Iso15693 { block_size, block_count } => {
                        format!("NFC-V, {block_count} blocks x {block_size} bytes")
                    }
                };
                let format_name = match format {
                    TagFormat::BambuLab => "Bambu",
                    TagFormat::OpenPrintTag => "OpenPrintTag",
                };
                self.log_info(&format!(
                    "Tag detected: UID {}, {protocol}; reading {format_name} payload",
                    hex::encode_upper(&tag.uid)
                ));
                let ui = self.ui.unwrap();
                let state = ui.global::<ReaderState>();
                state.set_reading(true);
                state.set_status_text(
                    match format {
                        TagFormat::BambuLab => self.t("Reading Bambu RFID tag…", "Bambu-RFID-Tag wird gelesen…"),
                        TagFormat::OpenPrintTag => self.t("Reading OpenPrintTag…", "OpenPrintTag wird gelesen…"),
                    }
                    .into(),
                );
                self.framework.borrow().undim_display();
            }
            ReaderEvent::Retrying {
                tag_uid,
                next_attempt,
                detail,
            } => {
                self.log_warn(&format!(
                    "Tag {}: {}; waiting for reader reacquisition, next attempt {}",
                    hex::encode_upper(tag_uid),
                    detail,
                    next_attempt
                ));
                let ui = self.ui.unwrap();
                let state = ui.global::<ReaderState>();
                state.set_reading(true);
                state.set_status_text(self.t("Read unstable; retrying…", "Lesen instabil; neuer Versuch…").into());
            }
            ReaderEvent::TagRead { tag, payload } => match payload {
                TagPayload::BambuClassic { blocks } => {
                    let spool = BambuSpool::from_tag(&tag.uid, blocks, &self.catalog.borrow(), self.language());
                    self.log_info(&format!(
                        "Spool read: {} / {} / #{} (material {}, variant {})",
                        spool.official_material_name, spool.color_name, spool.color_hex, spool.material_id, spool.variant_id
                    ));
                    self.log_spool_dump(&spool, blocks);
                    let display_spool = FilamentSpool::from_bambu(&spool);
                    self.show_spool(&display_spool);
                    self.start_filaman_preparation(display_spool);
                }
                TagPayload::OpenPrintTag { memory } => match formats::openprinttag::decode_tag_memory(memory) {
                    Ok(open_tag) => {
                        let spool = FilamentSpool::from_openprinttag(&tag.uid, &open_tag);
                        self.log_info(&format!(
                            "OpenPrintTag spool read: {} / {} / {} bytes",
                            spool.display_name(),
                            spool.material_type,
                            memory.len()
                        ));
                        self.log_openprinttag_dump(&spool, &open_tag);
                        self.reset_filaman_context();
                        self.show_spool(&spool);
                    }
                    Err(error) => {
                        self.log_warn(&format!(
                            "NFC-V tag {} is not a supported OpenPrintTag: {error:?}",
                            hex::encode_upper(&tag.uid)
                        ));
                        self.show_status(self.t(
                            "NFC-V tag does not contain valid OpenPrintTag data",
                            "NFC-V-Tag enthält keine gültigen OpenPrintTag-Daten",
                        ));
                    }
                },
            },
            ReaderEvent::UnsupportedTag { tag, detail } => {
                self.armed_for_location = false;
                self.log_warn(&format!("Unsupported tag: UID {}; {detail}", hex::encode_upper(&tag.uid)));
                self.show_status(self.t(
                    "Tag is not a supported filament spool",
                    "Tag gehört nicht zu einer unterstützten Filamentspule",
                ));
            }
            ReaderEvent::ReadFailed { tag_uid, detail } => {
                self.armed_for_location = false;
                let uid = tag_uid.as_ref().map(hex::encode_upper).unwrap_or_else(|| "unknown".into());
                self.log_error(&format!("Tag {uid}: {detail}"));
                self.show_status(self.t(
                    "Could not read tag. Reposition the spool and try again",
                    "Tag konnte nicht gelesen werden. Spule neu positionieren und erneut versuchen",
                ));
            }
            ReaderEvent::TagRemoved => self.log_info("Tag removed from reader field"),
            ReaderEvent::Type2TagRead { .. } | ReaderEvent::Type2WriteComplete { .. } => {}
        }
    }
}

impl FrameworkObserver for ReaderController {
    fn on_webapp_url_update(&self, ip_url: &str, name_url: Option<&str>, ssid: &str) {
        let ui = self.ui.unwrap();
        let state = ui.global::<ReaderState>();
        state.set_wifi_url(name_url.unwrap_or(ip_url).into());
        state.set_wifi_ssid(ssid.into());
    }

    fn on_initialization_completed(&self, _status: bool) {}
    fn on_ota_version_available(&mut self, version: &str, newer: bool) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_update_checking(false);
        state.set_update_available(newer);
        state.set_update_error(false);
        state.set_update_confirming(false);
        state.set_update_progress(-1);
        state.set_update_countdown(0);
        state.set_available_version(version.into());
        if newer {
            self.log_info(&format!("Firmware update available: {version}"));
        } else {
            self.log_info(&format!("Firmware is up to date: {version}"));
        }
    }

    fn on_ota_start(&mut self) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_update_checking(false);
        state.set_update_error(false);
        state.set_update_installing(true);
        state.set_update_confirming(false);
        state.set_update_page_visible(true);
        state.set_update_progress(-1);
        state.set_update_countdown(0);
        self.log_info("Firmware update started");
    }

    fn on_ota_status(&mut self, text: &str) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        if let Some(progress) = ota_progress::percent(text) {
            state.set_update_progress(progress);
        }
        self.log_info(&format!("Firmware update: {}", text.replace('\n', " ")));
    }

    fn on_ota_failed(&mut self, text: &str) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        let was_installing = state.get_update_installing();
        state.set_update_checking(false);
        state.set_update_error(true);
        state.set_update_installing(false);
        state.set_update_available(false);
        state.set_available_version("".into());
        state.set_update_progress(-1);
        state.set_update_countdown(0);
        state.set_update_confirming(false);
        let display_error = if was_installing {
            self.t("Installation failed. Check for updates again.", "Installation fehlgeschlagen. Bitte erneut prüfen.")
        } else {
            text
        };
        state.set_update_error_text(display_error.into());
        self.log_error(&format!("Firmware update failed: {}", text.replace('\n', " ")));
        // UpdateView owns the error. A late check must not replace the scan underneath.
    }

    fn on_ota_completed(&mut self, text: &str) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_update_checking(false);
        state.set_update_error(false);
        state.set_update_installing(true);
        state.set_update_progress(100);
        state.set_update_countdown(ota_progress::restart_seconds(text).unwrap_or_default());
        self.log_info(&format!("Firmware update completed: {}", text.replace('\n', " ")));
        self.render_status(self.t("Firmware updated. Restarting…", "Firmware aktualisiert. Neustart…"));
    }

    fn on_web_config_started(&self, key: &str, _mode: WebConfigMode) {
        let ui = self.ui.unwrap();
        let state = ui.global::<ReaderState>();
        state.set_wifi_setup_active(true);
        state.set_wifi_key(key.into());
    }

    fn on_web_config_stopped(&self) {
        let ui = self.ui.unwrap();
        ui.global::<ReaderState>().set_wifi_setup_active(false);
    }

    fn on_wifi_sta_connected(&self) {}
    fn on_wifi_sta_disconnected(&self) {}
}
