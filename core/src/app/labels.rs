// Shared by the embedded client and the simulator. No print requests are persisted.
use super::ReaderState;
use alloc::{format, string::String, vec::Vec};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use slint::{ModelRc, VecModel};

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Preferences {
    pub template: String,
    pub automatic: bool,
}

#[derive(Deserialize)]
pub struct Template {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize)]
pub struct Capabilities {
    api_version: u32,
    pub configured: bool,
    printer_name: Option<String>,
    templates: Vec<Template>,
    default_template_id: Option<String>,
}

impl Capabilities {
    pub fn parse(value: Value) -> Option<Self> {
        let c: Self = serde_json::from_value(value).ok()?;
        if c.api_version != 1
            || c.templates
                .iter()
                .enumerate()
                .any(|(i, t)| t.id.is_empty() || t.id.len() > 128 || t.name.is_empty() || c.templates[..i].iter().any(|other| other.id == t.id))
        {
            return None;
        }
        Some(c)
    }

    pub fn has_templates(&self) -> bool {
        !self.templates.is_empty()
    }

    pub fn apply(&self, s: &ReaderState, prefs: &Preferences) {
        s.set_printer_name(self.printer_name.as_deref().unwrap_or("Label Printer").into());
        s.set_printer_configured(self.configured && self.has_templates());
        let id = if prefs.template.is_empty() {
            self.default_template_id.as_deref()
        } else {
            Some(prefs.template.as_str())
        };
        let idx = self.templates.iter().position(|t| Some(t.id.as_str()) == id);
        s.set_label_templates(ModelRc::new(VecModel::from(
            self.templates.iter().map(|t| t.name.as_str().into()).collect::<Vec<_>>(),
        )));
        s.set_label_index(idx.map_or(-1, |i| i as i32));
        s.set_label_auto(self.configured && idx.is_some() && prefs.automatic && !prefs.template.is_empty());
    }

    pub fn id(&self, index: i32) -> Option<&str> {
        self.templates.get(index as usize).map(|t| t.id.as_str())
    }
}

pub fn eligible(id: u64, created: bool, immediate: bool, last: Option<u64>) -> bool {
    id > 0 && created && immediate && last != Some(id)
}

pub fn status(value: &Value, de: bool) -> &'static str {
    let pair = match (value["api_version"].as_u64(), value["status"].as_str()) {
        (Some(1), Some("ready")) => ("Bereit", "Ready"),
        (Some(1), Some("offline")) => ("Offline", "Offline"),
        (Some(1), Some("busy")) => ("Belegt", "Busy"),
        (Some(1), Some("unconfigured")) => ("Nicht eingerichtet", "Not configured"),
        _ => ("Status unbekannt", "Status unknown"),
    };
    if de { pair.0 } else { pair.1 }
}

pub fn outcome(job: &Value, response: &Value, de: bool) -> String {
    let valid = response["api_version"] == 1
        && ["request_id", "template_id", "spool_id"]
            .iter()
            .all(|&k| !job[k].is_null() && job[k] == response[k]);
    let pair = match (valid, response["outcome"].as_str()) {
        (true, Some("confirmed")) => ("Druck bestätigt", "Print confirmed"),
        (true, Some("sent_unconfirmed")) => ("Gesendet · Druck prüfen", "Sent · check printer"),
        (true, Some("not_sent")) => match response["reason_code"].as_str() {
            Some("roll_mismatch") => ("Falsche Rolle", "Wrong roll"),
            Some("printer_busy") => ("Drucker belegt", "Printer busy"),
            Some("printer_offline") => ("Drucker offline", "Printer offline"),
            Some("template_unavailable") => ("Vorlage fehlt", "Template unavailable"),
            Some("printer_unconfigured") => ("Drucker nicht eingerichtet", "Printer not configured"),
            Some("timeout") => ("Zeitlimit · nicht gesendet", "Timeout · not sent"),
            _ => ("Nicht gesendet", "Not sent"),
        },
        _ => ("Druck unklar · Drucker prüfen", "Unknown · check printer"),
    };
    format!("#{} · {}", job["spool_id"], if de { pair.0 } else { pair.1 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_first_live_creation_prints() {
        assert!(eligible(66, true, true, None));
        for (id, new, live, last) in [
            (0, true, true, None),
            (66, false, true, None),
            (66, true, false, None),
            (66, true, true, Some(66)),
        ] {
            assert!(!eligible(id, new, live, last));
        }
    }
    #[test]
    fn uncertain_responses_never_confirm() {
        let job = json!({"request_id":"r","spool_id":66,"template_id":"default"});
        let mut reply = job.clone();
        reply["api_version"] = json!(1);
        for (code, expected) in [
            ("confirmed", "confirmed"),
            ("sent_unconfirmed", "Sent"),
            ("not_sent", "Not sent"),
            ("outcome_unknown", "check printer"),
        ] {
            reply["outcome"] = json!(code);
            assert!(outcome(&job, &reply, false).contains(expected));
        }
        reply["outcome"] = json!("confirmed");
        reply["request_id"] = json!("other");
        assert!(outcome(&job, &reply, false).contains("check printer"));
        assert!(outcome(&job, &Value::Null, false).contains("check printer"));
        assert!(Capabilities::parse(json!({"api_version":2,"configured":true,"templates":[]})).is_none());
    }
}
