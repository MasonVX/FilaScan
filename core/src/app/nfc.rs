use formats::filaman::{ReadResult, decode_user_memory};
use shared::type2::{PreviewError, SpoolWritePreview, preview_spool_write};

use crate::filaman::TagBindingOutcome;

use super::*;

pub(super) struct WriteSession {
    scope: FilaManScope,
    spool_id: Option<u64>,
    location_id: Option<u64>,
    creation: Option<Creation>,
    created_for: Option<[u8; 7]>,
    clear_uid: Option<[u8; 7]>,
    web: Option<(embassy_time::Instant, String)>,
    candidate: Option<Sticker>,
    writing_uid: Option<[u8; 7]>,
    retry: Option<([u8; 7], Vec<u8>)>,
}

#[derive(Clone)]
struct Creation {
    filament_id: u64,
    location_id: u64,
    weight: i32,
    request_id: String,
    uid: Option<[u8; 7]>,
}

pub(super) fn request_uuid() -> String {
    let rng = esp_hal::rng::Rng::new();
    let [a, b, c, d] = core::array::from_fn(|_| rng.random());
    format!("{a:08x}-{:04x}-4{:03x}-{:04x}-{:04x}{d:08x}",
        b >> 16, b & 0xfff, (c >> 16 & 0x3fff) | 0x8000, c & 0xffff)
}

#[derive(Clone)]
struct Sticker {
    uid: [u8; 7],
    original: Vec<u8>,
    replacement: Vec<u8>,
    already_written: bool,
    recovery_blank: Option<Vec<u8>>,
}

pub(super) fn connect_ui(controller: &Rc<RefCell<ReaderController>>, window: &AppWindow) {
    let state = window.global::<ReaderState>();
    let weak = Rc::downgrade(controller);
    state.on_clear_sticker(move || {
        if let Some(controller) = weak.upgrade() {
            controller.borrow_mut().begin_clear_sticker();
        }
    });
    let weak = Rc::downgrade(controller);
    state.on_begin_tag_write(move || {
        if let Some(controller) = weak.upgrade() {
            let mut controller = controller.borrow_mut();
            if let Some((id, scope)) = controller.registered_spool_id.zip(controller.inventory_scope.clone()) {
                let name = controller.ui.unwrap().global::<ReaderState>().get_material_name();
                controller.begin_tag_write(id, scope, name);
            }
        }
    });
    let weak = Rc::downgrade(controller);
    state.on_confirm_tag_write(move |clear| {
        if let Some(controller) = weak.upgrade() {
            let mut controller = controller.borrow_mut();
            if controller.nfc_session.as_ref().is_some_and(|s| s.clear_uid.is_some() == clear) {
                controller.confirm_tag_write();
            }
        }
    });
    let weak = Rc::downgrade(controller);
    state.on_cancel_tag_write(move || {
        if let Some(controller) = weak.upgrade() {
            let mut controller = controller.borrow_mut();
            let window = controller.ui.unwrap();
            let state = window.global::<ReaderState>();
            if !state.get_tag_busy() {
                controller.close_review();
                controller.end_web_write(None, "Cancelled on Spool Scanner");
                controller.nfc_session = None;
                state.set_tag_kind_picker(false);
                state.set_writing_location(false);
                state.set_clearing_sticker(false);
                state.set_release_retry(false);
                state.set_tag_dialog(false);
                state.set_spool_picker(false);
                controller.spool_choice_scope = None;
                controller.clear_wizard();
                if let Some((scope, id, uid)) = controller.completed_creation.take() {
                    if controller.filaman.scope().as_ref() == Some(&scope) {
                        controller.open_native_spool(uid, id);
                    }
                }
            }
        }
    });
    let weak = Rc::downgrade(controller);
    state.on_choose_location_tag(move || {
        if let Some(controller) = weak.upgrade() {
            controller.borrow_mut().load_spool_choices(1);
        }
    });
    let weak = Rc::downgrade(controller);
    state.on_choose_tag_spool(move || {
        if let Some(controller) = weak.upgrade() {
            let mut controller = controller.borrow_mut();
            let window = controller.ui.unwrap();
            let reader_state = window.global::<ReaderState>();
            if !reader_state.get_tag_busy() {
                reader_state.set_writing_location(false);
                reader_state.set_tag_dialog(false);
                controller.close_review();
                controller.end_web_write(None, "Cancelled on Spool Scanner");
                controller.nfc_session = None;
                controller.completed_creation = None;
                controller.clear_wizard();
                controller.load_spool_choices(1);
            }
        }
    });
    let weak = Rc::downgrade(controller);
    state.on_spool_choice_step(move |direction| {
        if let Some(controller) = weak.upgrade() {
            let mut controller = controller.borrow_mut();
            let page = if direction < 0 { controller.spool_choice_page.saturating_sub(1).max(1) }
                else { controller.spool_choice_page.saturating_add(1) };
            controller.load_spool_choices(page);
        }
    });
    let weak = Rc::downgrade(controller);
    state.on_tag_spool_selected(move |id, name| {
        if let Some(controller) = weak.upgrade() {
            let mut controller = controller.borrow_mut();
            if let Some(scope) = controller.spool_choice_scope.clone().filter(|_| id > 0) {
                if controller.ui.unwrap().global::<ReaderState>().get_writing_location() {
                    let label = controller.t("Location", "Lagerort");
                    controller.open_write_dialog(None, scope, format!("{label} · {name}"));
                    if let Some(session) = controller.nfc_session.as_mut() {
                        session.location_id = Some(id as u64);
                        if let Some((uid, memory)) = controller.present_sticker.clone() {
                            controller.preview_sticker(uid, &memory, memory.len(), true);
                        }
                    }
                } else {
                    controller.begin_tag_write(id as u64, scope, name);
                }
            }
        }
    });
}

