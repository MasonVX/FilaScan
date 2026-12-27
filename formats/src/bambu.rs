//! Numeric fields shared by both Bambu readers. Block 10 is deliberately
//! excluded: observed values cannot reliably describe physical spool width.
pub fn diameter_mm(block5: &[u8]) -> Option<f64> {
    let bytes = block5.get(8..12)?.try_into().ok()?;
    let mm = f32::from_le_bytes(bytes) as f64;
    (1.0..=5.0).contains(&mm).then_some(mm)
}

pub fn length_m(meters: u16, grams: u16, diameter: Option<f64>) -> Option<f64> {
    let mm = diameter?;
    let length = f64::from(meters);
    // Area in mm² times metres gives cm³. Use a loose sanity check,
    // not a material-specific length estimate.
    let volume = core::f64::consts::FRAC_PI_4 * mm * mm * length;
    (volume > 0.0 && (0.1..=5.0).contains(&(f64::from(grams) / volume))).then_some(length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diameter_is_one_little_endian_float() {
        let mut block = [0xff; 16];
        block[8..12].copy_from_slice(&[0, 0, 0xe0, 0x3f]);
        assert_eq!(diameter_mm(&block), Some(1.75));
        assert_eq!(diameter_mm(&block[..11]), None);
        for bad in [0.0, f32::NAN, f32::INFINITY, 100.0] {
            block[8..12].copy_from_slice(&bad.to_le_bytes());
            assert_eq!(diameter_mm(&block), None);
        }
    }

    #[test]
    fn discard_unreliable_lengths() {
        assert_eq!(length_m(330, 1000, Some(1.75)), Some(330.0));
        for value in [0, 2, 65535] {
            assert_eq!(length_m(value, 1000, Some(1.75)), None);
        }
    }
}
