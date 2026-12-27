use alloc::{string::ToString, vec::Vec};

use filascan_formats::filaman::{ReadResult, decode_user_memory, encode_location, encode_spool};

pub const USER_START_PAGE: u8 = 4;
pub const MAX_USER_MEMORY: usize = 888;
/// Covers even a 20-digit spool ID, lock TLV and final page padding.
pub const STICKER_WINDOW: usize = 64;

#[derive(Clone, Copy, PartialEq)]
pub enum ScanMode {
    Display,
    Prepare,
    Check(usize),
}

impl ScanMode {
    pub fn limit(self, capacity: usize) -> usize {
        match self {
            Self::Check(end) => end.min(capacity),
            _ => capacity,
        }
    }

    /// Never classify an incomplete NDEF message as blank. Continue reading
    /// longer FilaMan records, including legacy location references.
    pub fn complete(self, memory: &[u8]) -> bool {
        if matches!(self, Self::Check(_)) { return false; }
        if self == Self::Display && has_spool_preview(memory) { return true; }
        let record = &memory[reserved_prefix_len(memory)..];
        // A single non-MIME record (e.g. URI or text) cannot carry FilaMan JSON.
        // A multi-record message may still contain a later FilaMan record.
        let header = match record {
            [3, 0xff, _, _, header, ..] | [3, 1..=254, header, ..] => Some(*header),
            _ => None,
        };
        if header.is_some_and(|h| h & 0xc0 == 0xc0 && h & 7 != 2) { return true; }
        if let [3, len @ 1..=254, ..] = record {
            if record.get(2 + *len as usize) == Some(&0xfe) {
                return memory.len() >= STICKER_WINDOW
                    || matches!(decode_user_memory(memory), ReadResult::Foreign);
            }
        }
        if memory.len() < STICKER_WINDOW { return false; }
        // Interrupted FilaScan writes invalidate the header before writing
        // the body. Recovery must see the same window as the original scan.
        if record.starts_with(&[3, 0]) || (record.starts_with(&[0; 4])
            && record.iter().copied().find(|&b| b != 0) != Some(3)) {
            return true;
        }
        !matches!(decode_user_memory(memory),
            ReadResult::Malformed(filascan_formats::filaman::DecodeError::InvalidTlv))
    }
}


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NtagModel {
    Ntag213,
    Ntag215,
    Ntag216,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentState {
    Blank,
    Filaman,
    Foreign,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Type2Capacity {
    pub model: NtagModel,
    pub bytes: usize,
    pub writable: bool,
}

/// Accept only NXP GET_VERSION responses for NTAG213/215/216. Other Type 2
/// tags can still be displayed as unsupported but are never written.
pub fn identify_ntag(version: &[u8]) -> Option<NtagModel> {
    if version.len() != 8 || version[..6] != [0x00, 0x04, 0x04, 0x02, 0x01, 0x00] || version[7] != 0x03 {
        return None;
    }
    match version[6] {
        0x0f => Some(NtagModel::Ntag213),
        0x11 => Some(NtagModel::Ntag215),
        0x13 => Some(NtagModel::Ntag216),
        _ => None,
    }
}

impl NtagModel {
    // NXP NTAG213/215/216 datasheet sections 8.5.3 and 8.5.7.
    pub fn dynamic_lock_page(self) -> u8 {
        match self {
            Self::Ntag213 => 0x28,
            Self::Ntag215 => 0x82,
            Self::Ntag216 => 0xe2,
        }
    }
}

pub fn unlocked_for_write(static_locks: &[u8], lock_and_config: &[u8]) -> bool {
    write_block_reason(static_locks, lock_and_config).is_none()
}

pub fn write_block_reason(static_locks: &[u8], config: &[u8]) -> Option<&'static str> {
    if static_locks != [0, 0] {
        Some("NTAG static lock bits set")
    } else if config.len() < 8 || config[3] != 0xbd {
        Some("NTAG lock configuration not recognized")
    } else if config[..3] != [0, 0, 0] {
        Some("NTAG dynamic lock bits set")
    } else if config[7] != 0xff {
        Some("NTAG password protection configured")
    } else {
        None
    }
}

/// Decode the Type 2 Capability Container from page 3 (E1, mapping version,
/// capacity units, access conditions).
pub fn decode_capacity(model: NtagModel, page3: &[u8; 4]) -> Option<Type2Capacity> {
    if page3[0] != 0xe1 || page3[1] >> 4 != 1 || page3[2] == 0 {
        return None;
    }
    let bytes = page3[2] as usize * 8;
    let model_capacity = match model {
        NtagModel::Ntag213 => 144,
        NtagModel::Ntag215 => 504,
        NtagModel::Ntag216 => 888,
    };
    if bytes > model_capacity || bytes > MAX_USER_MEMORY || bytes % 4 != 0 {
        return None;
    }
    // CC byte 3 has read access in the high nibble and write access in the
    // low nibble. Only unrestricted read/write is supported for writing.
    Some(Type2Capacity {
        model,
        bytes,
        writable: page3[3] == 0,
    })
}

pub fn content_state(memory: &[u8]) -> ContentState {
    match filascan_formats::filaman::decode_user_memory(memory) {
        filascan_formats::filaman::ReadResult::Blank => ContentState::Blank,
        filascan_formats::filaman::ReadResult::Found(_) => ContentState::Filaman,
        filascan_formats::filaman::ReadResult::Foreign
        | filascan_formats::filaman::ReadResult::Malformed(_) => ContentState::Foreign,
    }
}

pub fn reserved_prefix_len(memory: &[u8]) -> usize {
    const NTAG213_LOCK_CONTROL_TLV: [u8; 5] = [0x01, 0x03, 0xa0, 0x0c, 0x34];
    if memory.starts_with(&NTAG213_LOCK_CONTROL_TLV) { NTAG213_LOCK_CONTROL_TLV.len() } else { 0 }
}

pub fn write_eligible(memory: &[u8]) -> bool {
    content_state(memory) == ContentState::Blank
}

pub struct SpoolWritePreview {
    pub replacement: Vec<u8>,
    pub already_written: bool,
    pub recovery_blank: Option<Vec<u8>>,
}

#[derive(Debug)]
pub enum PreviewError {
    DoesNotFit,
    Ineligible,
}

/// Preview a blank tag, a completed write awaiting binding, or an exact
/// intermediate image from the same previously confirmed tag.
pub fn preview_spool_write(
    memory: &[u8], capacity: usize, writable: bool, spool_id: u64, retry_blank: Option<&[u8]>,
) -> Result<SpoolWritePreview, PreviewError> {
    let prefix = reserved_prefix_len(memory);
    if spool_id == 0 { return Err(PreviewError::Ineligible); }
    let replacement = encode_spool(&spool_id.to_string(), capacity.saturating_sub(prefix))
        .map_err(|_| PreviewError::DoesNotFit)?;
    preview_write(memory, capacity, writable, replacement, retry_blank)
}

pub fn preview_location_write(
    memory: &[u8], capacity: usize, writable: bool, location_id: u64, retry_blank: Option<&[u8]>,
) -> Result<SpoolWritePreview, PreviewError> {
    if location_id == 0 { return Err(PreviewError::Ineligible); }
    let prefix = reserved_prefix_len(memory);
    let replacement = encode_location(&location_id.to_string(), capacity.saturating_sub(prefix))
        .map_err(|_| PreviewError::DoesNotFit)?;
    preview_write(memory, capacity, writable, replacement, retry_blank)
}

fn preview_write(
    memory: &[u8], capacity: usize, writable: bool, replacement: Vec<u8>, retry_blank: Option<&[u8]>,
) -> Result<SpoolWritePreview, PreviewError> {
    if memory.len() < capacity.min(STICKER_WINDOW) || memory.len() > capacity {
        return Err(PreviewError::Ineligible);
    }
    let prefix = reserved_prefix_len(memory);
    let record = decode_user_memory(memory);
    let already_written = matches!(&record, ReadResult::Found(_))
        && memory[prefix..].strip_prefix(replacement.as_slice())
            .is_some_and(|tail| tail.iter().all(|byte| matches!(*byte, 0x00 | 0xff)));
    let blank = matches!(record, ReadResult::Blank);
    let recovery_blank = retry_blank
        .filter(|previous| !blank && !already_written && writable
            && interrupted_write_image(previous, memory, &replacement).is_some())
        .map(<[u8]>::to_vec);
    if already_written || writable && (blank || recovery_blank.is_some()) {
        Ok(SpoolWritePreview { replacement, already_written, recovery_blank })
    } else {
        Err(PreviewError::Ineligible)
    }
}

/// Display only. A shorter preview cannot authorize a write.
pub fn has_spool_preview(memory: &[u8]) -> bool {
    let record = &memory[reserved_prefix_len(memory)..];
    matches!(record, [3, len, ..] if record.get(2 + *len as usize) == Some(&0xfe))
        && reusable_spool(memory).is_some()
}

/// Only an exact, single FilaScan spool record with unused trailing bytes may be reused.
pub fn reusable_spool(memory: &[u8]) -> Option<u64> {
    let ReadResult::Found(tag) = decode_user_memory(memory) else { return None };
    let id = tag.spool_id?.parse::<u64>().ok().filter(|id| *id != 0)?;
    let encoded = encode_spool(&id.to_string(), memory.len()).ok()?;
    let tail = memory[reserved_prefix_len(memory)..].strip_prefix(encoded.as_slice())?;
    tail.iter().all(|b| matches!(*b, 0 | 0xff)).then_some(id)
}

/// Only our canonical single location record may be cleared, never legacy or mixed records.
pub fn clearable_location(memory: &[u8]) -> Option<u64> {
    let ReadResult::Found(tag) = decode_user_memory(memory) else { return None };
    let id = tag.location_id?.parse::<u64>().ok().filter(|id| *id != 0)?;
    let encoded = encode_location(&id.to_string(), memory.len()).ok()?;
    let tail = memory[reserved_prefix_len(memory)..].strip_prefix(encoded.as_slice())?;
    tail.iter().all(|b| matches!(*b, 0 | 0xff)).then_some(id)
}

/// Keep the ordinary blank-only path separate. The original snapshot is retained
/// for same-UID recovery if RF contact is lost between page writes.
pub fn reuse_preview(original: &[u8], current: &[u8], source: u64, target: u64) -> Option<SpoolWritePreview> {
    if source == target || target == 0 || reusable_spool(original)? != source { return None; }
    let prefix = reserved_prefix_len(original);
    let mut replacement = encode_spool(&target.to_string(), original.len() - prefix).ok()?;
    let old_len = encode_spool(&source.to_string(), original.len() - prefix).ok()?.len();
    replacement.resize(old_len.max(replacement.len()), 0);
    let image = reuse_image(original, current, source, &replacement)?;
    Some(SpoolWritePreview {
        replacement, already_written: current == image, recovery_blank: Some(original.to_vec()),
    })
}

/// Clear the old record and retain only an empty NDEF TLV and the lock-control prefix.
pub fn clear_preview(original: &[u8], current: &[u8], source: u64) -> Option<SpoolWritePreview> {
    if reusable_spool(original)? != source { return None; }
    empty_preview(original, current, source, encode_spool(&source.to_string(), original.len()).ok()?.len())
}

pub fn clear_location_preview(original: &[u8], current: &[u8], source: u64) -> Option<SpoolWritePreview> {
    if clearable_location(original)? != source { return None; }
    empty_preview(original, current, source, encode_location(&source.to_string(), original.len()).ok()?.len())
}

fn empty_preview(original: &[u8], current: &[u8], source: u64, len: usize) -> Option<SpoolWritePreview> {
    let mut replacement = alloc::vec![0; len];
    replacement[..3].copy_from_slice(&[3, 0, 0xfe]);
    let image = reuse_image(original, current, source, &replacement)?;
    Some(SpoolWritePreview {
        replacement, already_written: current == image, recovery_blank: Some(original.to_vec()),
    })
}

pub fn reuse_image(original: &[u8], current: &[u8], source: u64, replacement: &[u8]) -> Option<Vec<u8>> {
    if current.len() != original.len() { return None; }
    let location = clearable_location(original) == Some(source);
    if location {
        if !replacement.starts_with(&[3, 0, 0xfe]) { return None; }
    } else if reusable_spool(original)? != source { return None; }
    let prefix = reserved_prefix_len(original);
    let mut image = original.to_vec();
    image.get_mut(prefix..prefix + replacement.len())?.copy_from_slice(replacement);
    if replacement.starts_with(&[3, 0, 0xfe]) {
        let encoder = if location { encode_location } else { encode_spool };
        let old_len = encoder(&source.to_string(), original.len()).ok()?.len();
        if replacement.len() != old_len || replacement[3..].iter().any(|b| *b != 0) || !write_eligible(&image) {
            return None;
        }
    } else if reusable_spool(&image)? == source { return None; }
    if current == original || current == image { return Some(image); }
    recover_pages(original, current, replacement, image)
}

/// Build a write image covering the inspected window. Only blank tags are writable; the
/// hardware layer will not overwrite a bound or foreign NDEF record.
pub fn prepare_write(expected: &[u8], replacement: &[u8], capacity: usize) -> Option<Vec<u8>> {
    if expected.len() != capacity || replacement.is_empty() {
        return None;
    }
    if !write_eligible(expected) {
        return None;
    }
    let prefix_len = reserved_prefix_len(expected);
    if replacement.len() > capacity.saturating_sub(prefix_len) {
        return None;
    }
    match filascan_formats::filaman::decode_user_memory(replacement) {
        filascan_formats::filaman::ReadResult::Found(tag)
            if tag.sm_id.is_none() && match (tag.spool_id.as_deref(), tag.location_id.as_deref()) {
                (Some(id), None) | (None, Some(id)) => id.bytes().all(|b| b.is_ascii_digit())
                    && id.parse::<u64>().ok().is_some_and(|id| id > 0),
                _ => false,
            } => {}
        _ => return None,
    }
    let mut image = expected.to_vec();
    image[prefix_len..prefix_len + replacement.len()].copy_from_slice(replacement);
    Some(image)
}


/// Page containing the NDEF TLV length, with that length invalidated.
pub(crate) fn invalidated_header(image: &[u8], prefix_len: usize) -> Option<(usize, [u8; 4])> {
    let offset = prefix_len / 4 * 4;
    let page: [u8; 4] = image.get(offset..offset + 4)?.try_into().ok()?;
    let replacement = if prefix_len == 0 {
        [0; 4]
    } else {
        let mut page = page;
        *page.get_mut(prefix_len % 4 + 1)? = 0;
        page
    };
    Some((offset, replacement))
}

pub struct WritePages<'a> {
    pub header_page: u8,
    pub invalidated: [u8; 4],
    pub committed: &'a [u8; 4],
    pub(crate) written: &'a [u8],
}

