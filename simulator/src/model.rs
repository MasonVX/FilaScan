use filascan_formats::filaman::{ReadResult, decode_user_memory};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::type2::{self, PreviewError, SpoolWritePreview};

const NTAG_UID: [u8; 7] = [4, 0x21, 0x32, 0x43, 0x54, 0x65, 0x76];
const LOCKED_UID: [u8; 7] = [4, 0x76, 0x65, 0x54, 0x43, 0x32, 0x21];

#[derive(Clone, Copy, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Online,
    Sticker,
    Legacy,
    Basic,
    Checking,
    Offline,
    Nowifi,
    Denied,
}

impl Mode {
    pub fn offline(self) -> bool {
        matches!(self, Self::Offline | Self::Nowifi)
    }

    pub fn can_write(self) -> bool {
        matches!(self, Self::Online | Self::Sticker)
    }

    pub fn connected(self) -> bool {
        matches!(self, Self::Online | Self::Sticker | Self::Legacy | Self::Basic)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Fault {
    #[default]
    None,
    Interrupted,
    Swap,
    Readback,
    Binding,
}

#[derive(Clone, Copy, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Tag {
    #[default]
    None,
    Bambu,
    Prusament,
    Ntag,
    Locked,
    Location,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Spool {
    #[default]
    Bambu,
    Prusament,
    Created(u64),
}

impl Spool {
    pub const ALL: [Self; 2] = [Self::Bambu, Self::Prusament];

    pub fn id(self) -> u64 {
        match self {
            Self::Bambu => 42,
            Self::Prusament => 73,
            Self::Created(id) => id,
        }
    }

    pub fn by_id(id: u64) -> Option<Self> {
        Self::ALL.into_iter().find(|spool| spool.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Bambu => "Bambu Lab PLA Basic · Schwarz",
            Self::Prusament => "Prusament PLA · Galaxy Black",
            Self::Created(_) => "New spool",
        }
    }
}

impl Tag {
    pub(super) fn uid(self) -> Option<[u8; 7]> {
        match self {
            Self::Ntag => Some(NTAG_UID),
            Self::Location => Some([4, 1, 2, 3, 4, 5, 6]),
            Self::Locked => Some(LOCKED_UID),
            _ => None,
        }
    }
}

struct Candidate {
    uid: [u8; 7],
    original: Vec<u8>,
    preview: SpoolWritePreview,
}

#[derive(Clone, Copy, Debug)]
pub struct Message(pub &'static str, pub &'static str);

impl Message {
    pub fn text(self, german: bool) -> &'static str {
        if german { self.0 } else { self.1 }
    }
}

#[derive(Clone, Copy)]
pub enum MoveResult {
    ScanFirst,
    Unavailable,
    AlreadyHere,
    Moved(i32),
}

pub struct Model {
    pub write_result: Option<Message>,
    pub mode: Mode,
    pub tag: Tag,
    pub fault: Fault,
    pub update_started: Option<crate::Instant>,
    pub update_failure: bool,
    last_connected: Mode,
    target: Spool,
    bound: Option<Spool>,
    locations: BTreeMap<u64, (i32, bool)>,
    pub archived: Vec<u64>,
    pub created: BTreeMap<u64, crate::spool::FilamentSpool>,
    pub choice_page: usize,
    pub(super) pending_creation: Option<(crate::spool::FilamentSpool, i32)>,
    memory: Vec<u8>,
    shelf_memory: Vec<u8>,
    candidate: Option<Candidate>,
    retry_blank: Option<Vec<u8>>,
    pub web_request: bool,
    /// Removing a tag ends RF contact but keeps the last spool on screen.
    pub displayed_tag: Tag,
    pub clearing: bool,
    pub target_location: Option<i32>,
    pub move_result: Option<MoveResult>,
    pub move_armed: bool,
}

fn blank_ntag() -> Vec<u8> {
    let mut memory = vec![0; 144];
    memory[..8].copy_from_slice(&[0x01, 0x03, 0xa0, 0x0c, 0x34, 0x03, 0, 0xfe]);
    memory
}

impl Default for Model {
    fn default() -> Self {
        Self {
            mode: Mode::Online,
            write_result: None,
            tag: Tag::None,
            fault: Fault::None,
            update_started: None,
            update_failure: false,
            last_connected: Mode::Online,
            target: Spool::default(),
            bound: None,
            locations: [(42, (1, false)), (73, (2, false))].into_iter().collect(),
            archived: Vec::new(),
            created: BTreeMap::new(),
            choice_page: 0,
            pending_creation: None,
            memory: blank_ntag(),
            shelf_memory: type2::prepare_write(&blank_ntag(),
                &filascan_formats::filaman::encode_location("3", 144).unwrap(), 144).unwrap(),
            candidate: None,
            retry_blank: None,
            web_request: false,
            displayed_tag: Tag::None,
            clearing: false,
            target_location: None,
            move_result: None,
            move_armed: false,
        }
    }
}

impl Model {
    pub fn spool_by_id(&self, id: u64) -> Option<Spool> {
        Spool::by_id(id).or_else(|| self.created.contains_key(&id).then_some(Spool::Created(id)))
    }

