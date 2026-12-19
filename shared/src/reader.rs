use alloc::{boxed::Box, rc::Rc, string::String, vec::Vec};
use core::cell::RefCell;

use embassy_executor::{Spawner, raw::TaskStorage};
use embedded_hal_bus::spi::ExclusiveDevice;
use hashbrown::HashMap;
use log::{error, info};

use crate::{pn5180::Pn5180, pn5180_reader, pn532_reader};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReaderKind {
    Pn532,
    Pn5180,
}

impl ReaderKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Pn532 => "PN532",
            Self::Pn5180 => "PN5180",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReaderMode {
    Auto,
    Pn532,
    Pn5180,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagFormat {
    BambuLab,
    OpenPrintTag,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagProtocol {
    Iso14443A { atqa: [u8; 2], sak: u8 },
    Iso15693 { block_size: usize, block_count: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagIdentity {
    pub uid: Vec<u8>,
    pub protocol: TagProtocol,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Type2WriteRequest {
    pub uid: Vec<u8>,
    pub expected_user_memory: Vec<u8>,
    pub replacement_user_memory: Vec<u8>,
    pub reuse_source: Option<u64>,
    pub recovery_blank: Option<Vec<u8>>,
}

impl Type2WriteRequest {
    pub(crate) fn check_end(&self) -> Option<usize> {
        crate::type2::write_end(&self.expected_user_memory, self.replacement_user_memory.len())
    }

    /// Recheck the lock TLV and all affected pages, including final padding.
    pub(crate) fn checked_image(&self, memory: &[u8], capacity: usize) -> Option<Vec<u8>> {
        let end = self.check_end()?;
        if end > capacity || memory != self.expected_user_memory.get(..end)? {
            return None;
        }
        let memory = &self.expected_user_memory;
        let replacement = &self.replacement_user_memory;
        match (self.reuse_source, self.recovery_blank.as_deref()) {
            (Some(source), Some(original)) => crate::type2::reuse_image(original, memory, source, replacement),
            (Some(_), None) => None,
            (None, Some(blank)) => crate::type2::interrupted_write_image(blank, memory, replacement),
            (None, None) => crate::type2::prepare_write(memory, replacement, memory.len()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type2WriteRequestError {
    AlreadyPending,
    InvalidUid,
    InvalidImage,
}

pub enum TagPayload {
    BambuClassic { blocks: HashMap<i32, Vec<u8>> },
    OpenPrintTag { memory: Vec<u8> },
}

pub enum ReaderEvent {
    Reading {
        tag: TagIdentity,
        format: TagFormat,
    },
    Retrying {
        tag_uid: Vec<u8>,
        next_attempt: u8,
        detail: String,
    },
    TagRead {
        tag: TagIdentity,
        payload: TagPayload,
    },
    UnsupportedTag {
        tag: TagIdentity,
        detail: &'static str,
    },
    ReadFailed {
        tag_uid: Option<Vec<u8>>,
        detail: String,
    },
    TagRemoved,
    Type2TagRead {
        tag: TagIdentity,
        user_memory: Vec<u8>,
        capacity: usize,
        writable: bool,
        write_blocked: Option<String>,
        content_state: crate::type2::ContentState,
    },
    Type2WriteComplete {
        uid: Vec<u8>,
        result: Result<(), String>,
    },
}

pub trait RfidReaderObserver {
    fn needs_sticker_window(&self) -> bool;
    fn on_reader_available(&mut self, reader: Option<ReaderKind>);
    fn on_reader_event(&mut self, event: &ReaderEvent);
}

pub struct RfidReader {
    observers: Vec<alloc::rc::Weak<RefCell<dyn RfidReaderObserver>>>,
    type2_write_request: Option<Type2WriteRequest>,
}

impl RfidReader {
    pub(crate) fn needs_sticker_window(&self) -> bool {
        self.observers.iter().filter_map(|observer| observer.upgrade())
            .any(|observer| observer.borrow().needs_sticker_window())
    }

    pub fn subscribe(&mut self, observer: alloc::rc::Weak<RefCell<dyn RfidReaderObserver>>) {
        self.observers.push(observer);
    }

    /// Queue a write after preview and server preflight. The hardware task
    /// requires the same UID and matching target pages before writing.
    pub fn request_type2_write(
        &mut self,
        uid: Vec<u8>,
        expected_user_memory: Vec<u8>,
        replacement_user_memory: Vec<u8>,
        recovery_blank: Option<Vec<u8>>,
        reuse_source: Option<u64>,
    ) -> Result<(), Type2WriteRequestError> {
        if self.type2_write_request.is_some() {
            return Err(Type2WriteRequestError::AlreadyPending);
        }
        if !matches!(uid.len(), 4 | 7 | 10) {
            return Err(Type2WriteRequestError::InvalidUid);
        }
        if expected_user_memory.is_empty()
            || replacement_user_memory.is_empty()
            || replacement_user_memory.len() > crate::type2::MAX_USER_MEMORY
        {
            return Err(Type2WriteRequestError::InvalidImage);
        }
        self.type2_write_request = Some(Type2WriteRequest {
            uid,
            expected_user_memory,
            replacement_user_memory,
            recovery_blank,
            reuse_source,
        });
        Ok(())
    }

    pub(crate) fn take_type2_write_request_for(&mut self, uid: &[u8]) -> Option<Type2WriteRequest> {
        if self.type2_write_request.as_ref().is_some_and(|request| request.uid == uid) {
            self.type2_write_request.take()
        } else {
            None
        }
    }

    pub(crate) fn cancel_type2_write_request_for_other_uid(&mut self, uid: &[u8]) -> Option<Type2WriteRequest> {
        if self.type2_write_request.as_ref().is_some_and(|request| request.uid != uid) {
            self.type2_write_request.take()
        } else {
            None
        }
    }

    pub(crate) fn cancel_type2_write_request(&mut self) -> Option<Type2WriteRequest> {
        self.type2_write_request.take()
    }

    pub(crate) fn notify_available(&self, reader: Option<ReaderKind>) {
        for observer in &self.observers {
            if let Some(observer) = observer.upgrade() {
                observer.borrow_mut().on_reader_available(reader);
            }
        }
    }

    pub(crate) fn notify_event(&self, event: ReaderEvent) {
        for observer in &self.observers {
            if let Some(observer) = observer.upgrade() {
                observer.borrow_mut().on_reader_event(&event);
            }
        }
    }
}

pub fn init(
    spi_device: ExclusiveDevice<
        esp_hal::spi::master::SpiDmaBus<'static, esp_hal::Async>,
        esp_hal::gpio::Output<'static>,
        embassy_time::Delay,
    >,
    signal: esp_hal::gpio::Input<'static>,
    reset: esp_hal::gpio::Output<'static>,
    mode: ReaderMode,
    spawner: Spawner,
) -> Rc<RefCell<RfidReader>> {
    let reader = Rc::new(RefCell::new(RfidReader {
        observers: Vec::new(),
        type2_write_request: None,
    }));

    let task = Box::leak(Box::new(TaskStorage::new()))
        .spawn(|| reader_task(reader.clone(), spi_device, signal, reset, mode));
    spawner.spawn(task).ok();
    reader
}

async fn reader_task(
    reader: Rc<RefCell<RfidReader>>,
    spi_device: ExclusiveDevice<
        esp_hal::spi::master::SpiDmaBus<'static, esp_hal::Async>,
        esp_hal::gpio::Output<'static>,
        embassy_time::Delay,
    >,
    signal: esp_hal::gpio::Input<'static>,
    reset: esp_hal::gpio::Output<'static>,
    mode: ReaderMode,
) {
    let mut pn5180 = Pn5180::new(spi_device, signal, reset);
    if mode != ReaderMode::Pn532 {
        match pn5180.probe().await {
            Ok(version) => {
                info!(
                    "PN5180 detected (product {}.{}, firmware {}.{}, EEPROM {}.{})",
                    version.product[1],
                    version.product[0],
                    version.firmware[1],
                    version.firmware[0],
                    version.eeprom[1],
                    version.eeprom[0]
                );
                pn5180_reader::run(reader, pn5180).await;
                return;
            }
            Err(error) if mode == ReaderMode::Pn5180 => {
                error!("Configured PN5180 reader was not detected: {error:?}");
                reader.borrow().notify_available(None);
                return;
            }
            Err(error) => info!("PN5180 probe did not match ({error:?}); trying PN532"),
        }
    }

    let (spi_device, irq, _reset) = pn5180.into_parts();
    pn532_reader::run(reader, spi_device, irq).await;
}