impl<'a> WritePages<'a> {
    /// NTAG READ returns four pages. Compare only the pages actually written.
    pub fn readback(&self) -> impl Iterator<Item = (u8, &'a [u8])> {
        let start = self.header_page;
        self.written.chunks(16).enumerate().map(move |(i, bytes)| (start + 4 * i as u8, bytes))
    }

    pub fn body(&self) -> impl Iterator<Item = (u8, &'a [u8; 4])> {
        let start = self.header_page + 1;
        self.written[4..].as_chunks::<4>().0.iter().enumerate().map(move |(offset, data)| (start + offset as u8, data))
    }
}

pub fn write_end(image: &[u8], replacement_len: usize) -> Option<usize> {
    let end = reserved_prefix_len(image).checked_add(replacement_len)?.div_ceil(4).checked_mul(4)?;
    (replacement_len > 0 && end <= image.len()).then_some(end)
}

pub fn write_pages(image: &[u8], replacement_len: usize) -> Option<WritePages<'_>> {
    if image.is_empty() || image.len() % 4 != 0 || image.len() > MAX_USER_MEMORY {
        return None;
    }
    let prefix = reserved_prefix_len(image);
    let (offset, invalidated) = invalidated_header(image, prefix)?;
    let end = write_end(image, replacement_len)?;
    let committed = image.get(offset..offset + 4)?.try_into().ok()?;
    let written = image.get(offset..end)?;
    Some(WritePages { header_page: USER_START_PAGE + (offset / 4) as u8, invalidated, committed, written })
}