    pub fn plugin_version(&self) -> Option<&'static str> {
        let mode = if self.mode.offline() { self.last_connected } else { self.mode };
        match mode {
            Mode::Online => Some("Demo"),
            Mode::Sticker => Some("Demo-NFC"),
            Mode::Legacy => Some("Demo-Legacy"),
            _ => None,
        }
    }

    pub fn set_mode(&mut self, mode: Mode) {
        if mode.connected() {
            self.last_connected = mode;
        }
        self.mode = mode;
    }

    pub fn cached_import(&self) -> bool {
        self.mode.offline() && self.last_connected == Mode::Online
    }

    pub fn written(&self) -> bool {
        self.written_spool().is_some()
    }

    fn written_spool(&self) -> Option<Spool> {
        let ReadResult::Found(tag) = decode_user_memory(&self.memory) else {
            return None;
        };
        let id = tag.spool_id?.parse().ok()?;
        Spool::by_id(id).or_else(|| self.created.contains_key(&id).then_some(Spool::Created(id)))
    }

    pub fn bound_spool(&self) -> Option<Spool> {
        self.bound
            .filter(|spool| self.written_spool() == Some(*spool))
    }

    pub fn written_location(&self) -> Option<i32> {
        let ReadResult::Found(tag) = decode_user_memory(&self.memory) else { return None };
        tag.location_id?.parse().ok()
    }

    pub fn location_tag(&self, tag: Tag) -> Option<i32> {
        match tag {
            Tag::Location => type2::clearable_location(&self.shelf_memory).map(|id| id as i32),
            Tag::Ntag => self.written_location(),
            _ => None,
        }
    }

    pub fn location_count(&self, location: i32) -> i32 {
        self.locations.iter().filter(|(id, (value, _))| *value == location && !self.archived.contains(id)).count() as i32
    }

    pub fn move_to_tag(&mut self, location: i32) {
        let Some(spool) = self.scanned_spool().filter(|_| self.move_armed) else {
            self.move_result = Some(MoveResult::ScanFirst);
            return;
        };
        self.move_armed = false;
        if self.archived.contains(&spool.id()) || !(self.mode.connected() || self.mode.offline()) {
            self.move_result = Some(MoveResult::Unavailable);
        } else if self.location(spool).0 == location {
            self.move_result = Some(MoveResult::AlreadyHere);
        } else {
            self.set_location(spool, location);
            self.move_result = Some(MoveResult::Moved(location));
        }
    }

    pub fn scanned_spool(&self) -> Option<Spool> {
        match self.displayed_tag {
            Tag::Bambu => Some(Spool::Bambu),
            Tag::Prusament => Some(Spool::Prusament),
            Tag::Ntag => self.bound_spool(),
            _ => None,
        }
    }

    pub fn location(&self, spool: Spool) -> (i32, bool) {
        self.locations.get(&spool.id()).copied().unwrap_or((1, false))
    }

    pub fn set_location(&mut self, spool: Spool, id: i32) {
        self.locations.insert(spool.id(), (id, self.mode.offline()));
    }

    pub fn pending_count(&self) -> i32 {
        self.locations
            .values()
            .filter(|(_, pending)| *pending)
            .count() as i32
    }

