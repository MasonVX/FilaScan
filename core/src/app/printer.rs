use super::*;
use labels::{Capabilities, Preferences};
use serde_json::{Value, json};

const PREFS: &str = "/filascan/filaman/labels.jsn";

#[derive(Default)]
pub(super) struct Printer {
    scope: Option<FilaManScope>,
    capabilities: Option<Capabilities>,
    last_auto: Option<u64>,
}

pub(super) fn connect(c: &Rc<RefCell<ReaderController>>) {
    let weak = Rc::downgrade(c);
    let window = c.borrow().ui.unwrap();
    let s = window.global::<ReaderState>();
    s.on_label_refresh(move || {
        if let Some(c) = weak.upgrade() {
            c.borrow_mut().discover_printer(true);
        }
    });
    let weak = Rc::downgrade(c);
    s.on_label_save(move |i, on| {
        if let Some(c) = weak.upgrade() {
            c.borrow_mut().save_printer(i, on);
        }
    });
    let weak = Rc::downgrade(c);
    s.on_label_print(move || {
        let Some(c) = weak.upgrade() else { return };
        let c = c.borrow();
        let w = c.ui.unwrap();
        let s = w.global::<ReaderState>();
        let Some(id) = c.registered_spool_id else { return };
        if s.get_printer_page() && s.get_label_target().as_str() == format!("#{id}") && c.inventory_scope == c.printer.scope && !s.get_label_busy() {
            s.set_printer_page(false);
            c.send_label(id, s.get_label_once());
        }
    });
}

impl ReaderController {
    pub(super) fn poll_printer(&mut self) {
        let scope = self.filaman.scope().filter(|_| self.filaman.integration_enabled());
        let w = self.ui.unwrap();
        let s = w.global::<ReaderState>();
        if scope != self.printer.scope || self.filaman.is_offline() {
            if self.printer.scope.take().is_some() {
                self.printer = Printer::default();
                s.set_printer_page(false);
                s.set_printer_configured(false);
                s.set_printer_missing(false);
                s.set_printer_denied(false);
                s.set_label_auto(false);
                s.set_label_result("".into());
                s.set_label_notice(false);
                s.set_label_templates(ModelRc::default());
                s.set_label_index(-1);
            }
            if scope.is_some() && !self.filaman.is_offline() && !s.get_label_loading() && !s.get_label_busy() && !s.get_label_saving() {
                self.printer.scope = scope;
                self.discover_printer(false);
            }
        }
    }

    fn discover_printer(&mut self, live: bool) {
        let Some(scope) = self.printer.scope.clone() else { return };
        let w = self.ui.unwrap();
        let s = w.global::<ReaderState>();
        if s.get_label_loading() || s.get_label_saving() || s.get_label_busy() {
            return;
        }
        s.set_label_loading(true);
        s.set_printer_no_template(false);
        s.set_printer_missing(false);
        s.set_printer_denied(false);
        s.set_printer_ready(false);
        s.set_printer_status(self.t("Checking…", "Prüfe…").into());
        let service = self.filaman.clone();
        let weak = self.self_ref.clone();
        let store = self.framework.borrow().file_store();
        let spawner = self.framework.borrow().spawner;
        if spawner
            .spawn_heap(async move {
                let prefs = store
                    .lock()
                    .await
                    .read_file_bytes(PREFS)
                    .await
                    .ok()
                    .and_then(|b| serde_json::from_slice::<(FilaManScope, Preferences)>(&b).ok())
                    .filter(|(saved, _)| saved == &scope)
                    .map(|(_, p)| p)
                    .unwrap_or_default();
                let result = service.label_api(&scope, "capabilities", None).await;
                let (caps, error) = match result {
                    Ok(value) => (Capabilities::parse(value), String::new()),
                    Err(error) => (None, error),
                };
                let Some(c) = weak.upgrade() else { return };
                let w = c.borrow().ui.unwrap();
                let s = w.global::<ReaderState>();
                let check = live && caps.as_ref().is_some_and(|c| c.configured && !c.templates.is_empty());
                {
                    let mut c = c.borrow_mut();
                    if c.printer.scope.as_ref() != Some(&scope) || service.scope().as_ref() != Some(&scope) {
                        s.set_label_loading(false);
                        return;
                    }
                    if let Some(cap) = &caps {
                        cap.apply(&s, &prefs);
                        if !prefs.template.is_empty() && s.get_label_index() < 0 {
                            s.set_label_result(c.t("Select another template", "Andere Vorlage wählen").into());
                        }
                        if !cap.configured {
                            s.set_printer_status(c.t("Not configured", "Nicht eingerichtet").into());
                        } else if cap.templates.is_empty() {
                            s.set_printer_no_template(true);
                            s.set_printer_status(c.t("No shared template", "Keine Vorlage freigegeben").into());
                        } else if !check {
                            s.set_printer_status(c.t("Not checked", "Nicht geprüft").into());
                        }
                    } else {
                        s.set_printer_missing(error.contains("404"));
                        s.set_printer_denied(error.contains("403") || error.contains("401"));
                        s.set_label_templates(ModelRc::default());
                        s.set_label_index(-1);
                        s.set_printer_configured(false);
                        s.set_label_auto(false);
                        s.set_printer_name("Label Printer".into());
                        s.set_printer_status(
                            if error.contains("404") {
                                c.t("Plugin missing", "Plugin fehlt")
                            } else if error.contains("403") || error.contains("401") {
                                c.t("Access denied", "Zugriff verweigert")
                            } else {
                                c.t("Unavailable", "Nicht verfügbar")
                            }
                            .into(),
                        );
                    }
                    c.printer.capabilities = caps;
                }
                if check {
                    let result = service.label_api(&scope, "status", None).await;
                    if c.borrow().printer.scope.as_ref() == Some(&scope) {
                        let error = result.as_ref().err().map(String::as_str).unwrap_or("");
                        s.set_printer_missing(error.contains("404"));
                        s.set_printer_denied(error.contains("403") || error.contains("401"));
                        let value = result.unwrap_or(Value::Null);
                        if s.get_printer_missing() || s.get_printer_denied() {
                            s.set_printer_configured(false);
                        }
                        s.set_printer_ready(value["api_version"] == 1 && value["status"] == "ready");
                        s.set_printer_status(
                            if s.get_printer_missing() {
                                c.borrow().t("Plugin missing", "Plugin fehlt")
                            } else if s.get_printer_denied() {
                                c.borrow().t("Access denied", "Zugriff verweigert")
                            } else {
                                labels::status(&value, s.get_german())
                            }.into(),
                        );
                    }
                }
                s.set_label_loading(false);
            })
            .is_err()
        {
            s.set_label_loading(false);
            s.set_printer_status(self.t("Unavailable", "Nicht verfügbar").into());
        }
    }