/// Reconstruct the intermediate images this writer itself could have left.
pub fn interrupted_write_image(blank: &[u8], current: &[u8], replacement: &[u8]) -> Option<Vec<u8>> {
    let image = prepare_write(blank, replacement, current.len())?;
    recover_pages(blank, current, replacement, image)
}

fn recover_pages(blank: &[u8], current: &[u8], replacement: &[u8], image: Vec<u8>) -> Option<Vec<u8>> {
    let prefix_len = reserved_prefix_len(blank);
    let (offset, header) = invalidated_header(&image, prefix_len)?;
    let end = (prefix_len + replacement.len()).div_ceil(4) * 4;
    if end > current.len() {
        return None;
    }
    let mut partial = blank.to_vec();
    partial[offset..offset + 4].copy_from_slice(&header);
    for page in (offset + 4..end).step_by(4) {
        if current == partial {
            return Some(image);
        }
        partial[page..page + 4].copy_from_slice(&image[page..page + 4]);
    }
    (current == partial).then_some(image)
}


#[cfg(test)]
mod tests {
    use super::*;
    use filascan_formats::filaman::encode_spool;

    #[test]
    fn location_writes_are_blank_only_and_recover_exact_pages() {
        for prefix in [0, 5] {
            let mut blank = [0; 144];
            if prefix == 5 { blank[..8].copy_from_slice(&[1, 3, 0xa0, 0x0c, 0x34, 3, 0, 0xfe]); }
            assert!(preview_location_write(&blank[..48], 144, true, 12, None).is_err());
            assert!(preview_location_write(&blank, 144, false, 12, None).is_err());
            assert!(preview_location_write(&blank, 144, true, 0, None).is_err());
            let preview = preview_location_write(&blank, 144, true, 12, None).unwrap();
            let image = prepare_write(&blank, &preview.replacement, 144).unwrap();
            assert!(preview_location_write(&image, 144, true, 12, None).unwrap().already_written);
            assert!(preview_location_write(&image, 144, true, 13, None).is_err());
            assert!(preview_spool_write(&image, 144, true, 12, None).is_err());
            assert!(reusable_spool(&image).is_none());
            assert!(reuse_preview(&image, &image, 12, 13).is_none());
            let pages = write_pages(&image, preview.replacement.len()).unwrap();
            let start = usize::from(pages.header_page - USER_START_PAGE) * 4;
            let mut partial = blank;
            partial[start..start+4].copy_from_slice(&pages.invalidated);
            partial[start+4..start+8].copy_from_slice(&image[start+4..start+8]);
            assert!(preview_location_write(&partial, 144, true, 12, Some(&blank)).unwrap().recovery_blank.is_some());
            partial[140] = 9;
            assert!(preview_location_write(&partial, 144, true, 12, Some(&blank)).is_err());
        }
    }

