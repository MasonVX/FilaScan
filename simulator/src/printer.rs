use super::*;
use serde_json::json;

fn capabilities() -> labels::Capabilities {
    labels::Capabilities::parse(
        json!({"api_version":1,"configured":true,"printer_name":"Brother QL-720NW",
        "templates":[{"id":"default","name":"Standard"},{"id":"preset:8","name":"Compact · QR"}],
        "default_template_id":"default"}),
    )
    .unwrap()
}

pub fn reset(s: &ReaderState) {
    s.set_simulated_printer("ready".into());
    s.set_printer_page(false);
    s.set_label_notice(false);
    s.set_label_result("".into());
    capabilities().apply(s, &labels::Preferences::default());
    refresh(s);
}

pub fn refresh(s: &ReaderState) {
    let mode = s.get_simulated_printer();
    let de = s.get_german();
    let unavailable = matches!(mode.as_str(), "missing" | "denied");
    s.set_printer_missing(mode == "missing");
    s.set_printer_denied(mode == "denied");
    s.set_printer_no_template(mode == "removed");
    if mode == "removed" || unavailable {
        s.set_label_templates(ModelRc::default());
        s.set_label_index(-1);
        s.set_label_auto(false);
    } else if s.get_label_index() < 0 {
        capabilities().apply(s, &labels::Preferences::default());
    }
    s.set_printer_ready(matches!(mode.as_str(), "ready" | "confirmed"));
    s.set_printer_configured(!unavailable && mode != "unconfigured" && mode != "removed");
    s.set_printer_status(
        match mode.as_str() {
            "missing" => {
                if de {
                    "Plugin fehlt"
                } else {
                    "Plugin missing"
                }
            }
            "denied" => {
                if de {
                    "Zugriff verweigert"
                } else {
                    "Access denied"
                }
            }
            "removed" => {
                if de {
                    "Vorlage fehlt"
                } else {
                    "Template unavailable"
                }
            }
            status => labels::status(
                &json!({"api_version":1,"status":if status=="confirmed" {"ready"} else {status}}),
                de,
            ),
        }
        .into(),
    );
}

fn print(s: &ReaderState, id: u64, index: i32) {
    if s.get_filaman_offline() || !s.get_printer_configured() || s.get_label_busy() {
        return;
    }
    let c = capabilities();
    let Some(template) = c.id(index) else { return };
    let job = json!({"request_id":"sim","spool_id":id,"template_id":template});
    let mut reply = job.clone();
    reply["api_version"] = json!(1);
    match s.get_simulated_printer().as_str() {
        "confirmed" => reply["outcome"] = json!("confirmed"),
        "timeout" => reply = serde_json::Value::Null,
        mode @ ("busy" | "offline") => {
            reply["outcome"] = json!("not_sent");
            reply["reason_code"] = json!(format!("printer_{mode}"));
        }
        _ => reply["outcome"] = json!("sent_unconfirmed"),
    }
    s.set_label_result(labels::outcome(&job, &reply, s.get_german()).into());
    s.set_label_notice(true);
    s.set_printer_page(false);
}

pub fn automatic(s: &ReaderState, id: u64) {
    if s.get_label_auto() && labels::eligible(id, true, !s.get_filaman_offline(), None) {
        print(s, id, s.get_label_index());
    }
}

pub fn connect(view: &AppWindow) {
    let s = view.global::<ReaderState>();
    reset(&s);
    let weak = view.as_weak();
    s.on_label_refresh(move || refresh(&weak.unwrap().global::<ReaderState>()));
    let weak = view.as_weak();
    s.on_label_save(move |i, on| {
        let v = weak.unwrap();
        let s = v.global::<ReaderState>();
        s.set_label_index(i);
        s.set_label_auto(on);
    });
    let weak = view.as_weak();
    s.on_label_print(move || {
        let v = weak.unwrap();
        let s = v.global::<ReaderState>();
        if let Ok(id) = s.get_label_target().trim_start_matches('#').parse() {
            print(&s, id, s.get_label_once());
        }
    });
}