    pub fn sync_locations(&mut self) {
        for (_, pending) in self.locations.values_mut() {
            *pending = false;
        }
    }

    pub fn start_session(&mut self, target: Spool) {
        self.reset_session();
        self.target = target;
    }

    pub fn create_spool(&mut self, data: crate::spool::FilamentSpool, location: i32) -> Spool {
        let id = 100 + self.created.len() as u64;
        self.created.insert(id, data);
        let spool = Spool::Created(id);
        self.set_location(spool, location);
        spool
    }

    pub fn stage_spool(&mut self, data: crate::spool::FilamentSpool, location: i32) -> Spool {
        let spool = Spool::Created(100 + self.created.len() as u64);
        self.start_session(spool);
        self.pending_creation = Some((data, location));
        spool
    }

    pub fn reset_session(&mut self) {
        self.write_result = None;
        self.candidate = None;
        self.retry_blank = None;
        self.web_request = false;
        self.clearing = false;
        self.target_location = None;
        self.pending_creation = None;
    }

    pub fn preview(&mut self) -> (Message, bool) {
        self.candidate = None;
        if !self.mode.can_write() {
            let reason = match self.mode {
                Mode::Offline | Mode::Nowifi => {
                    Message("FilaMan ist offline.", "FilaMan is offline.")
                }
                Mode::Checking => Message("FilaMan wird geprüft.", "Checking FilaMan."),
                Mode::Denied => Message("Zugriff verweigert.", "Access denied."),
                _ => Message(
                    "Das Plugin meldet keine NFC-Schreibfunktion.",
                    "The plugin reports no NFC write support.",
                ),
            };
            return (reason, false);
        }
        let expected_tag = if self.target_location.is_some() { self.displayed_tag } else { Tag::Ntag };
        if self.clearing && self.tag != expected_tag {
            return (if self.tag == Tag::None {
                Message("Bitte denselben Sticker wieder auflegen.", "Place the same sticker back on the reader.")
            } else {
                Message("Anderer Sticker. Bitte den ursprünglichen Sticker wieder auflegen.",
                    "Wrong sticker. Place the original sticker back on the reader.")
            }, false);
        }
        let Some(uid) = self.tag.uid() else {
            if self.pending_creation.is_some() {
                return (Message(
                    "Leeren NFC-Sticker auf den Leser legen.\nNach Bestätigung legt FilaMan die Spule an. Der Scanner schreibt die ID auf den Sticker.",
                    "Place a blank NFC sticker on the reader.\nOnce you confirm, FilaMan creates the spool and the scanner writes its ID to the sticker.",
                ), false);
            }
            return (
                Message(
                    "Leeren NFC-Sticker auflegen.",
                    "Place a blank NFC sticker on the reader.",
                ),
                false,
            );
        };
        let locked;
        let memory = if self.tag == Tag::Locked {
            locked = blank_ntag();
            &locked
        } else if self.tag == Tag::Location {
            &self.shelf_memory
        } else {
            &self.memory
        };
        let memory = &memory[..memory.len().min(type2::STICKER_WINDOW)];
        let retry = self.retry_blank.as_deref().filter(|_| uid == NTAG_UID || self.tag == Tag::Location);
        let preview = if self.clearing {
            if self.mode != Mode::Online || self.web_request || (self.target_location.is_none() && self.bound != Some(self.target)) {
                return (Message("Zuordnung nicht bestätigt.", "Assignment not verified."), false);
            }
            if let Some(id) = self.target_location {
                type2::clear_location_preview(retry.unwrap_or(memory), memory, id as u64)
            } else {
                type2::clear_preview(retry.unwrap_or(memory), memory, self.target.id())
            }.ok_or(PreviewError::Ineligible)
        } else if let Some(location) = self.target_location {
            type2::preview_location_write(memory, memory.len(), matches!(self.tag, Tag::Ntag | Tag::Location), location as u64, retry)
        } else if type2::reusable_spool(memory).is_some_and(|id| id != self.target.id()) {
            return (Message("Sticker bereits belegt. Zuerst im Menü der bisherigen Spule leeren.",
                "Sticker already assigned. Clear it from its spool menu first."), false);
        } else {
            type2::preview_spool_write(memory, memory.len(), self.tag == Tag::Ntag, self.target.id(), retry)
        };
        let preview = match preview {
            Ok(preview) => preview,
            Err(error) => {
                return (
                    match error {
                        PreviewError::DoesNotFit => Message(
                            "Der Datensatz passt nicht auf den Sticker.",
                            "The data does not fit on this sticker.",
                        ),
                        PreviewError::Ineligible => Message(
                            "Leeren, beschreibbaren NTAG-Sticker verwenden.",
                            "Use a blank, writable NTAG sticker.",
                        ),
                    },
                    false,
                );
            }
        };
        let message = if self.clearing && self.target_location.is_some() {
            Message("Sticker leeren und Zuordnung lösen? Lagerort und Spulen bleiben erhalten.",
                "Clear the sticker and remove its assignment? The location and its spools will be kept.")
        } else if self.clearing {
            Message("Sticker leeren und Zuordnung in FilaMan lösen? Die Spule und ihre Historie bleiben erhalten.",
                "Erase the sticker and remove its assignment in FilaMan? The spool and its history will be kept.")
        } else if preview.already_written {
            Message(
                "Verifizierten Sticker zuordnen. Bitte bestätigen.",
                "Confirm assignment of the verified sticker.",
            )
        } else if preview.recovery_blank.is_some() {
            Message(
                "Schreibvorgang fortsetzen. Bitte bestätigen.",
                "Confirm to resume writing.",
            )
        } else if self.pending_creation.is_some() {
            Message(
                "Leerer Sticker erkannt. Bitte bis zum Abschluss auf dem Leser lassen.",
                "Blank sticker detected. Leave it on the reader until writing is complete.",
            )
        } else {
            Message(
                "Leerer NTAG erkannt. Schreiben bestätigen.",
                "Blank NTAG detected. Confirm to write.",
            )
        };
        self.candidate = Some(Candidate {
            uid,
            original: memory.to_vec(),
            preview,
        });
        (message, true)
    }