    #[test]
    fn short_scan_stops_at_the_window_or_a_complete_foreign_record() {
        let mut bytes = [0; 872];
        for n in [16, 32, 48] { assert!(!ScanMode::Prepare.complete(&bytes[..n])); }
        bytes[64] = 0x42;
        assert!(ScanMode::Prepare.complete(&bytes[..64]));
        assert!(write_eligible(&bytes[..64]));
        bytes[63] = 1;
        assert!(!write_eligible(&bytes[..64]));
        let foreign = [3, 5, 0xd1, 1, 1, b'U', 0, 0xfe];
        assert!(ScanMode::Prepare.complete(&foreign));
        assert!(!write_eligible(&foreign));
        assert!(ScanMode::Prepare.complete(&[3, 90, 0xd1, 1, 86, b'U']));
        assert!(!ScanMode::Prepare.complete(&[3, 90, 0x91, 1, 1, b'U']));
        let long = encode_spool(&"9".repeat(90), 872).unwrap();
        assert!(!ScanMode::Display.complete(&long[..64]));
        assert!(ScanMode::Display.complete(&long));
        assert!(!ScanMode::Check(64).complete(&foreign));
        assert_eq!(ScanMode::Check(40).limit(872), 40);
    }

    #[test]
    fn readback_covers_only_written_pages_including_padding() {
        for prefix in [0, 5] {
            for id in ["66", "18446744073709551615"] {
                let mut blank = [0; STICKER_WINDOW];
                if prefix == 5 { blank[..8].copy_from_slice(&[1, 3, 0xa0, 0x0c, 0x34, 3, 0, 0xfe]); }
                let record = encode_spool(id, 872).unwrap();
                let image = prepare_write(&blank, &record, blank.len()).unwrap();
                let end = (prefix + record.len()).div_ceil(4) * 4;
                assert_eq!(write_end(&image, record.len()), Some(end));
                assert_eq!(write_end(&image[..end-1], record.len()), None);
                let pages = write_pages(&image, record.len()).unwrap();
                let mut at = prefix / 4 * 4;
                if id == "66" { assert_eq!(pages.readback().count(), 3); }
                for (page, expected) in pages.readback() {
                    assert_eq!(usize::from(page - USER_START_PAGE) * 4, at);
                    assert_eq!(expected, &image[at..at + expected.len()]);
                    at += expected.len();
                }
                assert_eq!(at, end);
                let preview = clear_preview(&image, &image, id.parse().unwrap()).unwrap();
                assert_eq!(write_end(&image, preview.replacement.len()), Some(end));
            }
        }
    }