    fn save_printer(&self, index: i32, automatic: bool) {
        let Some(scope) = self.printer.scope.clone() else { return };
        let Some(id) = self.printer.capabilities.as_ref().and_then(|c| c.id(index)) else {
            return;
        };
        let w = self.ui.unwrap();
        let s = w.global::<ReaderState>();
        if s.get_label_saving() || s.get_label_loading() {
            return;
        }
        let prefs = Preferences {
            template: id.into(),
            automatic,
        };
        let Ok(bytes) = serde_json::to_vec(&(&scope, &prefs)) else { return };
        let weak = self.self_ref.clone();
        let store = self.framework.borrow().file_store();
        let spawner = self.framework.borrow().spawner;
        s.set_label_saving(true);
        if spawner
            .spawn_heap(async move {
                let ok = store.lock().await.create_write_file_bytes(PREFS, &bytes).await.is_ok();
                let Some(c) = weak.upgrade() else { return };
                let c = c.borrow();
                let w = c.ui.unwrap();
                let s = w.global::<ReaderState>();
                s.set_label_saving(false);
                if c.printer.scope.as_ref() != Some(&scope) {
                    return;
                }
                if ok {
                    s.set_label_index(index);
                    s.set_label_auto(automatic);
                    s.set_label_result("".into());
                } else {
                    s.set_label_result(c.t("SD save failed", "SD-Speichern fehlgeschlagen").into());
                }
            })
            .is_err()
        {
            s.set_label_saving(false);
            s.set_label_result(self.t("Save failed", "Speichern fehlgeschlagen").into());
        }
    }

    pub(super) fn auto_label(&mut self, scope: &FilaManScope, id: u64, created: bool, immediate: bool) {
        let w = self.ui.unwrap();
        let s = w.global::<ReaderState>();
        if self.printer.scope.as_ref() != Some(scope) || !s.get_label_auto() || !labels::eligible(id, created, immediate, self.printer.last_auto) {
            return;
        }
        self.printer.last_auto = Some(id);
        self.send_label(id, s.get_label_index());
    }

    fn send_label(&self, id: u64, index: i32) {
        let Some(scope) = self.printer.scope.clone() else { return };
        let w = self.ui.unwrap();
        let s = w.global::<ReaderState>();
        let service = self.filaman.clone();
        let template = self.printer.capabilities.as_ref().and_then(|c| c.id(index));
        if id == 0
            || template.is_none()
            || !s.get_printer_configured()
            || s.get_label_busy()
            || service.scope().as_ref() != Some(&scope)
            || service.is_offline()
        {
            s.set_label_result(format!("#{id} · {}", self.t("Not sent", "Nicht gesendet")).into());
            s.set_label_notice(true);
            return;
        }
        let job = json!({"request_id":nfc::request_uuid(),"spool_id":id,"template_id":template});
        let weak = self.self_ref.clone();
        let spawner = self.framework.borrow().spawner;
        s.set_label_busy(true);
        s.set_label_result(format!("#{id} · {}", self.t("Printing…", "Druck läuft…")).into());
        s.set_label_notice(true);
        if spawner
            .spawn_heap(async move {
                let response = service.label_api(&scope, "print-spool", Some(&job)).await;
                let Some(c) = weak.upgrade() else { return };
                let c = c.borrow();
                let w = c.ui.unwrap();
                let s = w.global::<ReaderState>();
                s.set_label_busy(false);
                if service.scope().as_ref() != Some(&scope) {
                    return;
                }
                if response.as_ref().is_ok_and(|r| r["reason_code"] == "template_unavailable")
                    || response.as_ref().is_err_and(|e| e.ends_with("403") || e.ends_with("401"))
                {
                    s.set_label_auto(false);
                    s.set_printer_configured(false);
                }
                let message = match response {
                    Err(e) if ["401", "403", "404", "409", "422"].iter().any(|code| e.ends_with(code)) => {
                        format!("#{id} · {}", c.t("Print rejected", "Druck abgelehnt"))
                    }
                    other => labels::outcome(&job, &other.unwrap_or(Value::Null), s.get_german()),
                };
                s.set_label_result(message.into());
                s.set_label_notice(true);
            })
            .is_err()
        {
            s.set_label_busy(false);
            s.set_label_result(self.t("Not sent", "Nicht gesendet").into());
        }
    }
}