    /// Simulate page I/O, UID reselection, byte verification, and FilaMan binding.
    #[cfg(test)]
    pub fn confirm(&mut self) -> Result<(), Message> {
        self.confirm_write(false)
    }

    pub fn confirm_write(&mut self, clear: bool) -> Result<(), Message> {
        if clear != self.clearing || clear && (self.mode != Mode::Online || self.web_request
            || (self.target_location.is_none() && self.bound != Some(self.target))) {
            return Err(Message("Leeren nicht bestätigt.", "Clearing not confirmed."));
        }
        if !self.mode.can_write() {
            return Err(Message(
                "FilaMan bzw. die NFC-Funktion ist nicht verfügbar.",
                "FilaMan or NFC writing is unavailable.",
            ));
        }
        let candidate = self.candidate.take().ok_or(Message(
            "Bitte den Sticker erneut auflegen.",
            "Present the sticker again.",
        ))?;
        let end = type2::write_end(&candidate.original, candidate.preview.replacement.len())
            .ok_or(Message("Ungültige NFC-Schreibdaten.", "Invalid NFC data."))?;
        let current = if self.tag == Tag::Location { &self.shelf_memory } else { &self.memory };
        if self.tag.uid() != Some(candidate.uid) || !current.starts_with(&candidate.original[..end]) {
            return Err(Message(
                "Sticker oder Inhalt hat sich geändert. Erneut auflegen.",
                "Sticker or data changed. Present the sticker again.",
            ));
        }
        if let Some((data, location)) = self.pending_creation.take() {
            self.create_spool(data, location);
        }
        let fault = std::mem::take(&mut self.fault);
        let preview = candidate.preview;
        if !preview.already_written {
            let image = match &preview.recovery_blank {
                Some(original) if clear => type2::reuse_image(original, &candidate.original, self.target_location.map(|id| id as u64).unwrap_or(self.target.id()), &preview.replacement),
                Some(blank) => {
                    type2::interrupted_write_image(blank, &candidate.original, &preview.replacement)
                }
                None => type2::prepare_write(&candidate.original, &preview.replacement, candidate.original.len()),
            }
            .ok_or(Message(
                "Der Sticker darf nicht beschrieben werden.",
                "Writing to this sticker is not allowed.",
            ))?;
            let pages = type2::write_pages(&image, preview.replacement.len())
                .ok_or(Message("Ungültige NFC-Schreibdaten.", "Invalid NFC data."))?;
            self.retry_blank = Some(preview.recovery_blank.unwrap_or(candidate.original));
            let memory = if self.tag == Tag::Location { &mut self.shelf_memory } else { &mut self.memory };
            set_page(memory, pages.header_page, &pages.invalidated);
            for (index, (page, data)) in pages.body().enumerate() {
                set_page(memory, page, data);
                if fault == Fault::Interrupted && index == 0 {
                    self.tag = Tag::None;
                    return Err(Message(
                        "Schreiben unterbrochen. Denselben Sticker erneut auflegen.",
                        "Write interrupted. Present the same sticker again.",
                    ));
                }
            }
            set_page(memory, pages.header_page, pages.committed);
            if fault == Fault::Swap {
                self.tag = Tag::Locked;
            }
            if self.tag.uid() != Some(candidate.uid) {
                return Err(Message(
                    "Beim Rücklesen wurde ein anderer Tag erkannt.",
                    "A different tag was detected during verification.",
                ));
            }
            let mut readback = memory.clone();
            if fault == Fault::Readback {
                readback[end - 1] ^= 1;
            }
            if pages.readback().any(|(page, expected)| {
                let start = usize::from(page - type2::USER_START_PAGE) * 4;
                !readback[start..].starts_with(expected)
            }) {
                return Err(Message(
                    "Rücklesekontrolle fehlgeschlagen. Sticker erneut auflegen.",
                    "Verification failed. Present the sticker again.",
                ));
            }
        }
        if fault == Fault::Binding && (self.target_location.is_none() || clear) {
            return Err(Message(
                "Sticker verifiziert. FilaMan-Zuordnung fehlgeschlagen. Sticker erneut auflegen.",
                "Sticker verified. FilaMan assignment failed. Present the sticker again.",
            ));
        }
        if self.tag == Tag::Ntag {
            self.bound = (!self.clearing && self.target_location.is_none()).then_some(self.target);
        }
        self.reset_session();
        Ok(())
    }
}

