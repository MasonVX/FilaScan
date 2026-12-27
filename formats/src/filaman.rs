//! FilaMan's small NFC Forum Type 2 NDEF record codec.
//!
//! The reader passes only the Type 2 user area (starting at page 4), so this
//! module deliberately does not consume or emit the Capability Container.

use alloc::{
    string::{String, ToString},
    vec::Vec,
};

use serde_json::{Map, Number, Value};

pub const MIME_TYPE: &[u8] = b"application/json";
/// Hard ceiling for data read from a tag, even if a caller supplies a larger
/// buffer. This is far above the capacities of NTAG213/215.
pub const MAX_USER_MEMORY: usize = 2048;
pub const MAX_JSON_PAYLOAD: usize = 1024;
const MAX_IDENTIFIER_LENGTH: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilamanTag {
    pub spool_id: Option<String>,
    pub sm_id: Option<String>,
    pub location_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    TooLarge,
    InvalidTlv,
    InvalidNdef,
    ChunkedRecord,
    InvalidJson,
    InvalidSpoolId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadResult {
    Found(FilamanTag),
    Blank,
    Foreign,
    Malformed(DecodeError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeError {
    InvalidSpoolId,
    InvalidLocationId,
    PayloadTooLarge,
    CapacityTooSmall,
}

/// Read a Type 2 user area. Blank memory and valid non-FilaMan NDEF are
/// distinct from malformed data so callers can make conservative write choices.
pub fn decode_user_memory(memory: &[u8]) -> ReadResult {
    if memory.len() > MAX_USER_MEMORY {
        return ReadResult::Malformed(DecodeError::TooLarge);
    }
    let scan = match scan_type2_tlvs(memory) {
        Ok(scan) => scan,
        Err(error) => return ReadResult::Malformed(error),
    };
    if scan.blank {
        return ReadResult::Blank;
    }
    let Some(message) = scan.message else {
        return ReadResult::Foreign;
    };
    if message.is_empty() {
        return ReadResult::Blank;
    }
    match find_filaman_payload(message) {
        Ok(Some(payload)) => decode_json(payload),
        Ok(None) => ReadResult::Foreign,
        Err(error) => ReadResult::Malformed(error),
    }
}

struct TlvScan<'a> {
    message: Option<&'a [u8]>,
    blank: bool,
}

/// Encode a minimal FilaMan spool record (`spool_id` is always a JSON string).
/// Returns the complete Type 2 user-area image: NDEF TLV and terminator, but no
/// Capability Container. `capacity` is the available user-area byte count.
pub fn encode_spool(spool_id: &str, capacity: usize) -> Result<Vec<u8>, EncodeError> {
    if spool_id.trim().is_empty()
        || spool_id.len() > MAX_IDENTIFIER_LENGTH
        || spool_id.chars().any(char::is_control)
    {
        return Err(EncodeError::InvalidSpoolId);
    }
    let mut object = Map::new();
    object.insert("spool_id".into(), Value::String(String::from(spool_id)));
    encode_object(object, capacity)
}

/// Encode a location-only reference with a positive decimal identifier.
pub fn encode_location(location_id: &str, capacity: usize) -> Result<Vec<u8>, EncodeError> {
    if !location_id.bytes().all(|b| b.is_ascii_digit())
        || !location_id.parse::<u64>().is_ok_and(|id| id > 0)
    {
        return Err(EncodeError::InvalidLocationId);
    }
    let mut object = Map::new();
    object.insert("location_id".into(), Value::String(String::from(location_id)));
    encode_object(object, capacity)
}

fn encode_object(object: Map<String, Value>, capacity: usize) -> Result<Vec<u8>, EncodeError> {
    let payload =
        serde_json::to_vec(&Value::Object(object)).map_err(|_| EncodeError::PayloadTooLarge)?;
    if payload.len() > MAX_JSON_PAYLOAD {
        return Err(EncodeError::PayloadTooLarge);
    }
    let ndef = encode_ndef(&payload)?;
    let mut output = Vec::with_capacity(ndef.len() + 4);
    output.push(0x03); // NDEF Message TLV
    if ndef.len() < 0xff {
        output.push(ndef.len() as u8);
    } else {
        if ndef.len() > u16::MAX as usize {
            return Err(EncodeError::PayloadTooLarge);
        }
        output.push(0xff);
        output.extend_from_slice(&(ndef.len() as u16).to_be_bytes());
    }
    output.extend_from_slice(&ndef);
    output.push(0xfe); // Terminator TLV
    if output.len() > capacity {
        return Err(EncodeError::CapacityTooSmall);
    }
    Ok(output)
}

fn encode_ndef(payload: &[u8]) -> Result<Vec<u8>, EncodeError> {
    if payload.len() > MAX_JSON_PAYLOAD || payload.len() > u32::MAX as usize {
        return Err(EncodeError::PayloadTooLarge);
    }
    let mut ndef = Vec::with_capacity(2 + MIME_TYPE.len() + 4 + payload.len());
    // MB + ME + SR + TNF=MIME media (0xD2 for a one-record message).
    ndef.push(if payload.len() < 256 { 0xd2 } else { 0xc2 });
    ndef.push(MIME_TYPE.len() as u8);
    if payload.len() < 256 {
        ndef.push(payload.len() as u8);
    } else {
        ndef.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    }
    ndef.extend_from_slice(MIME_TYPE);
    ndef.extend_from_slice(payload);
    Ok(ndef)
}

fn scan_type2_tlvs(memory: &[u8]) -> Result<TlvScan<'_>, DecodeError> {
    if memory.iter().all(|byte| *byte == 0x00) {
        return Ok(TlvScan {
            message: None,
            blank: true,
        });
    }
    let mut cursor = 0;
    let mut message = None;
    let mut unknown_tlv = false;
    let mut saw_terminator = false;
    let mut saw_lock_control = false;
    while cursor < memory.len() {
        let tag = memory[cursor];
        let tag_offset = cursor;
        cursor += 1;
        match tag {
            0x00 => continue, // NULL TLV
            0xfe => {
                saw_terminator = true;
                if memory[cursor..]
                    .iter()
                    .any(|byte| *byte != 0x00 && *byte != 0xff)
                {
                    unknown_tlv = true;
                }
                break;
            }
            _ => {
                let first = *memory.get(cursor).ok_or(DecodeError::InvalidTlv)?;
                cursor += 1;
                let length = if first == 0xff {
                    let bytes = memory
                        .get(cursor..cursor + 2)
                        .ok_or(DecodeError::InvalidTlv)?;
                    cursor += 2;
                    u16::from_be_bytes([bytes[0], bytes[1]]) as usize
                } else {
                    first as usize
                };
                let end = cursor
                    .checked_add(length)
                    .filter(|end| *end <= memory.len())
                    .ok_or(DecodeError::InvalidTlv)?;
                let value = &memory[cursor..end];
                match tag {
                    // NXP's canonical NTAG213 blank layout describes its
                    // dynamic lock bytes with this Lock Control TLV. NTAG215
                    // ships without it. Other control values remain foreign
                    // so arbitrary payloads cannot be mistaken for blank.
                    0x01 if length != 3 => return Err(DecodeError::InvalidTlv),
                    0x01 if tag_offset == 0 && value == [0xa0, 0x0c, 0x34] && !saw_lock_control => {
                        saw_lock_control = true;
                    }
                    0x01 => unknown_tlv = true,
                    // A Memory Control TLV is valid Type 2 data, but is not
                    // part of the NTAG213/215 blank image we authorize writes on.
                    0x02 if length != 3 => return Err(DecodeError::InvalidTlv),
                    0x02 => unknown_tlv = true,
                    0x03 => {
                        if message.is_some() {
                            unknown_tlv = true;
                        } else {
                            message = Some(value);
                        }
                    }
                    // Unknown and proprietary TLVs are always foreign data;
                    // never let them turn a raw tag into a writable blank.
                    _ => unknown_tlv = true,
                }
                cursor = end;
            }
        }
    }
    let empty_ndef = message.is_some_and(|ndef| ndef.is_empty());
    let message = message.filter(|ndef| !ndef.is_empty());
    let blank = !unknown_tlv && empty_ndef && saw_terminator && message.is_none();
    Ok(TlvScan { message, blank })
}

fn find_filaman_payload(message: &[u8]) -> Result<Option<&[u8]>, DecodeError> {
    if message.len() > MAX_USER_MEMORY {
        return Err(DecodeError::TooLarge);
    }
    let mut cursor = 0;
    let mut first_record = true;
    let mut matched_payload = None;
    let mut ended = false;
    while cursor < message.len() {
        let header = *message.get(cursor).ok_or(DecodeError::InvalidNdef)?;
        cursor += 1;
        let mb = header & 0x80 != 0;
        let me = header & 0x40 != 0;
        let chunked = header & 0x20 != 0;
        let short = header & 0x10 != 0;
        let has_id = header & 0x08 != 0;
        let tnf = header & 0x07;
        if chunked {
            return Err(DecodeError::ChunkedRecord);
        }
        if mb != first_record {
            return Err(DecodeError::InvalidNdef);
        }
        first_record = false;
        let type_len = *message.get(cursor).ok_or(DecodeError::InvalidNdef)? as usize;
        cursor += 1;
        let payload_len = if short {
            let len = *message.get(cursor).ok_or(DecodeError::InvalidNdef)? as usize;
            cursor += 1;
            len
        } else {
            let bytes = message
                .get(cursor..cursor + 4)
                .ok_or(DecodeError::InvalidNdef)?;
            cursor += 4;
            let len = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
            if len > MAX_JSON_PAYLOAD {
                return Err(DecodeError::TooLarge);
            }
            len
        };
        let id_len = if has_id {
            let len = *message.get(cursor).ok_or(DecodeError::InvalidNdef)? as usize;
            cursor += 1;
            len
        } else {
            0
        };
        let type_start = cursor;
        let payload_start = type_start
            .checked_add(type_len)
            .and_then(|v| v.checked_add(id_len))
            .ok_or(DecodeError::InvalidNdef)?;
        let record_end = payload_start
            .checked_add(payload_len)
            .filter(|end| *end <= message.len())
            .ok_or(DecodeError::InvalidNdef)?;
        let record_type = &message[type_start..type_start + type_len];
        let payload = &message[payload_start..record_end];
        if tnf == 0x02 && record_type == MIME_TYPE && matched_payload.is_none() {
            matched_payload = Some(payload);
        }
        cursor = record_end;
        if me {
            if cursor != message.len() {
                return Err(DecodeError::InvalidNdef);
            }
            ended = true;
            break;
        }
    }
    if !ended {
        return Err(DecodeError::InvalidNdef);
    }
    Ok(matched_payload)
}

fn decode_json(payload: &[u8]) -> ReadResult {
    if payload.len() > MAX_JSON_PAYLOAD {
        return ReadResult::Malformed(DecodeError::TooLarge);
    }
    let value: Value = match serde_json::from_slice(payload) {
        Ok(value) => value,
        Err(_) => return ReadResult::Malformed(DecodeError::InvalidJson),
    };
    let Some(object) = value.as_object() else {
        return ReadResult::Foreign;
    };
    let spool_id = match optional_identifier(object, "spool_id") {
        Ok(value) => value,
        Err(error) => return ReadResult::Malformed(error),
    };
    let sm_id = match optional_identifier(object, "sm_id") {
        Ok(value) => value,
        Err(error) => return ReadResult::Malformed(error),
    };
    let location_id = match optional_identifier(object, "location_id") {
        Ok(value) => value,
        Err(error) => return ReadResult::Malformed(error),
    };
    if spool_id.is_some() || sm_id.is_some() || location_id.is_some() {
        return ReadResult::Found(FilamanTag {
            spool_id,
            sm_id,
            location_id,
        });
    }
    ReadResult::Foreign
}

fn optional_identifier(
    object: &Map<String, Value>,
    key: &str,
) -> Result<Option<String>, DecodeError> {
    match object.get(key) {
        Some(value) => json_identifier(value)
            .map(Some)
            .ok_or(DecodeError::InvalidSpoolId),
        None => Ok(None),
    }
}

fn json_identifier(value: &Value) -> Option<String> {
    match value {
        Value::String(value)
            if !value.trim().is_empty()
                && value.len() <= MAX_IDENTIFIER_LENGTH
                && !value.chars().any(char::is_control) =>
        {
            Some(value.clone())
        }
        Value::Number(number) => canonical_number(number),
        _ => None,
    }
}

fn canonical_number(number: &Number) -> Option<String> {
    if number.is_i64() || number.is_u64() {
        Some(number.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrap(payload: &[u8], short: bool) -> Vec<u8> {
        let mut ndef = Vec::new();
        ndef.push(if short { 0xd2 } else { 0xc2 });
        ndef.push(MIME_TYPE.len() as u8);
        if short {
            ndef.push(payload.len() as u8);
        } else {
            ndef.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        }
        ndef.extend_from_slice(MIME_TYPE);
        ndef.extend_from_slice(payload);
        let mut memory = vec![0x03];
        if ndef.len() < 0xff {
            memory.push(ndef.len() as u8);
        } else {
            memory.push(0xff);
            memory.extend_from_slice(&(ndef.len() as u16).to_be_bytes());
        }
        memory.extend_from_slice(&ndef);
        memory.push(0xfe);
        memory
    }

    #[test]
    fn round_trips_minimal_string_spool_id() {
        let memory = encode_spool("spool-42", 144).unwrap();
        assert_eq!(
            decode_user_memory(&memory),
            ReadResult::Found(FilamanTag {
                spool_id: Some("spool-42".into()),
                sm_id: None,
                location_id: None
            })
        );
    }

    #[test]
    fn location_is_a_positive_string_only() {
        let bytes = encode_location("18446744073709551615", 144).unwrap();
        assert_eq!(decode_user_memory(&bytes), ReadResult::Found(FilamanTag {
            spool_id: None, sm_id: None, location_id: Some("18446744073709551615".into()),
        }));
        assert!(bytes.windows(b"\"location_id\"".len()).any(|w| w == b"\"location_id\""));
        for id in ["", "0", "-1", "+1", "abc", "18446744073709551616"] {
            assert_eq!(encode_location(id, 144), Err(EncodeError::InvalidLocationId));
        }
        assert_eq!(encode_location("1", 1), Err(EncodeError::CapacityTooSmall));
    }

    #[test]
    fn decodes_numeric_or_string_ids_and_optional_fields() {
        assert_eq!(
            decode_user_memory(&wrap(
                br#"{"spool_id":123,"sm_id":"s-1","location_id":9}"#,
                true
            )),
            ReadResult::Found(FilamanTag {
                spool_id: Some("123".into()),
                sm_id: Some("s-1".into()),
                location_id: Some("9".into())
            })
        );
        assert_eq!(
            decode_user_memory(&wrap(br#"{"spool_id":"abc"}"#, true)),
            ReadResult::Found(FilamanTag {
                spool_id: Some("abc".into()),
                sm_id: None,
                location_id: None
            })
        );
    }

    #[test]
    fn classifies_blank_foreign_and_malformed() {
        assert_eq!(decode_user_memory(&[0x00, 0x00, 0x00]), ReadResult::Blank);
        assert_eq!(
            decode_user_memory(&[0xff, 0xff]),
            ReadResult::Malformed(DecodeError::InvalidTlv)
        );
        assert_eq!(
            decode_user_memory(&[0x03, 0x00, 0xfe, 0x00]),
            ReadResult::Blank
        );
        assert_eq!(
            decode_user_memory(&[0x01, 0x03, 0xa0, 0x0c, 0x34, 0x03, 0x00, 0xfe, 0x00]),
            ReadResult::Blank
        );
        assert_eq!(
            decode_user_memory(&[0x00, 0x01, 0x03, 0xa0, 0x0c, 0x34, 0x03, 0x00, 0xfe]),
            ReadResult::Foreign
        );
        assert_eq!(
            decode_user_memory(&[0x01, 0x03, 0x00, 0x10, 0x10, 0x03, 0x00, 0xfe]),
            ReadResult::Foreign
        );
        assert_eq!(decode_user_memory(&[0xfe]), ReadResult::Foreign);
        assert_eq!(
            decode_user_memory(&[0x01, 0x03, 0xa0, 0x0c, 0x34, 0xfe]),
            ReadResult::Foreign
        );
        assert_eq!(
            decode_user_memory(&wrap(br#"{"other":1}"#, true)),
            ReadResult::Foreign
        );
        assert_eq!(
            decode_user_memory(&wrap(b"{bad", true)),
            ReadResult::Malformed(DecodeError::InvalidJson)
        );
        assert_eq!(
            decode_user_memory(&wrap(br#"{"spool_id":[],"location_id":1}"#, true)),
            ReadResult::Malformed(DecodeError::InvalidSpoolId)
        );
        assert_eq!(
            decode_user_memory(&[0x03, 0x20, 0xd2]),
            ReadResult::Malformed(DecodeError::InvalidTlv)
        );
        // Unknown/proprietary TLVs and arbitrary non-NDEF bytes are never a
        // writable blank, even when followed by a terminator.
        assert_eq!(
            decode_user_memory(&[0xfd, 0x01, 0xaa, 0xfe]),
            ReadResult::Foreign
        );
        assert_eq!(decode_user_memory(&[0x99, 0x01, 0x00]), ReadResult::Foreign);
        assert_eq!(
            decode_user_memory(&[0xfd, 0x00, 0x03, 0x00, 0xfe]),
            ReadResult::Foreign
        );
    }

    #[test]
    fn location_only_identifiers_are_recognized() {
        assert_eq!(
            decode_user_memory(&wrap(br#"{"location_id":12}"#, true)),
            ReadResult::Found(FilamanTag {
                spool_id: None,
                sm_id: None,
                location_id: Some("12".into())
            })
        );
    }

    #[test]
    fn foreign_ndef_content_is_never_blank() {
        // A well-formed one-record NDEF message with an unrelated MIME type.
        let payload = br#"{"x":1}"#;
        let foreign_type = b"application/vnd.example";
        let mut ndef = vec![0xd2, foreign_type.len() as u8, payload.len() as u8];
        ndef.extend_from_slice(foreign_type);
        ndef.extend_from_slice(payload);
        let mut memory = vec![0x03, ndef.len() as u8];
        memory.extend_from_slice(&ndef);
        memory.push(0xfe);
        assert_eq!(decode_user_memory(&memory), ReadResult::Foreign);
    }

    #[test]
    fn supports_short_and_extended_ndef_and_tlv_lengths() {
        let short = encode_spool("x", 144).unwrap();
        assert_eq!(short[0], 0x03);
        let long_id = "x".repeat(260);
        let encoded = encode_spool(&long_id, 1024).unwrap();
        assert_eq!(encoded[1], 0xff); // Extended Type 2 TLV length
        assert_eq!(encoded[4], 0xc2); // NDEF record uses four-byte payload length
        assert!(matches!(decode_user_memory(&encoded), ReadResult::Found(_)));
        let long_json = alloc::format!("{{\"spool_id\":\"{}\"}}", "x".repeat(230));
        let extended = wrap(long_json.as_bytes(), false);
        assert_eq!(extended[0], 0x03);
        assert_eq!(extended[1], 0xff);
        assert!(matches!(
            decode_user_memory(&extended),
            ReadResult::Found(_)
        ));
    }

    #[test]
    fn refuses_insufficient_capacity_and_does_not_mutate_output() {
        assert_eq!(encode_spool("x", 1), Err(EncodeError::CapacityTooSmall));
        assert!(matches!(
            decode_user_memory(&vec![0; MAX_USER_MEMORY + 1]),
            ReadResult::Malformed(DecodeError::TooLarge)
        ));
    }
}
