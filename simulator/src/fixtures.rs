#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

#[cfg(not(target_arch = "wasm32"))]
use slint::Image;

use crate::{model::Spool, spool::FilamentSpool};

pub fn spool_data(spool: Spool) -> FilamentSpool {
    match spool {
        Spool::Created(_) => unreachable!("Created spools are stored in the simulator model"),
        Spool::Bambu => serde_json::from_str(include_str!("../fixtures/bambu-pla-basic.json"))
            .expect("valid Bambu spool fixture"),
        Spool::Prusament => {
            // Same OpenPrintTag sample as in formats/src/openprinttag.rs (revision 7e09cc3).
            let tag = formats::openprinttag::decode_tag_memory(include_bytes!(
                "../fixtures/prusament-openprinttag.bin"
            ))
            .expect("valid Prusament OpenPrintTag fixture");
            FilamentSpool::from_openprinttag(&[0xe0, 4, 1, 8, 0x66, 0x2f, 0x6f, 0xbc], &tag)
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub use crate::browser::spool_image;

#[cfg(not(target_arch = "wasm32"))]
pub fn spool_image(spool: Spool) -> Option<Image> {
    let name = match spool {
        Spool::Created(_) => return None,
        Spool::Bambu => "bambu.jpg",
        Spool::Prusament => "prusament.jpg",
    };
    let directory = PathBuf::from(std::env::var_os("FILASCAN_SIMULATOR_IMAGES")?);
    Image::load_from_path(&directory.join(name)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spool::ProductReference;

    #[test]
    fn example_spools_contain_the_firmware_detail_fields() {
        let bambu = spool_data(Spool::Bambu);
        assert!(
            matches!(bambu.product_reference, ProductReference::Bambu { color_code, .. } if color_code == "10101")
        );
        assert!(!bambu.additional_details.is_empty() && !bambu.tag_uid.is_empty());
        assert!(
            bambu.length_m.is_some()
                && bambu.nozzle_min_c.is_some()
                && bambu.drying_time_h.is_some()
        );

        let prusament = spool_data(Spool::Prusament);
        assert_eq!(prusament.display_name(), "Prusament PLA Galaxy Black");
        assert_eq!(prusament.nominal_weight_g, Some(1012.0));
        assert_eq!(prusament.nozzle_min_c, Some(205.0));
        assert_eq!(prusament.bed_min_c, Some(40.0));
        assert_eq!(prusament.drying_time_h, None);
    }

    #[test]
    fn legacy_queue_discards_width_and_repairs_only_known_diameter_encoding() {
        let mut spool = spool_data(Spool::Bambu);
        spool.diameter_mm = Some(5.29462817e-315);
        let (_, payload) = crate::import_payload::build(&spool, 1, false).unwrap();
        assert_eq!(payload["diameter_mm"], 1.75);
        assert!(payload.get("spool_width_mm").is_none());
        spool.diameter_mm = Some(0.0);
        assert!(crate::import_payload::build(&spool, 1, true).is_err());
    }

    #[test]
    fn opt_metadata_requires_server_support() {
        let mut spool = spool_data(Spool::Prusament);
        spool.colors.extend([[0, 0, 0, 255], [17, 34, 51, 128]]);
        let (_, old) = crate::import_payload::build(&spool, 1, false).unwrap();
        assert!(old.get("empty_spool_weight_g").is_none());
        let (_, new) = crate::import_payload::build(&spool, 1, true).unwrap();
        assert_eq!(new["additional_rgba"][0], "#11223380");
        assert_eq!(new["weight_g"], 1012.0);
        assert_eq!(new["nominal_weight_g"], 1000.0);
        assert_eq!(new["empty_spool_weight_g"], 100.0);
        assert_eq!(new["nozzle_temperature_min_c"], 205.0);
        assert_eq!(new["bed_max_c"], 60.0);
    }
}