fn set_page(memory: &mut [u8], page: u8, data: &[u8; 4]) {
    let offset = usize::from(page - type2::USER_START_PAGE) * 4;
    memory[offset..offset + 4].copy_from_slice(data);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn presented() -> Model {
        Model {
            tag: Tag::Ntag,
            ..Model::default()
        }
    }

    #[test]
    fn write_and_clear_preserve_data_beyond_the_window() {
        let mut sim = presented();
        sim.memory[64] = 42;
        assert!(sim.preview().1);
        sim.confirm().unwrap();
        assert_eq!(sim.memory[64], 42);
        sim.start_session(Spool::Bambu);
        sim.clearing = true;
        assert!(sim.preview().1);
        sim.confirm_write(true).unwrap();
        assert_eq!(sim.memory[64], 42);
        assert_eq!(sim.memory[..64], blank_ntag()[..64]);
    }

    #[test]
    fn refuses_changed_target_pages() {
        let mut sim = presented();
        assert!(sim.preview().1);
        sim.memory[32] = 42;
        assert!(sim.confirm().is_err());
        assert_eq!(sim.memory[32], 42);
        assert!(sim.bound_spool().is_none());
    }

    #[test]
    fn writes_verifies_and_binds_the_reference() {
        let mut sim = presented();
        assert!(sim.preview().1);
        sim.confirm().unwrap();
        assert_eq!(sim.bound_spool(), Some(Spool::Bambu));
        assert_eq!(&sim.memory[..5], &blank_ntag()[..5]);
    }

    #[test]
    fn retries_keep_the_new_spool_and_never_create_before_confirmation() {
        for fault in [Fault::Interrupted, Fault::Readback, Fault::Binding] {
            let mut sim = presented();
            let target = sim.stage_spool(crate::fixtures::spool_data(Spool::Bambu), 2);
            assert!(sim.preview().1);
            assert!(sim.created.is_empty());
            sim.fault = fault;
            assert!(sim.confirm().is_err());
            assert_eq!(sim.created.len(), 1);
            sim.tag = Tag::Ntag;
            assert!(sim.preview().1);
            sim.confirm().unwrap();
            assert_eq!(sim.created.len(), 1);
            assert_eq!(sim.bound_spool(), Some(target));
            assert_eq!(sim.location(target), (2, false));
        }
    }

    #[test]
    fn resumes_only_the_interrupted_sticker() {
        let mut sim = presented();
        sim.fault = Fault::Interrupted;
        assert!(sim.preview().1);
        assert!(sim.confirm().is_err());
        assert!(!sim.written() && sim.bound_spool().is_none());
        sim.tag = Tag::Locked;
        assert!(!sim.preview().1);
        sim.tag = Tag::Ntag;
        assert!(sim.preview().0.text(true).contains("fortsetzen"));
        sim.confirm().unwrap();
        assert_eq!(sim.bound_spool(), Some(Spool::Bambu));
    }

    #[test]
    fn failures_leave_verified_binding_pending_manual_retry() {
        for fault in [Fault::Swap, Fault::Readback, Fault::Binding] {
            let mut sim = presented();
            sim.fault = fault;
            sim.preview();
            assert!(sim.confirm().is_err());
            assert!(sim.written() && sim.bound_spool().is_none());
            sim.tag = Tag::Ntag;
            assert!(sim.preview().0.text(true).contains("zuordnen"));
            sim.confirm().unwrap();
            assert_eq!(sim.bound_spool(), Some(Spool::Bambu));
        }
    }

    #[test]
    fn refuses_a_changed_or_locked_tag_and_requires_online_nfc() {
        let mut sim = presented();
        assert!(sim.preview().1);
        sim.tag = Tag::Locked;
        assert!(sim.confirm().is_err());
        assert!(!sim.preview().1);
        sim.tag = Tag::Ntag;
        for mode in [Mode::Offline, Mode::Legacy] {
            sim.mode = mode;
            assert!(!sim.preview().1);
            assert!(sim.confirm().is_err());
        }
        assert_eq!(sim.memory, blank_ntag());
    }

    #[test]
    fn clear_needs_confirmation_and_verified_readback() {
        for fault in [Fault::Interrupted, Fault::Swap, Fault::Readback, Fault::Binding] {
            let mut sim = presented();
            assert!(sim.preview().1);
            sim.confirm().unwrap();
            sim.start_session(Spool::Bambu);
            sim.clearing = true;
            sim.tag = Tag::Bambu;
            assert!(!sim.preview().1);
            sim.tag = Tag::Ntag;
            assert!(sim.preview().1);
            assert!(sim.confirm().is_err());
            assert!(sim.written());
            sim.fault = fault;
            assert!(sim.confirm_write(true).is_err());
            assert_eq!(sim.bound, Some(Spool::Bambu));
            sim.tag = Tag::Ntag;
            assert!(sim.preview().1);
            sim.confirm_write(true).unwrap();
            assert!(sim.bound.is_none());
            assert_eq!(sim.memory, blank_ntag());
        }
    }

    #[test]
    fn assigned_sticker_must_be_cleared_before_switching_spools() {
        let mut sim = presented();
        assert!(sim.preview().1);
        sim.confirm().unwrap();
        sim.start_session(Spool::Prusament);
        assert!(!sim.preview().1);
        assert!(sim.confirm_write(true).is_err());
        assert_eq!(sim.bound_spool(), Some(Spool::Bambu));
    }

    #[test]
    fn original_tags_and_written_sticker_resolve_to_distinct_spools() {
        let mut sim = presented();
        sim.displayed_tag = Tag::Bambu;
        assert_eq!(sim.scanned_spool(), Some(Spool::Bambu));
        sim.displayed_tag = Tag::Prusament;
        assert_eq!(sim.scanned_spool(), Some(Spool::Prusament));
        sim.start_session(Spool::Prusament);
        sim.displayed_tag = Tag::Ntag;
        assert!(sim.preview().1);
        sim.confirm().unwrap();
        assert_eq!(sim.scanned_spool(), Some(Spool::Prusament));
        sim.start_session(Spool::Bambu);
        assert!(!sim.preview().1);
        assert!(sim.confirm().is_err());
        assert_eq!(sim.scanned_spool(), Some(Spool::Prusament));
    }
}