impl ReaderController {
    fn load_spool_choices(&mut self, page: u16) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        if state.get_tag_busy() || state.get_tag_dialog() || state.get_filaman_busy() {
            return;
        }
        let Some(scope) = self.filaman.scope().filter(|_| self.filaman.can_write_tags() && !self.filaman.is_offline()) else {
            self.show_status(self.t("Connect to FilaMan to select a spool", "Zum Auswählen mit FilaMan verbinden"));
            return;
        };
        self.spool_choice_scope = None;
        state.set_spool_picker(true);
        state.set_tag_busy(true);
        let locations = state.get_writing_location();
        state.set_tag_prompt(if locations {
            self.t("Loading locations…", "Lagerorte werden geladen…")
        } else { self.t("Loading spools…", "Spulen werden geladen…") }.into());
        state.set_spool_choices(ModelRc::new(VecModel::from(Vec::<SpoolChoice>::new())));
        state.set_spool_choice_previous(false);
        state.set_spool_choice_next(false);
        let service = self.filaman.clone();
        let weak = self.self_ref.clone();
        let spawner = self.framework.borrow().spawner;
        if spawner.spawn_heap(async move {
            let result = if locations {
                service.list_location_choices(&scope).await
            } else {
                service.list_spool_choices(&scope, page).await
            };
            if let Some(controller) = weak.upgrade() {
                let mut controller = controller.borrow_mut();
                let window = controller.ui.unwrap();
                let state = window.global::<ReaderState>();
                state.set_tag_busy(false);
                if !state.get_spool_picker() {
                    return;
                }
                match result {
                    Ok(choices) if controller.filaman.scope().as_ref() == Some(&scope) => {
                        controller.spool_choice_page = page;
                        controller.spool_choice_scope = Some(scope);
                        let items: Vec<SpoolChoice> = choices.spools.into_iter().filter_map(|(id, name)| {
                            let label = match name {
                                Some(name) => format!("#{id} · {name}"),
                                None => format!("{} #{id}", controller.t("Spool", "Spule")),
                            };
                            Some(SpoolChoice { id: i32::try_from(id).ok()?, name: label.into() })
                        }).collect();
                        state.set_tag_prompt(if locations && items.is_empty() {
                            controller.t("No unassigned locations", "Keine freien Lagerorte")
                        } else if locations {
                            controller.t("Select a location without a sticker", "Lagerort ohne Sticker auswählen")
                        } else if items.is_empty() {
                            controller.t("No active spools on this page", "Keine aktiven Spulen auf dieser Seite")
                        } else {
                            controller.t("Choose an existing FilaMan spool", "Vorhandene FilaMan-Spule auswählen")
                        }.into());
                        state.set_spool_choices(ModelRc::new(VecModel::from(items)));
                        state.set_spool_choice_previous(page > 1);
                        state.set_spool_choice_next(choices.has_next);
                    }
                    Err(error) => {
                        controller.log_warn(&format!("FilaMan spool selection failed: {error}"));
                        state.set_tag_prompt(controller.t("Could not load selection", "Auswahl konnte nicht geladen werden").into());
                    }
                    Ok(_) => state.set_spool_picker(false),
                }
            }
        }).is_err() {
            state.set_tag_busy(false);
            state.set_tag_prompt(self.t("Could not start the FilaMan request", "FilaMan-Abfrage konnte nicht gestartet werden").into());
        }
    }

    fn end_web_write(&mut self, uid: Option<[u8; 7]>, error: &str) {
        if let Some(session) = self.nfc_session.as_mut() {
            if let (Some((_, stamp)), Some(id)) = (session.web.take(), session.spool_id) {
                self.filaman.finish_web_write(session.scope.clone(), id, stamp, uid, error);
            }
        }
    }

    pub(super) fn poll_web_write(&mut self) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        if !state.get_tag_busy() && self.nfc_session.as_ref().is_some_and(|s| {
            s.web.as_ref().is_some_and(|(start, _)| start.elapsed().as_secs() >= 60 || self.filaman.scope().as_ref() != Some(&s.scope))
        }) {
            self.show_tag_error(self.t("Web request expired", "Webauftrag abgelaufen"));
        }
        let Some(request) = self.filaman.take_web_request() else { return };
        let (scope, id) = (request.scope, request.id);
        if self.review.is_none() && !state.get_tag_kind_picker() && state.get_wizard_step() == 0 && state.get_can_choose_tag_spool() && !state.get_tag_dialog() && !state.get_spool_picker()
            && !state.get_status_visible() && !state.get_printer_page() && !state.get_choosing_location() && !state.get_filaman_busy()
            && !state.get_update_page_visible() && !state.get_update_installing() && !state.get_reading()
            && !state.get_tag_busy() && self.nfc_session.is_none()
        {
            self.begin_tag_write(id, scope.clone(), request.name.into());
            if let Some(session) = self.nfc_session.as_mut() {
                session.web = Some((embassy_time::Instant::now(), request.issued_at));
                if !state.get_tag_can_confirm() {
                    state.set_tag_prompt(self.t("Web request · Place sticker", "Webauftrag · Sticker auflegen").into());
                }
                return;
            }
        }
        self.filaman.finish_web_write(scope, id, request.issued_at, None, "Spool Scanner busy or unavailable");
    }

    fn begin_clear_sticker(&mut self) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        if !state.get_can_clear_sticker() || self.nfc_session.is_some() { return; }
        let Some(uid) = self.displayed_sticker_uid else { return };
        let Some(scope) = self.inventory_scope.clone() else { return };
        let location = !state.get_sticker_location().is_empty();
        let target = if location {
            format!("{} · {}", self.t("Location", "Lagerort"), state.get_sticker_location())
        } else {
            let Some(id) = self.registered_spool_id else { return };
            format!("{} #{id} · {}", self.t("Spool", "Spule"), state.get_material_name())
        };
        self.open_write_dialog(None, scope, target);
        let Some(session) = self.nfc_session.as_mut() else { return };
        session.clear_uid = Some(uid);
        if location { session.location_id = self.current_location_id; } else { session.spool_id = self.registered_spool_id; }
        state.set_clearing_sticker(true);
        if let Some((present, memory)) = self.present_sticker.clone() {
            self.preview_sticker(present, &memory, memory.len(), true);
        } else {
            state.set_tag_prompt(self.t("Place the same sticker back on the reader.", "Bitte denselben Sticker wieder auflegen.").into());
        }
    }

    fn begin_tag_write(&mut self, spool_id: u64, scope: FilaManScope, name: SharedString) {
        let target = if name.is_empty() {
            format!("FilaMan #{spool_id}")
        } else if name.starts_with('#') {
            format!("FilaMan {name}")
        } else {
            format!("FilaMan #{spool_id} · {name}")
        };
        self.open_write_dialog(Some(spool_id), scope, target);
    }

    fn open_write_dialog(&mut self, spool_id: Option<u64>, scope: FilaManScope, target: String) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        if state.get_filaman_busy() || state.get_tag_busy() || self.filaman.is_offline()
            || !self.filaman.can_write_tags() || self.filaman.scope().as_ref() != Some(&scope)
        {
            return;
        }
        self.close_location_selection();
        self.armed_for_location = false;
        self.nfc_session = Some(WriteSession { scope, spool_id, location_id: None, creation: None, created_for: None, clear_uid: None, web: None, candidate: None, writing_uid: None, retry: None });
        state.set_spool_picker(false);
        state.set_tag_assigned(false);
        state.set_tag_dialog(true);
        state.set_tag_target(target.into());
        state.set_tag_can_confirm(false);
        state.set_tag_prompt(self.t("Place an NTAG213, 215 or 216 sticker on the reader", "NTAG213-, 215- oder 216-Sticker auflegen").into());
        if spool_id.is_some() {
            if let Some((uid, memory)) = self.present_sticker.clone() {
                self.preview_sticker(uid, &memory, memory.len(), true);
            }
        }
        self.framework.borrow().undim_display();
    }

    fn clear_wizard(&mut self) {
        self.wizard = None;
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_wizard_step(0);
        state.set_wizard_notice("".into());
        state.set_wizard_choices(ModelRc::default());
        state.set_wizard_image(Image::default());
        state.set_creating_spool(false);
        state.set_creation_submitted(false);
    }

    pub(super) fn back_from_creation(&mut self) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        if !state.get_creating_spool() || state.get_tag_busy() || state.get_creation_submitted() {
            return;
        }
        self.nfc_session = None;
        state.set_tag_dialog(false);
        state.set_creating_spool(false);
        state.set_tag_can_confirm(false);
        self.wizard_back_from_tag();
    }

    pub(super) fn begin_creation(&mut self, filament_id: u64, location_id: u64, weight: i32, scope: FilaManScope) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        if !state.get_can_create_spool() || self.nfc_session.is_some() || !self.filaman.can_create_spool() {
            return;
        }
        let target = format!("{} · {} {} · {}", self.t("New spool", "Neue Spule"),
            state.get_wizard_manufacturer(), state.get_wizard_material(), state.get_wizard_filament());
        self.open_write_dialog(None, scope, target);
        let Some(session) = self.nfc_session.as_mut() else { return };
        session.creation = Some(Creation {
            filament_id, location_id, weight, request_id: request_uuid(), uid: None,
        });
        state.set_wizard_step(0);
        state.set_creating_spool(true);
        state.set_creation_submitted(false);
        state.set_tag_prompt(self.t(
            "Place a blank NFC sticker on the reader.\nOnce you confirm, FilaMan creates the spool and the scanner writes its ID to the sticker.",
            "Leeren NFC-Sticker auf den Leser legen.\nNach Bestätigung legt FilaMan die Spule an. Der Scanner schreibt die ID auf den Sticker."
        ).into());
        if let Some((uid, memory)) = self.present_sticker.clone() {
            self.preview_sticker(uid, &memory, memory.len(), true);
        }
    }

    pub(super) fn handle_nfc_event(&mut self, event: &ReaderEvent) -> bool {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        match event {
            ReaderEvent::Type2TagRead { tag, user_memory, capacity, writable, write_blocked, .. } => {
                if let Some(reason) = write_blocked {
                    self.log_warn(reason);
                }
                self.present_sticker = <[u8; 7]>::try_from(tag.uid.as_slice()).ok()
                    .filter(|_| *writable && user_memory.len() == (*capacity).min(shared::type2::STICKER_WINDOW)
                        && (shared::type2::write_eligible(user_memory) || shared::type2::reusable_spool(user_memory).is_some()
                        || shared::type2::clearable_location(user_memory).is_some()))
                    .map(|uid| (uid, user_memory.clone()));
            }
            _ => self.present_sticker = None,
        }
        if self.review.is_some() || state.get_tag_kind_picker() || state.get_release_retry() {
            return true;
        }
        if state.get_wizard_step() > 0 {
            if matches!(state.get_wizard_step(), 5 | 6) {
                if let ReaderEvent::Type2TagRead { tag, user_memory, .. } = event {
                    if let (Ok(uid), ReadResult::Found(record)) = (<[u8; 7]>::try_from(tag.uid.as_slice()), decode_user_memory(user_memory)) {
                        if record.spool_id.is_none() && record.sm_id.is_none() {
                            if let Some(id) = record.location_id.as_deref().and_then(positive_id) {
                                self.wizard_location_tag(id, uid);
                            }
                        }
                    }
                }
            }
            return true;
        }
        match event {
            ReaderEvent::Type2TagRead { tag, user_memory, capacity, writable, .. } => {
                let Ok(uid) = <[u8; 7]>::try_from(tag.uid.as_slice()) else { return true };
                if user_memory.len() < (*capacity).min(shared::type2::STICKER_WINDOW) && shared::type2::has_spool_preview(user_memory) {
                    self.log_info(&format!("NTAG spool identified: {}/{capacity} bytes read (display only)", user_memory.len()));
                    // A dialog may have opened during a quick scan. Wait for the write window.
                    if state.get_tag_dialog() { return true; }
                } else {
                    self.log_info(&format!("NFC Type 2 sticker read: {}/{capacity} bytes, writable={writable}", user_memory.len()));
                }
                if state.get_tag_dialog() {
                    self.preview_sticker(uid, user_memory, (*capacity).min(shared::type2::STICKER_WINDOW), *writable);
                } else if !state.get_spool_picker() {
                    self.open_type2_tag(uid, decode_user_memory(user_memory));
                }
                true
            }
            ReaderEvent::Type2WriteComplete { uid, result } => {
                self.finish_tag_write(uid, result);
                true
            }
            ReaderEvent::Retrying { tag_uid, next_attempt, detail } if tag_uid.len() == 7 => {
                self.log_warn(&format!("NTAG {}: {detail}. Retrying scan #{next_attempt}", hex::encode_upper(tag_uid)));
                true
            }
            ReaderEvent::TagRemoved | ReaderEvent::Reading { .. } | ReaderEvent::UnsupportedTag { .. }
            | ReaderEvent::ReadFailed { .. } if self.nfc_session.is_some() => {
                if let ReaderEvent::ReadFailed { detail, .. } = event { self.log_warn(detail); }
                if let Some(session) = self.nfc_session.as_mut().filter(|session| session.writing_uid.is_none()) {
                    session.candidate = None;
                    state.set_tag_can_confirm(false);
                    if !state.get_tag_busy() {
                        state.set_tag_prompt(if session.clear_uid.is_some() {
                            self.t("Place the same sticker back on the reader.", "Bitte denselben Sticker wieder auflegen.")
                        } else {
                            self.t("Place the sticker on the reader", "Sticker auflegen")
                        }.into());
                    }
                }
                true
            }
            _ if state.get_tag_dialog() || state.get_spool_picker() => true,
            _ => false,
        }
    }

    fn preview_sticker(&mut self, uid: [u8; 7], memory: &[u8], capacity: usize, writable: bool) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        let Some(session) = self.nfc_session.as_mut().filter(|session| session.writing_uid.is_none()) else { return };
        session.candidate = None;
        state.set_tag_can_confirm(false);
        if state.get_tag_busy() {
            return;
        }
        let expected = session.created_for.or_else(|| session.creation.as_ref().and_then(|c| c.uid));
        if expected.is_some_and(|expected| expected != uid) {
            state.set_tag_prompt(self.t("Present the same sticker again.", "Denselben Sticker erneut auflegen.").into());
            return;
        }
        if let Some(expected_uid) = session.clear_uid {
            if uid != expected_uid {
                state.set_tag_prompt(self.t("Wrong sticker. Place the original sticker back on the reader.",
                    "Anderer Sticker. Bitte den ursprünglichen Sticker wieder auflegen.").into());
                return;
            }
            let location = session.location_id;
            let original = session.retry.as_ref().map_or(memory, |(_, bytes)| bytes.as_slice());
            let preview = match (location, session.spool_id) {
                _ if !writable || memory.len() != capacity => None,
                (Some(id), None) if self.filaman.can_clear_location() => shared::type2::clear_location_preview(original, memory, id),
                (None, Some(id)) if self.filaman.can_clear_sticker() => shared::type2::clear_preview(original, memory, id),
                _ => None,
            };
            let Some(preview) = preview else {
                state.set_tag_prompt(self.t("Cannot clear this sticker. Check the sticker and connection.",
                    "Leeren nicht möglich. Sticker und Verbindung prüfen.").into());
                return;
            };
            session.candidate = Some(Sticker { uid, original: memory.to_vec(), replacement: preview.replacement,
                already_written: preview.already_written, recovery_blank: preview.recovery_blank });
            state.set_tag_prompt(if location.is_some() {
                self.t("Clear the sticker and remove its assignment? The location and its spools will be kept.",
                    "Sticker leeren und Zuordnung lösen? Lagerort und Spulen bleiben erhalten.")
            } else { self.t(
                "Erase the sticker and remove its assignment in FilaMan? The spool and its history will be kept.",
                "Sticker leeren und Zuordnung in FilaMan lösen? Die Spule und ihre Historie bleiben erhalten."
            ) }.into());
            state.set_tag_can_confirm(true);
            self.framework.borrow().undim_display();
            return;
        }
        if shared::type2::reusable_spool(memory).is_some_and(|id| Some(id) != session.spool_id) {
            state.set_tag_prompt(self.t("Sticker already assigned. Clear it from its spool menu first.",
                "Sticker bereits belegt. Zuerst im Menü der bisherigen Spule leeren.").into());
            return;
        }
        if session.creation.is_some() && (!writable || memory.len() != capacity || !shared::type2::write_eligible(memory)) {
            state.set_tag_prompt(self.t("Use a blank, writable NTAG sticker", "Leeren, beschreibbaren NTAG-Sticker verwenden").into());
            return;
        }
        let retry = session.retry.as_ref().filter(|(previous_uid, _)| *previous_uid == uid)
            .map(|(_, blank)| blank.as_slice());
        // Before allocation, check capacity for the longest possible ID. Writing requires a real ID.
        let preview_id = session.spool_id.unwrap_or(u64::MAX);
        let preview = if let Some(id) = session.location_id {
            shared::type2::preview_location_write(memory, capacity, writable, id, retry)
        } else {
            preview_spool_write(memory, capacity, writable, preview_id, retry)
        };
        let SpoolWritePreview { replacement, already_written, recovery_blank } =
            match preview {
                Ok(preview) => preview,
                Err(error) => {
                    let message = match error {
                        PreviewError::DoesNotFit => self.t("The record does not fit on this sticker", "Der Datensatz passt nicht auf diesen Sticker"),
                        PreviewError::Ineligible => self.t("Use a blank, writable NTAG sticker", "Leeren, beschreibbaren NTAG-Sticker verwenden"),
                    };
                    state.set_tag_prompt(message.into());
                    return;
                }
            };
        let recovering = recovery_blank.is_some();
        session.candidate = Some(Sticker { uid, original: memory.to_vec(), replacement, already_written, recovery_blank });
        if state.get_creating_spool() {
            state.set_tag_prompt(self.t("Blank sticker detected. Leave it on the reader until writing is complete.",
                "Leerer Sticker erkannt. Bitte bis zum Abschluss auf dem Leser lassen.").into());
            state.set_tag_can_confirm(true);
            self.framework.borrow().undim_display();
            return;
        }
        let action = if already_written {
            self.t("Confirm assignment", "Zuordnung bestätigen")
        } else if recovering {
            self.t("Confirm resuming the write", "Fortsetzen des Schreibens bestätigen")
        } else {
            self.t("Confirm writing", "Schreiben bestätigen")
        };
        state.set_tag_prompt(format!("{action} · {}", hex::encode_upper(uid)).into());
        state.set_tag_can_confirm(true);
        self.framework.borrow().undim_display();
    }

    fn create_for_sticker(&mut self, sticker: Sticker) {
        let Some(session) = self.nfc_session.as_mut() else { return };
        let Some(creation) = session.creation.as_mut() else { return };
        let immediate = creation.uid.is_none() && !self.filaman.is_offline();
        creation.uid = Some(sticker.uid);
        let request = creation.clone();
        let scope = session.scope.clone();
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_tag_busy(true);
        state.set_creation_submitted(true);
        state.set_tag_can_confirm(false);
        state.set_tag_prompt(self.t("Creating spool in FilaMan… Keep the sticker in place.",
            "Spule wird in FilaMan angelegt… Sticker liegen lassen.").into());
        let service = self.filaman.clone();
        let weak = self.self_ref.clone();
        let spawner = self.framework.borrow().spawner;
        if spawner.spawn_heap(async move {
            let result = service.create_spool(&scope, request.filament_id, request.location_id,
                request.weight, &request.request_id, sticker.uid, None).await;
            if let Some(controller) = weak.upgrade() {
                let mut controller = controller.borrow_mut();
                if let Ok((id, created)) = result {
                    controller.auto_label(&scope, id, created, immediate);
                }
                controller.creation_result(sticker, result.map(|(id, _)| id));
            }
        }).is_err() {
            state.set_creation_submitted(false);
            self.reset_tag_prompt(self.t("Could not start request. Present sticker again.", "Anfrage nicht gestartet. Sticker erneut auflegen."));
        }
    }

    fn creation_result(&mut self, sticker: Sticker, result: Result<u64, String>) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        let id = match result {
            Ok(id) => id,
            Err(error) => {
                self.log_warn(&format!("FilaMan spool creation failed: {error}"));
                let text = if ["HTTP 403", "HTTP 409", "HTTP 422"].iter().any(|code| error.contains(code)) {
                    state.set_creation_submitted(false);
                    if let Some(c) = self.nfc_session.as_mut().and_then(|s| s.creation.as_mut()) { c.uid = None; }
                    if error.contains("HTTP 409") {
                        self.t("Conflict in FilaMan. Check the sticker assignment.", "Konflikt in FilaMan. Sticker-Zuordnung prüfen.")
                    } else if error.contains("HTTP 403") {
                        self.t("Device access denied by FilaMan.", "FilaMan verweigert dem Gerät den Zugriff.")
                    } else {
                        self.t("Check filament, location and weight.", "Filament, Lagerort und Füllmenge prüfen.")
                    }
                } else {
                    self.t("Creation unconfirmed. Present the same sticker again to retry safely.",
                        "Anlage unbestätigt. Denselben Sticker erneut auflegen, um es sicher zu wiederholen.")
                };
                self.reset_tag_prompt(text);
                return;
            }
        };
        let Some(session) = self.nfc_session.as_mut() else { return };
        // Keep the real ID even if the sticker was removed during the POST.
        session.spool_id = Some(id);
        session.creation = None;
        session.created_for = Some(sticker.uid);
        let still_present = session.candidate.as_ref().is_some_and(|current|
            current.uid == sticker.uid && current.original == sticker.original)
            && self.filaman.scope().as_ref() == Some(&session.scope);
        self.clear_wizard();
        state.set_tag_target(format!("FilaMan #{id}").into());
        state.set_tag_busy(false);
        if !still_present {
            self.reset_tag_prompt(self.t("Spool created. Present the same sticker again.",
                "Spule angelegt. Denselben Sticker erneut auflegen."));
            return;
        }
        // Rebuild NDEF for the returned ID before the normal UID and binding checks.
        self.preview_sticker(sticker.uid, &sticker.original, sticker.original.len(), true);
        self.confirm_tag_write();
    }

    fn confirm_tag_write(&mut self) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        if state.get_tag_busy() {
            return;
        }
        let Some(session) = self.nfc_session.as_ref() else { return };
        if session.clear_uid.is_some() && state.get_release_retry() {
            if let Some((id, uid)) = session.location_id.or(session.spool_id).zip(session.writing_uid) {
                self.release_empty_sticker(session.scope.clone(), id, uid);
            }
            return;
        }
        let Some(sticker) = session.candidate.clone() else { return };
        if session.creation.is_some() {
            self.create_for_sticker(sticker);
            return;
        }
        let scope = session.scope.clone();
        let location_id = session.location_id;
        let spool_id = session.spool_id;
        let clearing = session.clear_uid.is_some();
        let web = session.web.as_ref().map(|(_, stamp)| stamp.clone());
        let service = self.filaman.clone();
        let weak = self.self_ref.clone();
        let spawner = self.framework.borrow().spawner;
        state.set_tag_busy(true);
        state.set_tag_can_confirm(false);
        state.set_tag_prompt(self.t("Checking NFC assignment in FilaMan…", "NFC-Zuordnung in FilaMan wird geprüft…").into());
        if spawner.spawn_heap(async move {
            let result = async {
                if clearing {
                    let id = location_id.or(spool_id).ok_or("Missing sticker target")?;
                    return service.release_sticker(&scope, id, sticker.uid, false, location_id.is_some()).await;
                }
                if let Some(id) = location_id {
                    return service.check_location_tag(&scope, id, sticker.uid).await;
                }
                let spool_id = spool_id.ok_or("Missing spool ID")?;
                service.check_tag_binding(&scope, spool_id, sticker.uid, None).await?;
                if let Some(stamp) = web {
                    service.verify_web_write(&scope, spool_id, &stamp).await?;
                }
                Ok(())
            }.await;
            if let Some(controller) = weak.upgrade() {
                controller.borrow_mut().start_verified_write(sticker, result);
            }
        }).is_err() {
            self.show_tag_error(self.t("Could not start the FilaMan request", "FilaMan-Abfrage konnte nicht gestartet werden"));
        }
    }

    fn start_verified_write(&mut self, sticker: Sticker, result: Result<(), String>) {
        if let Err(error) = result {
            self.log_warn(&format!("FilaMan NFC check failed: {error}"));
            let text = if self.nfc_session.as_ref().is_some_and(|s| s.location_id.is_some()) {
                self.t("Check location, sticker assignment and connection.", "Lagerort, Sticker-Zuordnung und Verbindung prüfen.")
            } else if self.nfc_session.as_ref().is_some_and(|s| s.clear_uid.is_some()) {
                self.t("Assignment check failed. Sticker unchanged.", "Zuordnung nicht bestätigt. Sticker unverändert.")
            } else if error.contains("HTTP 409") {
                self.t("Tag already assigned or spool RFID slots are full", "Tag zugeordnet oder RFID-Plätze der Spule belegt")
            } else {
                self.t("NFC check failed. Check the FilaMan plugin and connection.", "NFC-Prüfung fehlgeschlagen. FilaMan-Plugin und Verbindung prüfen.")
            };
            self.show_tag_error(text);
            return;
        }
        let Some(session) = self.nfc_session.as_mut() else { return };
        // The sticker may have left the field during the server preflight.
        // Require a fresh confirmation even if it is already back.
        if session.clear_uid.is_some() && session.candidate.is_none() {
            self.reset_tag_prompt(self.t("Place the same sticker back on the reader.", "Bitte denselben Sticker wieder auflegen."));
            if let Some((uid, memory)) = self.present_sticker.clone() {
                self.preview_sticker(uid, &memory, memory.len(), true);
            }
            return;
        }
        let clear_allowed = if session.location_id.is_some() {
            self.filaman.can_clear_location()
        } else {
            self.filaman.can_clear_sticker()
        };
        if (session.clear_uid.is_some() && !clear_allowed)
            || session.candidate.as_ref().is_none_or(|current| current.uid != sticker.uid || current.original != sticker.original)
            || self.filaman.scope().as_ref() != Some(&session.scope) || !self.filaman.can_write_tags()
        {
            self.show_tag_error(self.t("Sticker or FilaMan registration changed. Scan again.", "Sticker oder FilaMan-Registrierung gewechselt. Erneut scannen."));
            return;
        }
        session.writing_uid = Some(sticker.uid);
        if sticker.already_written {
            self.finish_tag_write(&sticker.uid, &Ok(()));
            return;
        }
        let blank = sticker.recovery_blank.as_deref().unwrap_or(&sticker.original).to_vec();
        let result = self._reader.borrow_mut().request_type2_write(
            sticker.uid.to_vec(), sticker.original, sticker.replacement, sticker.recovery_blank, session.clear_uid.and(session.location_id.or(session.spool_id)),
        );
        if result.is_err() {
            self.show_tag_error(self.t("Reader busy. Reposition the sticker and try again.", "Leser beschäftigt. Sticker neu auflegen und erneut versuchen."));
        } else {
            session.retry = Some((sticker.uid, blank));
            self.ui.unwrap().global::<ReaderState>().set_tag_prompt(
                self.t("Writing and verifying. Keep the sticker in place.", "Schreiben und Rücklesen. Sticker liegen lassen.").into(),
            );
        }
    }

    fn finish_tag_write(&mut self, uid: &[u8], result: &Result<(), String>) {
        let Some(session) = self.nfc_session.as_mut() else { return };
        let Some(confirmed_uid) = session.writing_uid.filter(|confirmed| confirmed.as_slice() == uid) else { return };
        if let Err(error) = result {
            self.log_warn(&format!("NFC write verification failed: {error}"));
            // Preserve the original blank image and UID while the web request is still valid.
            self.reset_tag_prompt(self.t("Write incomplete. Reposition the same sticker to retry.", "Schreiben unvollständig. Denselben Sticker zum Fortsetzen neu auflegen."));
            return;
        }
        let scope = session.scope.clone();
        if let Some(location_id) = session.location_id {
            if session.clear_uid.is_some() {
                self.release_empty_sticker(scope, location_id, confirmed_uid);
            } else {
                self.bind_location_sticker(scope, location_id, confirmed_uid);
            }
            return;
        }
        let Some(spool_id) = session.spool_id else { return };
        if session.clear_uid.is_some() {
            self.release_empty_sticker(scope, spool_id, confirmed_uid);
            return;
        }
        self.log_info("NFC sticker verified, starting FilaMan assignment");
        let service = self.filaman.clone();
        let weak = self.self_ref.clone();
        let spawner = self.framework.borrow().spawner;
        self.ui.unwrap().global::<ReaderState>().set_tag_prompt(
            self.t("Sticker verified. Assigning it to the spool…", "Sticker verifiziert. Zuordnung zur Spule läuft…").into(),
        );
        if spawner.spawn_heap(async move {
            let result = service.bind_written_tag(&scope, spool_id, confirmed_uid, None).await;
            if let Some(controller) = weak.upgrade() {
                let mut controller = controller.borrow_mut();
                let window = controller.ui.unwrap();
                let state = window.global::<ReaderState>();
                let message = match result {
                    TagBindingOutcome::Assigned => {
                        state.set_tag_assigned(true);
                        controller.end_web_write(Some(confirmed_uid), "");
                        controller.log_info("NFC sticker assigned in FilaMan");
                        if controller.nfc_session.as_ref().is_some_and(|s| s.created_for == Some(confirmed_uid)) {
                            controller.completed_creation = Some((scope, spool_id, confirmed_uid));
                            controller.t("Spool created and sticker assigned", "Spule angelegt und Sticker zugeordnet")
                        } else {
                            controller.t("Sticker verified and assigned", "Sticker verifiziert und zugeordnet")
                        }
                    }
                    TagBindingOutcome::Queued(error) => {
                        controller.end_web_write(None, "Assignment queued");
                        controller.log_warn(&format!("Saved pending NFC assignment: {error}"));
                        controller.t("Sticker verified. Assignment saved for retry.", "Sticker verifiziert. Zuordnung für später gespeichert.")
                    }
                    TagBindingOutcome::RetryRequired(error) => {
                        controller.log_warn(&format!("NFC assignment must be retried manually: {error}"));
                        let message = controller.t("Assignment not saved. Scan the verified sticker again.",
                            "Zuordnung nicht gespeichert. Verifizierten Sticker erneut auflegen.");
                        state.set_status_text(message.into());
                        controller.show_tag_error(message);
                        return;
                    }
                };
                state.set_tag_busy(false);
                controller.nfc_session = None;
                state.set_tag_prompt(message.into());
                state.set_status_text(message.into());
            }
        }).is_err() {
            self.show_tag_error(self.t("Sticker verified. Scan again to assign it.", "Sticker verifiziert. Zur Zuordnung erneut scannen."));
        }
    }

    fn bind_location_sticker(&mut self, scope: FilaManScope, id: u64, uid: [u8; 7]) {
        let service = self.filaman.clone();
        let weak = self.self_ref.clone();
        let spawner = self.framework.borrow().spawner;
        let retry = self.t("Sticker verified. Check FilaMan and scan again to retry.",
            "Sticker verifiziert. FilaMan prüfen und zur Zuordnung erneut auflegen.");
        self.ui.unwrap().global::<ReaderState>().set_tag_prompt(
            self.t("Assigning location…", "Lagerort wird zugeordnet…").into());
        if spawner.spawn_heap(async move {
            let result = service.bind_location_tag(&scope, id, uid).await;
            if let Some(controller) = weak.upgrade() {
                let mut controller = controller.borrow_mut();
                if let Err(error) = result {
                    controller.log_warn(&format!("Location sticker assignment failed: {error}"));
                    controller.show_tag_error(retry);
                    return;
                }
                controller.nfc_session = None;
                let window = controller.ui.unwrap();
                let state = window.global::<ReaderState>();
                state.set_tag_busy(false);
                state.set_tag_assigned(true);
                state.set_tag_prompt(controller.t("Location sticker verified and assigned.",
                    "Lagerort-Sticker verifiziert und zugeordnet.").into());
            }
        }).is_err() {
            self.show_tag_error(retry);
        }
    }

    // Only the reader's verified readback enters this path. Retrying the
    // server request never writes to the sticker a second time.
    fn release_empty_sticker(&mut self, scope: FilaManScope, id: u64, uid: [u8; 7]) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_tag_busy(true);
        state.set_tag_can_confirm(false);
        state.set_tag_prompt(self.t("Sticker empty. Releasing in FilaMan…", "Sticker leer. Zuordnung wird gelöst…").into());
        let service = self.filaman.clone();
        let weak = self.self_ref.clone();
        let spawner = self.framework.borrow().spawner;
        let location = self.nfc_session.as_ref().is_some_and(|s| s.location_id.is_some());
        if spawner.spawn_heap(async move {
            let result = service.release_sticker(&scope, id, uid, true, location).await;
            if let Some(controller) = weak.upgrade() {
                controller.borrow_mut().finish_release(result);
            }
        }).is_err() {
            self.finish_release(Err("Could not start sticker release".into()));
        }
    }

    fn finish_release(&mut self, result: Result<(), String>) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        self.active_tray_uid.clear();
        self.active_spool = None;
        self.reset_filaman_context();
        state.set_has_spool(false);
        state.set_tag_busy(false);
        state.set_release_retry(result.is_err());
        state.set_tag_can_confirm(result.is_err());
        state.set_tag_assigned(result.is_ok());
        let message = match result {
            Ok(()) => {
                let location = self.nfc_session.take().is_some_and(|s| s.location_id.is_some());
                if location {
                    self.t("Sticker cleared. Location and spools kept.", "Sticker geleert. Lagerort und Spulen bleiben erhalten.")
                } else {
                    self.t("Sticker cleared and released. Spool kept.", "Sticker geleert und freigegeben. Spule bleibt erhalten.")
                }
            }
            Err(error) => {
                self.log_warn(&format!("Empty sticker release failed: {error}"));
                self.t("Sticker empty. FilaMan release not confirmed. Retry or check the UID in FilaMan.",
                    "Sticker leer. Freigabe nicht bestätigt. Erneut versuchen oder UID in FilaMan prüfen.")
            }
        };
        state.set_tag_prompt(message.into());
        state.set_status_text(message.into());
    }

    fn show_tag_error(&mut self, message: &str) {
        if self.nfc_session.as_ref().is_some_and(|s| s.web.is_some()) {
            self.end_web_write(None, message);
            self.nfc_session = None;
        }
        self.reset_tag_prompt(message);
    }

    fn reset_tag_prompt(&mut self, message: &str) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_tag_busy(false);
        state.set_tag_can_confirm(false);
        state.set_tag_prompt(message.into());
        if let Some(session) = self.nfc_session.as_mut() {
            session.candidate = None;
            session.writing_uid = None;
        }
    }

    fn open_type2_tag(&mut self, uid: [u8; 7], record: ReadResult) {
        if !self.ui.unwrap().global::<ReaderState>().get_sticker_location().is_empty() {
            self.reset_filaman_context();
        }
        let ReadResult::Found(tag) = record else {
            self.armed_for_location = false;
            let status = match record {
                ReadResult::Blank => self.t("Blank NFC sticker", "Leerer NFC-Sticker"),
                ReadResult::Malformed(_) => self.t("Invalid NFC data", "Ungültige NFC-Daten"),
                _ => self.t("Unsupported NFC sticker", "Nicht unterstützter NFC-Sticker"),
            };
            let window = self.ui.unwrap();
            window.global::<ReaderState>().set_status_text(status.into());
            return;
        };
        let spool = tag.spool_id.as_deref().and_then(positive_id);
        let legacy = tag.sm_id.as_deref().and_then(positive_id);
        let location = tag.location_id.as_deref().and_then(positive_id);
        if spool.is_some() && legacy.is_some() && spool != legacy {
            self.armed_for_location = false;
            self.show_status(self.t("Conflicting spool IDs on this NFC tag", "Widersprüchliche Spulen-IDs auf diesem NFC-Tag"));
            return;
        }
        match (spool.or(legacy), location) {
            (Some(spool_id), None) if tag.location_id.is_none() => self.open_native_spool(uid, spool_id),
            (None, Some(location_id)) if tag.spool_id.is_none() && tag.sm_id.is_none() => {
                self.scan_location_tag(uid, location_id)
            }
            _ => {
                self.armed_for_location = false;
                self.show_status(self.t("Ambiguous FilaMan NFC tag", "Mehrdeutiger FilaMan-NFC-Tag"));
            }
        }
    }

    fn scan_location_tag(&mut self, uid: [u8; 7], location_id: u64) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        if state.get_filaman_busy() || state.get_confirming_archive() { return; }
        if !self.armed_for_location && !state.get_archived() {
            self.reset_filaman_context();
            self.active_spool = None;
            self.active_tray_uid.clear();
            let Some(scope) = self.filaman.scope().filter(|_| self.filaman.integration_enabled()) else {
                self.show_status(self.t("Connect to FilaMan to check the location", "Lagerort mit FilaMan abgleichen"));
                return;
            };
            let Some(location) = self.filaman.sticker_location(&scope, location_id, uid) else {
                self.show_status(self.t("Location sticker not in inventory", "Lagerort-Sticker nicht im Inventar"));
                return;
            };
            self.inventory_scope = Some(scope);
            self.current_location_id = Some(location_id);
            self.displayed_sticker_uid = Some(uid);
            self.show_status(self.t("Scan a spool first to move it", "Zum Umlagern zuerst Spule scannen"));
            state.set_sticker_location(location.name.into());
            state.set_location_count(location.spool_count.and_then(|n| i32::try_from(n).ok()).unwrap_or(-1));
            state.set_can_clear_sticker(self.filaman.can_clear_location() && state.get_can_choose_tag_spool());
            return;
        }
        if !self.armed_for_location || self.inventory_scope.is_none() || self.inventory_scope != self.filaman.scope() {
            state.set_status_text(if state.get_archived() {
                self.t("Archived spools cannot be moved", "Archivierte Spulen können nicht umgelagert werden")
            } else {
                self.t("Scan a spool first", "Bitte zuerst eine Spule scannen")
            }.into());
            return;
        }
        if self.pending_locations.iter().any(|location| location.id == location_id && location.tag_uid == Some(uid)) {
            if let Ok(location_id) = i32::try_from(location_id) {
                self.select_location(location_id);
            }
        } else {
            let message = self.t("Location sticker not assigned in FilaMan", "Lagerort-Sticker ist in FilaMan nicht zugeordnet");
            state.set_status_text(message.into());
            if state.get_choosing_location() {
                state.set_location_prompt(message.into());
            }
        }
    }

    fn open_native_spool(&mut self, uid: [u8; 7], spool_id: u64) {
        self.reset_filaman_context();
        self.displayed_sticker_uid = Some(uid);
        self.active_spool = None;
        let uid_text = hex::encode_upper(uid);
        let active_id = format!("filaman:{spool_id}:{uid_text}");
        self.active_tray_uid = active_id.clone();
        self.show_native_details(spool_id, &uid_text);
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        let Some(scope) = self.filaman.scope().filter(|_| self.filaman.integration_enabled()) else {
            state.set_status_text(self.t("Connect to FilaMan to verify the spool assignment", "Zum Prüfen der Spulenzuordnung mit FilaMan verbinden").into());
            return;
        };
        self.inventory_scope = Some(scope.clone());
        let service = self.filaman.clone();
        let weak = self.self_ref.clone();
        let spawner = self.framework.borrow().spawner;
        state.set_filaman_busy(true);
        state.set_status_text(self.t("Checking NFC assignment in FilaMan…", "NFC-Zuordnung in FilaMan wird geprüft…").into());
        if spawner.spawn_heap(async move {
            let result = service.prepare_native_spool(&scope, spool_id, &uid).await;
            if let Some(controller) = weak.upgrade() {
                let mut controller = controller.borrow_mut();
                if controller.active_tray_uid != active_id || controller.filaman.scope().as_ref() != Some(&scope) {
                    return;
                }
                let window = controller.ui.unwrap();
                let state = window.global::<ReaderState>();
                state.set_filaman_busy(false);
                match result {
                    Ok(spool) => {
                        if let Some(details) = spool.details.as_ref() {
                            let data = details.to_spool(&spool.external_id, &uid_text);
                            controller.render_spool_details(&data);
                            controller.start_product_image_load(&data);
                        } else if let Some(name) = spool.name {
                            state.set_material_name(name.into());
                        }
                        if let SpoolRegistration::Archived(_) = spool.registration {
                            controller.show_archived_spool(spool_id);
                        } else if let SpoolRegistration::Existing { spool_id, location_id, location_name, locations, offline } = spool.registration {
                            controller.show_registered_spool(spool_id, scope, location_id, location_name, locations, offline);
                        }
                    }
                    Err(error) => {
                        controller.log_warn(&format!("Native FilaMan spool lookup failed: {error}"));
                        state.set_status_text(controller.t("Spool assignment could not be confirmed", "Spulenzuordnung konnte nicht bestätigt werden").into());
                    }
                }
            }
        }).is_err() {
            state.set_filaman_busy(false);
            state.set_status_text(self.t("Could not start the FilaMan request", "FilaMan-Abfrage konnte nicht gestartet werden").into());
        }
    }

    fn show_native_details(&self, spool_id: u64, uid: &str) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_reading(false);
        state.set_has_spool(true);
        state.set_native_sticker(true);
        state.set_material_name(format!("{} #{spool_id}", self.t("Spool", "Spule")).into());
        state.set_material_detail("FilaMan · NFC".into());
        state.set_color_name("".into());
        state.set_color_code("".into());
        state.set_bambu_color_code("".into());
        state.set_show_bambu_color_code(false);
        state.set_primary_color(slint::Color::from_rgb_u8(51, 59, 69));
        state.set_has_secondary_color(false);
        state.set_spool_image(Image::default());
        state.set_has_spool_image(false);
        state.set_spool_image_loading(false);
        state.set_physical_parameters("".into());
        state.set_temperature_parameters("".into());
        state.set_drying_parameters("".into());
        state.set_external_id("".into());
        state.set_tag_uid(uid.into());
        state.set_spool_details(ModelRc::default());
        self.framework.borrow().undim_display();
    }
}

fn positive_id(value: &str) -> Option<u64> {
    value.parse().ok().filter(|value| *value > 0)
}