    #[test]
    fn fast_display_needs_a_complete_canonical_record_and_clear_checks_supplied_bytes() {
        for prefix in [false, true] {
            for id in ["66", "18446744073709551615"] {
                let mut blank = [0; 872];
                if prefix { blank[..8].copy_from_slice(&[1, 3, 0xa0, 0x0c, 0x34, 3, 0, 0xfe]); }
                assert!(!has_spool_preview(&blank[..48]));
                let record = encode_spool(id, 872).unwrap();
                let mut image = prepare_write(&blank, &record, 872).unwrap();
                let end = reserved_prefix_len(&image) + record.len();
                for n in 0..end { assert!(!has_spool_preview(&image[..n])); }
                let bytes = end.div_ceil(16) * 16;
                assert!(has_spool_preview(&image[..bytes]));
                if id == "66" { assert_eq!(bytes, 48); }
                image[800] = 9;
                assert!(clear_preview(&image, &image, id.parse().unwrap()).is_none());
                image[end - 1] = 0;
                assert!(!has_spool_preview(&image[..bytes]));
            }
        }
        assert!(!has_spool_preview(&encode_spool("not-an-id", 144).unwrap()));
    }

    #[test]
    fn clear_location_requires_exact_location_and_preserves_lock_control() {
        let mut blank = [0; 64];
        blank[..8].copy_from_slice(&[1, 3, 0xa0, 0x0c, 0x34, 3, 0, 0xfe]);
        let old = prepare_write(&blank, &encode_location("3", 64).unwrap(), 64).unwrap();
        let spool = encode_spool("3", 64).unwrap();
        assert!(clear_preview(&old, &old, 3).is_none());
        assert!(clear_location_preview(&old, &old, 4).is_none());
        assert!(clear_location_preview(&spool, &spool, 3).is_none());
        assert!(reuse_image(&old, &old, 3, &spool).is_none());
        let preview = clear_location_preview(&old, &old, 3).unwrap();
        let empty = reuse_image(&old, &old, 3, &preview.replacement).unwrap();
        assert_eq!(empty.as_slice(), blank);
        assert!(clear_location_preview(&old, &empty, 3).unwrap().already_written);
        let mut changed = old.clone();
        changed[63] = 9;
        assert!(clear_location_preview(&changed, &changed, 3).is_none());
    }

