//! Wire format shared by the device and host tests.
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) fn spool_id(body: &str) -> Option<u64> {
    // Ignore catalog metadata. Never accept a location or slot replacement request.
    #[derive(Deserialize)]
    struct Request {
        spool_id: u64,
        #[serde(default)]
        location_id: Value,
        #[serde(default)]
        location: Value,
        #[serde(default)]
        replace_slot: Value,
    }
    let req: Request = serde_json::from_str(body).ok()?;
    (req.spool_id > 0 && req.location_id.is_null() && req.location.is_null() && req.replace_slot.is_null()).then_some(req.spool_id)
}

pub(crate) fn pending_stamp(response: &Value) -> Option<&str> {
    if response.get("pending")?.as_bool()? {
        response.get("issued_at")?.as_str().filter(|s| !s.is_empty())
    } else {
        None
    }
}

// The plugin already bound the UID. A second assignment with spool_id could
// displace an existing chip. The native status endpoint also accepts UID alone.
pub(crate) fn report(uid: Option<[u8; 7]>, error: &str) -> Value {
    match uid {
        Some(uid) => json!({"success": true, "tag_uuid": hex::encode_upper(uid)}),
        None => json!({"success": false, "error_message": error}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_spool_requests_are_accepted() {
        assert_eq!(spool_id(r#"{"spool_id":66,"protocol":"filaman","brand":"Example"}"#), Some(66));
        for body in [
            "",
            "{}",
            r#"{"location_id":13}"#,
            r#"{"spool_id":0}"#,
            r#"{"spool_id":-2}"#,
            r#"{"spool_id":"66"}"#,
            r#"{"spool_id":1,"spool_id":2}"#,
            r#"{"spool_id":66,"location_id":1}"#,
            r#"{"spool_id":66,"replace_slot":2}"#,
        ] {
            assert_eq!(spool_id(body), None, "{body}");
        }
    }

    #[test]
    fn require_fresh_pending_result_and_never_reassign_in_callback() {
        assert_eq!(pending_stamp(&json!({"pending":true, "issued_at":"abc"})), Some("abc"));
        assert_eq!(pending_stamp(&json!({"pending":false, "issued_at":"abc"})), None);
        assert_eq!(pending_stamp(&json!({"pending":true})), None);
        assert_eq!(
            report(Some([4, 1, 2, 3, 4, 5, 0xab]), ""),
            json!({"success":true,"tag_uuid":"040102030405AB"})
        );
        assert_eq!(report(None, "Cancelled"), json!({"success":false,"error_message":"Cancelled"}));
    }
}
