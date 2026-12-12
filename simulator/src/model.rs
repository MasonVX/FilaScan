use filascan_formats::filaman::{ReadResult, decode_user_memory};
use serde::{Deserialize, Serialize};

use crate::type2::{self, PreviewError, SpoolWritePreview};

pub const SPOOL_ID: u64 = 42;
const NTAG_UID: [u8; 7] = [4, 0x21, 0x32, 0x43, 0x54, 0x65, 0x76];
const LOCKED_UID: [u8; 7] = [4, 0x76, 0x65, 0x54, 0x43, 0x32, 0x21];

#[derive(Clone, Copy, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Online,
    Legacy,
    Offline,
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
    Spool,
    Ntag,
    Locked,
}

impl Tag {
    fn uid(self) -> Option<[u8; 7]> {
        match self {
            Self::Ntag => Some(NTAG_UID),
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

pub struct Model {
    pub mode: Mode,
    pub tag: Tag,
    pub fault: Fault,
    pub bound: bool,
    pub location: i32,
    pub pending_location: bool,
    memory: Vec<u8>,
    candidate: Option<Candidate>,
    retry_blank: Option<Vec<u8>>,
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
            tag: Tag::None,
            fault: Fault::None,
            bound: false,
            location: 1,
            pending_location: false,
            memory: blank_ntag(),
            candidate: None,
            retry_blank: None,
        }
    }
}

impl Model {
    pub fn written(&self) -> bool {
        matches!(decode_user_memory(&self.memory), ReadResult::Found(tag)
            if tag.spool_id.as_deref().and_then(|id| id.parse().ok()) == Some(SPOOL_ID))
    }

    pub fn reset_session(&mut self) {
        self.candidate = None;
        self.retry_blank = None;
    }

    pub fn preview(&mut self) -> (&'static str, bool) {
        self.candidate = None;
        if self.mode != Mode::Online {
            let reason = match self.mode {
                Mode::Offline => "FilaMan ist offline.",
                _ => "Das Plugin meldet keine NFC-Schreibfunktion.",
            };
            return (reason, false);
        }
        let Some(uid) = self.tag.uid() else {
            return ("Leeren NFC-Sticker auflegen.", false);
        };
        let locked;
        let memory = if self.tag == Tag::Locked {
            locked = blank_ntag();
            &locked
        } else {
            &self.memory
        };
        let retry = self.retry_blank.as_deref().filter(|_| uid == NTAG_UID);
        let preview = match type2::preview_spool_write(
            memory,
            memory.len(),
            self.tag == Tag::Ntag,
            SPOOL_ID,
            retry,
        ) {
            Ok(preview) => preview,
            Err(error) => {
                return (
                    match error {
                        PreviewError::DoesNotFit => "Der Datensatz passt nicht auf den Sticker.",
                        PreviewError::Ineligible => {
                            "Leeren, beschreibbaren NTAG-Sticker verwenden."
                        }
                    },
                    false,
                );
            }
        };
        let message = if preview.already_written {
            "Verifizierten Sticker zuordnen. Bitte bestätigen."
        } else if preview.recovery_blank.is_some() {
            "Schreibvorgang fortsetzen. Bitte bestätigen."
        } else {
            "Leerer NTAG erkannt. Schreiben bestätigen."
        };
        self.candidate = Some(Candidate {
            uid,
            original: memory.clone(),
            preview,
        });
        (message, true)
    }

    /// Simulate page I/O, UID reselection, byte verification, and FilaMan binding.
    pub fn confirm(&mut self) -> Result<(), &'static str> {
        if self.mode != Mode::Online {
            return Err("FilaMan bzw. die NFC-Funktion ist nicht verfügbar.");
        }
        let candidate = self
            .candidate
            .take()
            .ok_or("Bitte den Sticker erneut auflegen.")?;
        if self.tag.uid() != Some(candidate.uid) || self.memory != candidate.original {
            return Err("Sticker oder Inhalt hat sich geändert. Erneut auflegen.");
        }
        let fault = std::mem::take(&mut self.fault);
        let preview = candidate.preview;
        if !preview.already_written {
            let image = match &preview.recovery_blank {
                Some(blank) => {
                    type2::interrupted_write_image(blank, &self.memory, &preview.replacement)
                }
                None => type2::prepare_write(&self.memory, &preview.replacement, self.memory.len()),
            }
            .ok_or("Der Sticker darf nicht beschrieben werden.")?;
            let pages = type2::write_pages(&image, preview.replacement.len())
                .ok_or("Ungültige NFC-Schreibdaten.")?;
            self.retry_blank = Some(preview.recovery_blank.unwrap_or(candidate.original));
            set_page(&mut self.memory, pages.header_page, &pages.invalidated);
            for (index, (page, data)) in pages.body().enumerate() {
                set_page(&mut self.memory, page, data);
                if fault == Fault::Interrupted && index == 0 {
                    self.tag = Tag::None;
                    return Err("Schreiben unterbrochen. Denselben Sticker erneut auflegen.");
                }
            }
            set_page(&mut self.memory, pages.header_page, pages.committed);
            if fault == Fault::Swap {
                self.tag = Tag::Locked;
            }
            if self.tag.uid() != Some(candidate.uid) {
                return Err("Beim Rücklesen wurde ein anderer Tag erkannt.");
            }
            let mut readback = self.memory.clone();
            if fault == Fault::Readback {
                readback[0] ^= 1;
            }
            if readback != image {
                return Err("Rücklesekontrolle fehlgeschlagen. Sticker erneut auflegen.");
            }
        }
        if fault == Fault::Binding {
            return Err(
                "Sticker verifiziert. FilaMan-Zuordnung fehlgeschlagen. Sticker erneut auflegen.",
            );
        }
        self.bound = true;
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
    fn writes_verifies_and_binds_the_reference() {
        let mut sim = presented();
        assert!(sim.preview().1);
        sim.confirm().unwrap();
        assert!(sim.written() && sim.bound);
        assert_eq!(&sim.memory[..5], &blank_ntag()[..5]);
    }

    #[test]
    fn resumes_only_the_interrupted_sticker() {
        let mut sim = presented();
        sim.fault = Fault::Interrupted;
        assert!(sim.preview().1);
        assert!(sim.confirm().is_err());
        assert!(!sim.written() && !sim.bound);
        sim.tag = Tag::Locked;
        assert!(!sim.preview().1);
        sim.tag = Tag::Ntag;
        assert!(sim.preview().0.contains("fortsetzen"));
        sim.confirm().unwrap();
        assert!(sim.written() && sim.bound);
    }

    #[test]
    fn failures_leave_verified_binding_pending_manual_retry() {
        for fault in [Fault::Swap, Fault::Readback, Fault::Binding] {
            let mut sim = presented();
            sim.fault = fault;
            sim.preview();
            assert!(sim.confirm().is_err());
            assert!(sim.written() && !sim.bound);
            sim.tag = Tag::Ntag;
            assert!(sim.preview().0.contains("zuordnen"));
            sim.confirm().unwrap();
            assert!(sim.bound);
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
}
