use alloc::{format, rc::Rc, string::{String, ToString}, vec::Vec};
use core::cell::RefCell;

use embassy_time::{Duration, Timer};
use embedded_hal_bus::spi::ExclusiveDevice;
use hashbrown::HashMap;
use log::{error, info, warn};
use pn532::requests::{Command, NTAGCommand};

use crate::{
    reader::{ReaderEvent, ReaderKind, RfidReader, TagFormat, TagIdentity, TagPayload, TagProtocol, Type2WriteRequest},
    nfc,
    pn532_ext::Esp32TimerAsync,
    type2::{self, ContentState},
};

struct Type2Scan {
    capacity: usize,
    user_memory: Vec<u8>,
    writable: bool,
    content_state: ContentState,
}

async fn read_type2<I: pn532::Interface>(
    pn532: &mut pn532::Pn532<I, Esp32TimerAsync, 64>,
) -> Result<Option<Type2Scan>, String> {
    let version = pn532
        .process(
            &pn532::Request::new(Command::InDataExchange, [0x01, NTAGCommand::GetVersion as u8]),
            9,
            Duration::from_millis(300),
        )
        .await
        .map_err(|error| format!("NTAG GET_VERSION failed: {error:?}"))?;
    if version.len() != 9 || version[0] != 0 {
        return Ok(None);
    }
    let Some(model) = type2::identify_ntag(&version[1..]) else {
        return Ok(None);
    };

    let cc = pn532
        .process(&pn532::Request::ntag_read(0), 17, Duration::from_millis(300))
        .await
        .map_err(|error| format!("NTAG Capability Container read failed: {error:?}"))?;
    if cc.len() != 17 || cc[0] != 0 {
        return Err("NTAG Capability Container response was invalid".into());
    }
    let static_locks = [cc[11], cc[12]];
    let page3: [u8; 4] = cc[13..17].try_into().map_err(|_| "invalid page 3")?;
    let Some(capacity) = type2::decode_capacity(model, &page3) else {
        return Err("NTAG Capability Container is invalid or unsupported".into());
    };

    let mut user_memory = Vec::with_capacity(capacity.bytes);
    let page_count = capacity.bytes / 4;
    for offset in (0..page_count).step_by(4) {
        let page = type2::USER_START_PAGE + offset as u8;
        let response = pn532
            .process(&pn532::Request::ntag_read(page), 17, Duration::from_millis(300))
            .await
            .map_err(|error| format!("NTAG read page {page} failed: {error:?}"))?;
        if response.len() != 17 || response[0] != 0 {
            return Err(format!("NTAG read page {page} returned an invalid response"));
        }
        let remaining = capacity.bytes - user_memory.len();
        let count = core::cmp::min(16, remaining);
        user_memory.extend_from_slice(&response[1..1 + count]);
    }
    let content_state = type2::content_state(&user_memory);
    let writable = if capacity.writable && type2::write_eligible(&user_memory) {
        let config = pn532
            .process(&pn532::Request::ntag_read(model.dynamic_lock_page()), 17, Duration::from_millis(300))
            .await;
        config.is_ok_and(|bytes| bytes.len() == 17 && bytes[0] == 0 && type2::unlocked_for_write(&static_locks, &bytes[1..]))
    } else {
        false
    };
    Ok(Some(Type2Scan {
        capacity: capacity.bytes,
        user_memory,
        writable,
        content_state,
    }))
}

