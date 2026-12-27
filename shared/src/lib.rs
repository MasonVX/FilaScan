// might need to put this under feature flag to compile with std
#![no_std]
#![feature(impl_trait_in_assoc_type)]
// might need to put this under feature flag to compile with std
extern crate alloc;

pub mod reader;
pub mod type2;
mod type2_write;
pub mod nfc;
pub mod pn5180;
mod pn5180_reader;
mod pn532_reader;
pub mod pn532_ext;