    #[test]
    fn clear_only_the_confirmed_record_and_preserve_lock_control() {
        for prefix in [false, true] {
            let mut blank = [0; 144];
            if prefix { blank[..8].copy_from_slice(&[1, 3, 0xa0, 0x0c, 0x34, 3, 0, 0xfe]); }
            let old = prepare_write(&blank, &encode_spool("66", 144).unwrap(), 144).unwrap();
            assert!(clear_preview(&old, &old, 67).is_none());
            assert!(clear_preview(&blank, &blank, 66).is_none());
            let preview = clear_preview(&old, &old, 66).unwrap();
            let empty = reuse_image(&old, &old, 66, &preview.replacement).unwrap();
            let p = reserved_prefix_len(&old);
            assert_eq!(&empty[..p], &old[..p]);
            assert_eq!(&empty[p..p+3], &[3, 0, 0xfe]);
            assert!(empty[p+3..].iter().all(|b| *b == 0));
            assert!(write_eligible(&empty));
            assert!(clear_preview(&old, &empty, 66).unwrap().already_written);
            let mut changed = old.clone();
            changed[120] = 9;
            assert!(clear_preview(&old, &changed, 66).is_none());
            assert!(clear_preview(&changed, &changed, 66).is_none());
            let pages = write_pages(&empty, preview.replacement.len()).unwrap();
            let start = usize::from(pages.header_page - USER_START_PAGE) * 4;
            changed = old.clone();
            changed[start..start+4].copy_from_slice(&pages.invalidated);
            assert!(clear_preview(&old, &changed, 66).is_some());
        }
    }

