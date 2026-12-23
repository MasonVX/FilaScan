use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub(super) struct PluginFeatures {
    pub import: bool,
    #[serde(default)]
    pub import_review: bool,
    pub move_location: bool,
    pub archive: bool,
    pub tag_binding: bool,
    #[serde(default)]
    pub web_write: bool,
    #[serde(default)]
    pub create_spool: bool,
    #[serde(default)]
    pub sticker_reuse: bool,
    #[serde(default)]
    pub sticker_clear: bool,
    #[serde(default)]
    pub location_sticker_clear: bool,
    #[serde(default)]
    pub auto_assign: bool,
    #[serde(default)]
    pub openprinttag_metadata: bool,
}

impl PluginFeatures {
    pub fn from_status(response: &Value) -> Self {
        if response.get("status").and_then(Value::as_str) != Some("ready") {
            return Self::default();
        }
        let advertised = |feature| response.get(feature).and_then(Value::as_bool) == Some(true);
        Self {
            import: advertised("location_selection"),
            import_review: advertised("import_review"),
            move_location: advertised("location_management"),
            archive: advertised("spool_archiving"),
            tag_binding: advertised("native_rfid_tag_binding"),
            web_write: advertised("web_write"),
            create_spool: advertised("create_spool"),
            sticker_reuse: advertised("sticker_reuse"),
            sticker_clear: advertised("sticker_clear"),
            location_sticker_clear: advertised("location_sticker_clear"),
            auto_assign: advertised("auto_assign"),
            openprinttag_metadata: advertised("openprinttag_metadata"),
        }
    }

    pub fn label(self) -> &'static str {
        if self == Self::default() { "native" } else { "plugin" }
    }
}

pub(super) fn plugin_unavailable(error: &str) -> bool {
    matches!(error, "FilaMan returned HTTP 404" | "FilaMan returned HTTP 403")
}

pub(super) fn native_move_body(location_id: u64) -> Value {
    json!({ "location_id": location_id })
}

pub(super) fn native_move_confirmed(response: &Value, spool_id: u64, location_id: u64) -> bool {
    response.get("event_type").and_then(Value::as_str) == Some("move_location")
        && response.get("spool_id").and_then(Value::as_u64) == Some(spool_id)
        && response.get("to_location_id").and_then(Value::as_u64) == Some(location_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_native_legacy_plugin_and_nfc_plugin() {
        assert_eq!(PluginFeatures::default().label(), "native");
        let mut status = json!({
            "status": "ready", "location_selection": true,
            "location_management": true, "spool_archiving": true,
        });
        let legacy = PluginFeatures::from_status(&status);
        assert!(legacy.import && legacy.move_location && legacy.archive);
        assert!(!legacy.tag_binding && !legacy.import_review);
        status["import_review"] = json!(true);
        assert!(PluginFeatures::from_status(&status).import_review);
        status["native_rfid_tag_binding"] = json!(true);
        assert!(PluginFeatures::from_status(&status).tag_binding);
        assert!(!PluginFeatures::from_status(&status).web_write);
        status["web_write"] = json!(true);
        status["create_spool"] = json!(true);
        let features = PluginFeatures::from_status(&status);
        assert!(features.web_write && features.create_spool);
        let old: PluginFeatures = serde_json::from_value(json!({
            "import": true, "move_location": true, "archive": true, "tag_binding": true
        })).unwrap();
        assert!(!old.import_review && !old.sticker_reuse && !old.auto_assign && !features.auto_assign);
        status["auto_assign"] = json!(true);
        assert!(PluginFeatures::from_status(&status).auto_assign);
        assert!(old.tag_binding && !old.web_write && !old.create_spool);
        status["status"] = json!("disabled");
        assert_eq!(PluginFeatures::from_status(&status), PluginFeatures::default());
    }

    #[test]
    fn connection_failure_does_not_switch_move_routes() {
        assert!(plugin_unavailable("FilaMan returned HTTP 404"));
        assert!(plugin_unavailable("FilaMan returned HTTP 403"));
        assert!(!plugin_unavailable("FilaMan returned HTTP 401"));
        assert!(!plugin_unavailable("FilaMan returned HTTP 503"));
        assert!(!plugin_unavailable("HTTP response failed: timeout"));
    }

    #[test]
    fn native_moves_send_only_ids_and_require_a_matching_confirmation() {
        let request = native_move_body(42);
        assert_eq!(request, json!({ "location_id": 42 }));
        let response = json!({ "event_type": "move_location", "spool_id": 7, "to_location_id": 42 });
        assert!(native_move_confirmed(&response, 7, 42));
        assert!(!native_move_confirmed(&response, 8, 42));
        assert!(!native_move_confirmed(&response, 7, 43));
        assert!(!native_move_confirmed(&json!({ "event_type": "archived", "spool_id": 7, "to_location_id": 42 }), 7, 42));
        assert!(!native_move_confirmed(&request, 7, 42));
    }
}
