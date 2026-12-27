use crate::type2::{self, USER_START_PAGE, WritePages};
use alloc::{format, string::String, vec::Vec};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Type2WriteRequest {
    pub uid: Vec<u8>,
    pub expected_user_memory: Vec<u8>,
    pub replacement_user_memory: Vec<u8>,
    pub reuse_source: Option<u64>,
    pub recovery_blank: Option<Vec<u8>>,
}

impl Type2WriteRequest {
    fn image(&self) -> Option<Vec<u8>> {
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

pub(crate) enum Failure {
    Retry(String),
    Stop(String),
}

impl Failure {
    pub fn detail(self) -> String {
        match self {
            Self::Retry(s) | Self::Stop(s) => s,
        }
    }
}

pub(crate) trait StickerIo {
    async fn pause(&mut self);
    /// Return Stop immediately on a different UID, including during read retries.
    async fn select(&mut self, uid: &[u8]) -> Result<(), Failure>;
    /// Check model, capacity and locks before returning the requested bytes.
    async fn inspect(&mut self, uid: &[u8], end: usize) -> Result<Vec<u8>, Failure>;
    async fn write(&mut self, page: u8, data: &[u8; 4]) -> Result<(), String>;
    async fn read(&mut self, uid: &[u8], page: u8) -> Result<[u8; 16], Failure>;
}

// A lost response can mean a page was programmed. Accept only the original
// value or a complete page this confirmed request actually attempted.
#[derive(Default)]
struct Progress {
    invalidated: bool,
    last_body: u8,
    committed: bool,
}

impl Progress {
    fn check(&self, pages: &WritePages<'_>, original: &[u8], first: u8, current: &[u8]) -> Result<(), Failure> {
        let start = usize::from(pages.header_page - USER_START_PAGE) * 4;
        for (i, bytes) in current.chunks_exact(4).enumerate() {
            let page = first + i as u8;
            let at = usize::from(page - USER_START_PAGE) * 4;
            if bytes == &original[at..at + 4] {
                continue;
            }
            if page == pages.header_page {
                if self.invalidated && bytes == pages.invalidated || self.committed && bytes == pages.committed {
                    continue;
                }
            } else if page > pages.header_page
                && page <= self.last_body
                && bytes == &pages.written[at - start..at - start + 4]
            {
                continue;
            }
            return Err(Failure::Stop(format!("Unexpected NTAG contents on page {page}")));
        }
        Ok(())
    }
}

impl Type2WriteRequest {
    pub(crate) async fn execute(&self, io: &mut impl StickerIo) -> Result<(), String> {
        let image = self.image().ok_or("Invalid confirmed NTAG operation")?;
        let pages = type2::write_pages(&image, self.replacement_user_memory.len()).ok_or("Invalid NTAG range")?;
        let mut progress = Progress::default();
        for attempt in 1..=3 {
            if attempt > 1 {
                io.pause().await;
            }
            match self.attempt(io, &pages, &mut progress).await {
                Ok(()) => return Ok(()),
                Err(Failure::Retry(_)) if attempt < 3 => continue,
                Err(error) => return Err(format!("Attempt {attempt}: {}", error.detail())),
            }
        }
        unreachable!()
    }

    async fn attempt(
        &self,
        io: &mut impl StickerIo,
        pages: &WritePages<'_>,
        progress: &mut Progress,
    ) -> Result<(), Failure> {
        let start = usize::from(pages.header_page - USER_START_PAGE) * 4;
        let end = start + pages.written.len();
        io.select(&self.uid).await?;
        let current = io.inspect(&self.uid, end).await?;
        if current.len() != end {
            return Err(Failure::Stop("NTAG write area changed".into()));
        }
        progress.check(pages, &self.expected_user_memory, USER_START_PAGE, &current)?;
        if &current[start..] == pages.written {
            return Ok(());
        }

        // Publish the length last. A missing body page requires invalidating
        // even an already committed header before repairing the body.
        let body_changed = current[start + 4..] != pages.written[4..];
        if body_changed {
            if current[start..start + 4] != pages.invalidated {
                progress.invalidated = true;
                io.write(pages.header_page, &pages.invalidated)
                    .await
                    .map_err(Failure::Retry)?;
            }
            for (page, data) in pages.body() {
                let at = usize::from(page - USER_START_PAGE) * 4;
                if &current[at..at + 4] == data {
                    continue;
                }
                progress.last_body = progress.last_body.max(page);
                io.write(page, data).await.map_err(Failure::Retry)?;
            }
        }
        // When clearing an NTAG213 the empty header can already be final.
        // A missing commit ACK alone is inconclusive, even on attempt three.
        let commit = if body_changed && pages.invalidated == *pages.committed {
            Ok(())
        } else {
            progress.committed = true;
            io.write(pages.header_page, pages.committed).await
        };
        io.select(&self.uid).await?;
        let mut matches = true;
        for (page, expected) in pages.readback() {
            let bytes = io.read(&self.uid, page).await?;
            let actual = &bytes[..expected.len()];
            progress.check(pages, &self.expected_user_memory, page, actual)?;
            matches &= actual == expected;
        }
        if matches {
            Ok(())
        } else {
            Err(Failure::Retry(
                commit.err().unwrap_or_else(|| "NTAG readback mismatch".into()),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        future::Future,
        task::{Context, Poll, Waker},
    };

    #[derive(Default, Clone, Copy, PartialEq)]
    enum Fault {
        #[default]
        None,
        DropOnce,
        DropAlways,
        DropTwice,
        LostAck,
        LostCommitAck,
        LostReadback,
        Changed,
        Swap,
        Lock,
    }

    #[derive(Default)]
    struct Tag {
        memory: Vec<u8>,
        fault: Fault,
        writes: Vec<u8>,
        pauses: usize,
        selects: usize,
        checks: usize,
    }

    impl StickerIo for Tag {
        async fn pause(&mut self) {
            self.pauses += 1;
        }

        async fn select(&mut self, _: &[u8]) -> Result<(), Failure> {
            self.selects += 1;
            if self.fault == Fault::Swap && self.selects > 1 {
                return Err(Failure::Stop("UID changed".into()));
            }
            Ok(())
        }

        async fn inspect(&mut self, _: &[u8], end: usize) -> Result<Vec<u8>, Failure> {
            self.checks += 1;
            if self.fault == Fault::Lock && self.checks > 1 {
                return Err(Failure::Stop("locked".into()));
            }
            Ok(self.memory[..end].to_vec())
        }

        async fn write(&mut self, page: u8, data: &[u8; 4]) -> Result<(), String> {
            self.writes.push(page);
            let at = usize::from(page - USER_START_PAGE) * 4;
            if page == 7 {
                match self.fault {
                    Fault::DropAlways => return Ok(()),
                    Fault::DropTwice if self.pauses < 2 => return Ok(()),
                    Fault::DropOnce | Fault::Lock if self.pauses == 0 => return Ok(()),
                    Fault::Changed => {
                        self.memory[at] = 0xba;
                        return Ok(());
                    }
                    _ => {}
                }
            }
            self.memory[at..at + 4].copy_from_slice(data);
            if (self.fault == Fault::LostAck && page == 7)
                || (self.fault == Fault::LostCommitAck && page == USER_START_PAGE && data[0] == 3)
            {
                return Err("lost ACK".into());
            }
            Ok(())
        }

        async fn read(&mut self, _: &[u8], page: u8) -> Result<[u8; 16], Failure> {
            if self.fault == Fault::LostReadback {
                return Err(Failure::Retry("timeout".into()));
            }
            let at = usize::from(page - USER_START_PAGE) * 4;
            Ok(self.memory[at..at + 16].try_into().unwrap())
        }
    }

    fn setup(clear: bool, prefix: bool, fault: Fault) -> (Type2WriteRequest, Tag) {
        let mut memory = vec![0; 144];
        let start = if prefix {
            memory[..5].copy_from_slice(&[1, 3, 0xa0, 0x0c, 0x34]);
            5
        } else {
            0
        };
        memory[start..start + 3].copy_from_slice(&[3, 0, 0xfe]);
        let record = filascan_formats::filaman::encode_spool("66", 64).unwrap();
        if clear {
            memory[start..start + record.len()].copy_from_slice(&record);
        }
        let original = memory[..64].to_vec();
        let replacement = if clear {
            type2::clear_preview(&original, &original, 66).unwrap().replacement
        } else {
            record
        };
        let request = Type2WriteRequest {
            uid: vec![4; 7],
            expected_user_memory: original.clone(),
            replacement_user_memory: replacement,
            recovery_blank: clear.then_some(original),
            reuse_source: clear.then_some(66),
        };
        (
            request,
            Tag {
                memory,
                fault,
                ..Tag::default()
            },
        )
    }

    // All fake operations complete synchronously.
    fn execute(request: &Type2WriteRequest, tag: &mut Tag) -> Result<(), String> {
        match std::pin::pin!(request.execute(tag)).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(result) => result,
            Poll::Pending => panic!("unexpected pending IO"),
        }
    }

    #[test]
    fn location_clear_recovers_a_dropped_page_and_checks_the_same_chip() {
        for prefix in [true, false] {
            for fault in [Fault::DropOnce, Fault::Swap, Fault::Lock] {
                let (mut req, mut tag) = setup(true, prefix, fault);
                let start = type2::reserved_prefix_len(&tag.memory);
                let record = filascan_formats::filaman::encode_location("66", 64).unwrap();
                tag.memory[start..start + record.len()].copy_from_slice(&record);
                let old = tag.memory[..64].to_vec();
                req.replacement_user_memory = type2::clear_location_preview(&old, &old, 66).unwrap().replacement;
                req.expected_user_memory = old.clone();
                req.recovery_blank = Some(old);
                let result = execute(&req, &mut tag);
                if fault == Fault::DropOnce {
                    result.unwrap();
                    assert!(type2::write_eligible(&tag.memory));
                } else {
                    assert!(result.is_err());
                }
            }
        }
    }

    #[test]
    fn repairs_only_the_missing_body_page_for_write_and_clear() {
        for clear in [true, false] {
            for prefix in [true, false] {
                let (req, mut tag) = setup(clear, prefix, Fault::DropOnce);
                execute(&req, &mut tag).unwrap();
                assert_eq!(tag.pauses, 1);
                assert_eq!(tag.checks, 2);
                assert_eq!(tag.selects, 4);
                let header = if prefix { 5 } else { 4 };
                let repair = if clear && prefix {
                    vec![7]
                } else {
                    vec![header, 7, header]
                };
                assert!(tag.writes.ends_with(&repair), "{:?}", tag.writes);
                for page in header + 1..14 {
                    assert_eq!(
                        tag.writes.iter().filter(|&&p| p == page).count(),
                        if page == 7 { 2 } else { 1 }
                    );
                }
                assert_eq!(tag.memory[..64], req.image().unwrap());
            }
        }
    }

    #[test]
    fn does_not_repeat_pages_after_a_lost_ack_or_readback() {
        for fault in [Fault::LostAck, Fault::LostCommitAck, Fault::LostReadback] {
            let (req, mut tag) = setup(false, false, fault);
            execute(&req, &mut tag).unwrap();
            assert_eq!(tag.memory[..64], req.image().unwrap());
            assert_eq!(tag.writes, [4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 4]);
            assert_eq!(tag.pauses, usize::from(fault != Fault::LostCommitAck));
        }
    }

    #[test]
    fn accepts_verified_success_on_last_attempt() {
        for clear in [true, false] {
            let (req, mut tag) = setup(clear, true, Fault::DropTwice);
            execute(&req, &mut tag).unwrap();
            assert_eq!((tag.checks, tag.pauses), (3, 2));
            assert_eq!(tag.memory[..64], req.image().unwrap());
        }
    }

    #[test]
    fn stops_after_three_attempts() {
        let (req, mut tag) = setup(false, false, Fault::DropAlways);
        assert!(execute(&req, &mut tag).is_err());
        assert_eq!((tag.checks, tag.pauses), (3, 2));
        assert_eq!(tag.writes.iter().filter(|&&p| p == 7).count(), 3);
    }

    #[test]
    fn stops_on_changed_uid_lock_or_foreign_data() {
        for fault in [Fault::Swap, Fault::Lock, Fault::Changed] {
            let (req, mut tag) = setup(false, false, fault);
            assert!(execute(&req, &mut tag).is_err());
            assert_eq!(tag.pauses, usize::from(fault == Fault::Lock));
            assert_eq!(tag.writes.len(), 11);
        }
        let (req, mut tag) = setup(false, false, Fault::None);
        tag.memory[39] ^= 1;
        assert!(execute(&req, &mut tag).is_err());
        assert!(tag.writes.is_empty());
    }
}