async fn write_type2_image<I: pn532::Interface>(
    pn532: &mut pn532::Pn532<I, Esp32TimerAsync, 64>,
    image: &[u8],
    prefix_len: usize,
    replacement_len: usize,
) -> Result<(), String> {
    if image.is_empty() || image.len() % 4 != 0 || image.len() > type2::MAX_USER_MEMORY {
        return Err("Type 2 write image has an invalid size".into());
    }
    // Keep the NDEF TLV invalid until the body is present. For NTAG213's
    // standard lock-control TLV, preserve page 4 and invalidate the empty
    // NDEF length in page 5 instead.
    let commit_offset = (prefix_len / 4) * 4;
    let commit_page = type2::USER_START_PAGE + (commit_offset / 4) as u8;
    let mut invalidate_data: [u8; 4] = if prefix_len == 0 {
        [0; 4]
    } else {
        image[commit_offset..commit_offset + 4].try_into().map_err(|_| "invalid prefix page")?
    };
    if prefix_len > 0 {
        invalidate_data[prefix_len % 4 + 1] = 0;
    }
    let first_body_offset = commit_offset + 4;
    let invalidated = pn532
        .process(
            &pn532::Request::ntag_write(commit_page, &invalidate_data),
            1,
            Duration::from_millis(300),
        )
        .await
        .map_err(|error| format!("NTAG could not invalidate old NDEF: {error:?}"))?;
    if invalidated.first() != Some(&0) {
        return Err("NTAG refused NDEF invalidation".into());
    }
    let written_bytes = prefix_len + replacement_len;
    let write_end = written_bytes.div_ceil(4) * 4;
    for index in (first_body_offset..write_end).step_by(4) {
        let page = type2::USER_START_PAGE + (index / 4) as u8;
        let data: &[u8; 4] = image[index..index + 4].try_into().map_err(|_| "invalid page image")?;
        let response = pn532
            .process(&pn532::Request::ntag_write(page, data), 1, Duration::from_millis(300))
            .await
            .map_err(|error| format!("NTAG write page {page} failed: {error:?}"))?;
        if response.first() != Some(&0) {
            return Err(format!("NTAG refused write to page {page}"));
        }
    }
    let committed_page: &[u8; 4] = image[commit_offset..commit_offset + 4]
        .try_into()
        .map_err(|_| "invalid commit page")?;
    let response = pn532
        .process(
            &pn532::Request::ntag_write(commit_page, committed_page),
            1,
            Duration::from_millis(300),
        )
        .await
        .map_err(|error| format!("NTAG commit page write failed: {error:?}"))?;
    if response.first() != Some(&0) {
        return Err("NTAG refused NDEF commit".into());
    }
    Ok(())
}

async fn run_type2_write<I: pn532::Interface>(
    reader: &Rc<RefCell<RfidReader>>,
    pn532: &mut pn532::Pn532<I, Esp32TimerAsync, 64>,
    request: Type2WriteRequest,
) {
    let result = async {
        confirm_pn532_uid(pn532, &request.uid).await?;
        let Some(scan) = read_type2(pn532).await? else {
            return Err("confirmed tag is no longer a supported NTAG213/215/216".into());
        };
        if !scan.writable {
            return Err("NTAG Capability Container is read-only or protected".into());
        }
        if scan.user_memory != request.expected_user_memory {
            return Err("NTAG contents changed after preview".into());
        }
        let prefix_len = type2::reserved_prefix_len(&scan.user_memory);
        let image = type2::prepare_write(&scan.user_memory, &request.replacement_user_memory, scan.capacity)
            .ok_or_else(|| "foreign or malformed NTAG contents cannot be overwritten".to_string())?;
        write_type2_image(pn532, &image, prefix_len, request.replacement_user_memory.len()).await?;
        confirm_pn532_uid(pn532, &request.uid).await?;
        let Some(verified) = read_type2(pn532).await? else {
            return Err("NTAG disappeared before readback verification".into());
        };
        if verified.user_memory != image {
            return Err("NTAG readback did not match the written image".into());
        }
        Ok(())
    }
    .await;
    reader.borrow().notify_event(ReaderEvent::Type2WriteComplete { uid: request.uid, result });
}

async fn confirm_pn532_uid<I: pn532::Interface>(
    pn532: &mut pn532::Pn532<I, Esp32TimerAsync, 64>,
    expected_uid: &[u8],
) -> Result<(), String> {
    let response = pn532
        .process(&pn532::Request::INLIST_ONE_ISO_A_TARGET, 17, Duration::from_millis(500))
        .await
        .map_err(|error| format!("could not reselect confirmed Type 2 tag: {error:?}"))?;
    if response.len() < 7 || response[0] != 1 {
        return Err("confirmed Type 2 tag is no longer present".into());
    }
    let uid_len = response[5] as usize;
    if 6 + uid_len > response.len() || &response[6..6 + uid_len] != expected_uid {
        return Err("a different Type 2 tag is selected".into());
    }
    Ok(())
}

