use std::cell::RefCell;

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use wasm_bindgen::prelude::*;

use crate::{Simulator, Spool};

thread_local! {
    static SIMULATOR: RefCell<Option<Simulator>> = const { RefCell::new(None) };
    static IMAGES: RefCell<[Option<Image>; 2]> = const { RefCell::new([None, None]) };
}

#[wasm_bindgen]
pub fn init() -> Result<(), JsError> {
    SIMULATOR.with_borrow_mut(|slot| {
        if slot.is_none() {
            *slot = Some(Simulator::new()?);
        }
        Ok(())
    })
}

#[wasm_bindgen]
pub fn dispatch(input: &str) -> Result<String, JsError> {
    SIMULATOR.with_borrow_mut(|slot| {
        slot.as_mut()
            .ok_or_else(|| JsError::new("Call init() before dispatch()"))?
            .dispatch(input)
            .map_err(|error| JsError::new(&error.to_string()))
    })
}

#[wasm_bindgen]
pub fn pixels() -> Result<Vec<u8>, JsError> {
    SIMULATOR.with_borrow(|slot| {
        let simulator = slot
            .as_ref()
            .ok_or_else(|| JsError::new("Call init() before pixels()"))?;
        let rgb = simulator.pixels.as_slice();
        let mut rgba = Vec::with_capacity(rgb.len() * 4);
        for p in rgb {
            rgba.extend_from_slice(&[p.r, p.g, p.b, 255]);
        }
        Ok(rgba)
    })
}

// The browser decodes the product images, so the WASM bundle needs no JPEG decoder.
#[wasm_bindgen]
pub fn set_image(name: &str, rgba: &[u8], width: u32, height: u32) -> Result<(), JsError> {
    let index = match name {
        "bambu" => 0,
        "prusament" => 1,
        _ => return Err(JsError::new("Unknown spool image")),
    };
    if rgba.is_empty()
        || width.checked_mul(height).and_then(|n| n.checked_mul(4)) != Some(rgba.len() as u32)
    {
        return Err(JsError::new("Invalid RGBA dimensions"));
    }
    let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(rgba, width, height);
    IMAGES.with_borrow_mut(|images| images[index] = Some(Image::from_rgba8(buffer)));
    Ok(())
}

pub fn spool_image(spool: Spool) -> Option<Image> {
    let index = match spool {
        Spool::Bambu => 0,
        Spool::Prusament => 1,
        Spool::Created(_) => return None,
    };
    IMAGES.with_borrow(|images| images[index].clone())
}