    #[test]
    fn reuse_is_explicit_and_recovers_only_the_same_record() {
        for prefix in [false, true] {
            let mut blank = [0; 144];
            if prefix { blank[..8].copy_from_slice(&[1, 3, 0xa0, 0x0c, 0x34, 3, 0, 0xfe]); }
            let old = prepare_write(&blank, &encode_spool("12345", 144).unwrap(), 144).unwrap();
            assert!(preview_spool_write(&old, 144, true, 6, None).is_err());
            assert!(reuse_preview(&old, &old, 9, 6).is_none());
            let preview = reuse_preview(&old, &old, 12345, 6).unwrap();
            let final_image = reuse_image(&old, &old, 12345, &preview.replacement).unwrap();
            assert_eq!(reusable_spool(&final_image), Some(6));
            assert!(reuse_preview(&old, &final_image, 12345, 6).unwrap().already_written);
            let mut partial = old.clone();
            let pages = write_pages(&final_image, preview.replacement.len()).unwrap();
            let offset = usize::from(pages.header_page - USER_START_PAGE) * 4;
            partial[offset..offset+4].copy_from_slice(&pages.invalidated);
            assert!(reuse_preview(&old, &partial, 12345, 6).is_some());
            partial[140] = 77;
            assert!(reuse_preview(&old, &partial, 12345, 6).is_none());
            assert!(reusable_spool(&partial).is_none());
        }
    }

    #[test]
    fn rejects_capacity_beyond_the_identified_model() {
        assert!(decode_capacity(NtagModel::Ntag213, &[0xe1, 0x10, 0x3e, 0]).is_none());
        assert_eq!(decode_capacity(NtagModel::Ntag215, &[0xe1, 0x10, 0x3e, 0]).unwrap().bytes, 496);
        assert!(!decode_capacity(NtagModel::Ntag216, &[0xe1, 0x10, 0x6d, 0x0f]).unwrap().writable);
    }

    #[test]
    fn rejects_static_locks_dynamic_locks_and_password_protection() {
        let config = [0, 0, 0, 0xbd, 0, 0, 0, 0xff];
        assert!(unlocked_for_write(&[0, 0], &config));
        assert_eq!(write_block_reason(&[0, 0], &config[..4]), Some("NTAG lock configuration not recognized"));
        let mut unknown = config;
        unknown[3] = 0;
        assert!(!unlocked_for_write(&[0, 0], &unknown));
        assert!(!unlocked_for_write(&[0, 1], &config));
        let mut locked = config;
        locked[0] = 1;
        assert!(!unlocked_for_write(&[0, 0], &locked));
        let mut protected = config;
        protected[7] = 4;
        assert!(!unlocked_for_write(&[0, 0], &protected));
        assert!(!unlocked_for_write(&[0, 0], &config[..7]));
    }

    #[test]
    fn retries_only_the_partial_image_for_the_confirmed_write() {
        for prefix in [0, 5] {
            let mut blank = [0; 144];
            if prefix == 5 {
                blank[..8].copy_from_slice(&[0x01, 0x03, 0xa0, 0x0c, 0x34, 0x03, 0, 0xfe]);
            }
            let message = encode_spool("25", blank.len()).unwrap();
            let image = prepare_write(&blank, &message, blank.len()).unwrap();
            let (offset, header) = invalidated_header(&image, prefix).unwrap();
            let mut partial = blank;
            partial[offset..offset + 4].copy_from_slice(&header);
            partial[offset + 4..offset + 8].copy_from_slice(&image[offset + 4..offset + 8]);
            assert_eq!(interrupted_write_image(&blank, &partial, &message), Some(image.clone()));

            partial[60] = 0x55;
            assert!(interrupted_write_image(&blank, &partial, &message).is_none());
            assert!(interrupted_write_image(&blank, &image, &message).is_none());
        }
    }

    #[test]
    fn writes_only_positive_spool_references_and_preserves_ntag213_control_tlv() {
        let blank_prefix = [0x01, 0x03, 0xa0, 0x0c, 0x34, 0x03, 0x00, 0xfe];
        let mut blank = [0xff; 144];
        blank[..blank_prefix.len()].copy_from_slice(&blank_prefix);
        let message = encode_spool("123", blank.len()).unwrap();
        let image = prepare_write(&blank, &message, blank.len()).unwrap();
        let prefix = reserved_prefix_len(&blank);
        assert_eq!(&image[..prefix], &blank_prefix[..prefix]);
        assert_eq!(&image[prefix..prefix + message.len()], message);
        assert_eq!(&image[prefix + message.len()..], &blank[prefix + message.len()..]);
        assert!(prepare_write(&image, &message, image.len()).is_none());
        assert!(prepare_write(&blank, &encode_spool("0", blank.len()).unwrap(), blank.len()).is_none());
    }
}