pub async fn run(
    reader: Rc<RefCell<RfidReader>>,
    spi_device: ExclusiveDevice<
        esp_hal::spi::master::SpiDmaBus<'static, esp_hal::Async>,
        esp_hal::gpio::Output<'static>,
        embassy_time::Delay,
    >,
    irq: esp_hal::gpio::Input<'static>,
) {
    let interface = pn532::spi::SPIInterface {
        spi: spi_device,
        irq: Some(irq),
    };
    let mut pn532 = pn532::Pn532::<_, _, 64>::new(interface, Esp32TimerAsync::new());

    Timer::after_millis(500).await;
    if pn532.wake_up().await.is_err() {
        reader.borrow().notify_available(None);
        return;
    }
    Timer::after_millis(500).await;

    let mut initialized = false;
    for attempt in 0..60 {
        if pn532
            .process(
                &pn532::Request::sam_configuration(pn532::requests::SAMMode::Normal, true),
                0,
                Duration::from_secs(1),
            )
            .await
            .is_ok()
        {
            initialized = true;
            info!("PN532 initialized after {} attempt(s)", attempt + 1);
            break;
        }
        Timer::after_millis(100).await;
    }

    if !initialized {
        error!("PN532 initialization failed");
        reader.borrow().notify_available(None);
        return;
    }

    reader.borrow().notify_available(Some(ReaderKind::Pn532));

    // Match SpoolEase's proven reader state model: after a failed payload read,
    // return to InListPassiveTarget and let the PN532 perform a fresh ISO-A
    // activation. Do not issue InRelease/InSelect between MIFARE attempts.
    let mut completed_uid: Option<Vec<u8>> = None;
    let mut completed_uid_last_seen = embassy_time::Instant::now();
    let mut handled_type2_uid: Option<Vec<u8>> = None;
    let mut pending_uid: Option<Vec<u8>> = None;
    let mut pending_blocks = HashMap::new();
    let mut pending_attempt = 0_u8;

    loop {
        let response = pn532
            .process(
                &pn532::Request::INLIST_ONE_ISO_A_TARGET,
                17,
                Duration::from_secs(60),
            )
            .await;

        let response = match response {
            Ok(response) => response,
            Err(_) => {
                let removed_type2 = handled_type2_uid.take().is_some();
                if completed_uid.take().is_some() || pending_uid.take().is_some() || removed_type2 {
                    reader.borrow().notify_event(ReaderEvent::TagRemoved);
                }
                let canceled_request = { reader.borrow_mut().cancel_type2_write_request() };
                if let Some(request) = canceled_request {
                    reader.borrow().notify_event(ReaderEvent::Type2WriteComplete {
                        uid: request.uid,
                        result: Err("tag removed before write".into()),
                    });
                }
                pending_blocks.clear();
                pending_attempt = 0;
                continue;
            }
        };

        if response.len() < 7 || response[0] != 1 {
            continue;
        }

        let uid_len = response[5] as usize;
        if uid_len < 4 || 6 + uid_len > response.len() {
            reader.borrow().notify_event(ReaderEvent::ReadFailed {
                tag_uid: None,
                detail: format!(
                    "Invalid PN532 target response (length {}, UID length {})",
                    response.len(),
                    uid_len
                ),
            });
            continue;
        }

        let uid = response[6..6 + uid_len].to_vec();
        let atqa = [response[2], response[3]];
        let sak = response[4];
        let is_mifare_classic = nfc::is_mifare_classic_1k(&response);
        let tag = TagIdentity { uid: uid.clone(), protocol: TagProtocol::Iso14443A { atqa, sak } };

        let stale_request = { reader.borrow_mut().cancel_type2_write_request_for_other_uid(&uid) };
        if let Some(request) = stale_request {
            reader.borrow().notify_event(ReaderEvent::Type2WriteComplete {
                uid: request.uid,
                result: Err("a different tag is selected".into()),
            });
        }

        if handled_type2_uid.as_ref() == Some(&uid) {
            let request = { reader.borrow_mut().take_type2_write_request_for(&uid) };
            if let Some(request) = request {
                run_type2_write(&reader, &mut pn532, request).await;
            }
            Timer::after_millis(100).await;
            continue;
        }

        if !is_mifare_classic {
            match read_type2(&mut pn532).await {
                Ok(Some(scan)) => {
                    let state = scan.content_state;
                    let writable = scan.writable && type2::write_eligible(&scan.user_memory);
                    reader.borrow().notify_event(ReaderEvent::Type2TagRead {
                        tag: tag.clone(),
                        user_memory: scan.user_memory,
                        capacity: scan.capacity,
                        writable,
                        content_state: state,
                    });
                    handled_type2_uid = Some(uid.clone());
                    let request = { reader.borrow_mut().take_type2_write_request_for(&uid) };
                    if let Some(request) = request {
                        run_type2_write(&reader, &mut pn532, request).await;
                    }
                    Timer::after_millis(100).await;
                    continue;
                }
                Ok(None) => {}
                Err(detail) => {
                    reader.borrow().notify_event(ReaderEvent::ReadFailed {
                        tag_uid: Some(uid.clone()),
                        detail,
                    });
                }
            }
            let canceled_request = { reader.borrow_mut().cancel_type2_write_request() };
            if let Some(request) = canceled_request {
                reader.borrow().notify_event(ReaderEvent::Type2WriteComplete {
                    uid: request.uid,
                    result: Err("a different or unsupported tag is selected".into()),
                });
            }
        }

        // A continuously present tag is returned repeatedly by InList. Ignore
        // it while responses stay less than 500 ms apart. A later response is
        // treated as a new placement, matching SpoolEase's behavior.
        if completed_uid.as_ref() == Some(&uid) {
            if completed_uid_last_seen.elapsed() < Duration::from_millis(500) {
                completed_uid_last_seen = embassy_time::Instant::now();
                Timer::after_millis(100).await;
                continue;
            }
            reader.borrow().notify_event(ReaderEvent::TagRemoved);
            completed_uid = None;
        }

        if !is_mifare_classic {
            reader.borrow().notify_event(ReaderEvent::UnsupportedTag {
                tag,
                detail: "expected MIFARE Classic 1K",
            });
            completed_uid = Some(uid);
            completed_uid_last_seen = embassy_time::Instant::now();
            continue;
        }

        if pending_uid.as_ref() != Some(&uid) {
            pending_uid = Some(uid.clone());
            pending_blocks.clear();
            pending_attempt = 0;
            reader.borrow().notify_event(ReaderEvent::Reading {
                tag: tag.clone(),
                format: TagFormat::BambuLab,
            });
        }

        pending_attempt += 1;
        match nfc::read_bambulab_payload_into(
            &mut pn532,
            Duration::from_secs(2),
            &uid,
            &mut pending_blocks,
        )
        .await
        {
            Ok(()) => {
                reader.borrow().notify_event(ReaderEvent::TagRead {
                    tag,
                    payload: TagPayload::BambuClassic { blocks: core::mem::take(&mut pending_blocks) },
                });
                completed_uid = Some(uid);
                completed_uid_last_seen = embassy_time::Instant::now();
                pending_uid = None;
                pending_attempt = 0;
            }
            Err(error) => {
                let detail = format!(
                    "RFID payload attempt {}/5 failed after {}/{} blocks: {error:?}",
                    pending_attempt,
                    pending_blocks.len(),
                    nfc::PAYLOAD_BLOCK_COUNT
                );
                warn!("{}", detail);
                if pending_attempt < 5 {
                    reader.borrow().notify_event(ReaderEvent::Retrying {
                        tag_uid: uid,
                        next_attempt: pending_attempt + 1,
                        detail,
                    });
                } else {
                    error!("{}", detail);
                    reader.borrow().notify_event(ReaderEvent::ReadFailed {
                        tag_uid: Some(uid.clone()),
                        detail,
                    });
                    completed_uid = Some(uid);
                    completed_uid_last_seen = embassy_time::Instant::now();
                    pending_uid = None;
                    pending_blocks.clear();
                    pending_attempt = 0;
                }
            }
        }

        Timer::after_millis(80).await;
    }
}
