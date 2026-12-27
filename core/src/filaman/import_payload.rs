use alloc::{format, string::String, vec::Vec};
use serde_json::{Value, json};
use crate::spool::{FilamentSpool, ProductReference};

fn rgba_hex(rgba: [u8; 4]) -> String {
    format!("#{:02X}{:02X}{:02X}{:02X}", rgba[0], rgba[1], rgba[2], rgba[3])
}

pub(crate) fn build(spool: &FilamentSpool, location_id: u64, extended: bool) -> Result<(&'static str, Value), String> {
    match &spool.product_reference {
        ProductReference::Bambu {
            color_code,
            color_name,
            material_id,
            variant_id,
            detailed_filament_type,
            production_date,
        } => {
            // Previously queued scans widened the four diameter bytes by zero padding.
            let diameter = match spool.diameter_mm {
                Some(mm) if mm.to_bits() == 0x3fe00000 => 1.75,
                Some(mm) if (1.0..=5.0).contains(&mm) => mm,
                _ => return Err("Missing or invalid Bambu filament diameter".into()),
            };
            Ok((
                "bambu",
                json!({
                    "external_id": spool.external_id,
                    "manufacturer": "Bambu Lab",
                    "material_id": material_id,
                    "variant_id": variant_id,
                    "filament_type": spool.material_type,
                    "detailed_filament_type": detailed_filament_type,
                    "official_material_name": spool.material_name,
                    "color_name": color_name,
                    "bambu_color_code": optional_string(color_code),
                    "primary_rgba": rgba_hex(spool.primary_color()),
                    "secondary_rgba": spool.colors.get(1).copied().map(rgba_hex),
                    "location_id": location_id,
                    "weight_g": spool.nominal_weight_g,
                    "diameter_mm": diameter,
                    "drying_temperature_c": spool.drying_temperature_c,
                    "drying_time_h": spool.drying_time_h,
                    "bed_temperature_c": spool.bed_min_c,
                    "nozzle_temperature_min_c": spool.nozzle_min_c,
                    "nozzle_temperature_max_c": spool.nozzle_max_c,
                    "filament_length_m": spool.length_m,
                    "production_date": optional_string(production_date)
                }),
            ))
        }
        ProductReference::OpenPrintTag { ndef_uri, nominal_weight_g, minimum_nozzle_mm, .. } => {
            let manufacturer = spool.brand.as_deref().unwrap_or("OpenPrintTag");
            let color_name = if spool.color_name.is_empty() {
                rgba_hex(spool.primary_color())
            } else {
                spool.color_name.clone()
            };
            let mut payload = json!({
                "external_id": spool.external_id,
                "manufacturer": manufacturer,
                "material_type": spool.material_type,
                "material_name": spool.material_name,
                "color_name": color_name,
                "primary_rgba": rgba_hex(spool.primary_color()),
                "secondary_rgba": spool.colors.get(1).copied().map(rgba_hex),
                "product_url": ndef_uri,
                "location_id": location_id,
                "weight_g": spool.nominal_weight_g,
                "remaining_weight_g": spool.remaining_weight_g,
                "diameter_mm": spool.diameter_mm,
            });
            if extended {
                if spool.colors.len() > 2 {
                    let extra: Vec<_> = spool.colors.iter().skip(2).copied().map(rgba_hex).collect();
                    payload["additional_rgba"] = json!(extra);
                }
                payload["nominal_weight_g"] = json!(nominal_weight_g);
                payload["empty_spool_weight_g"] = json!(spool.empty_container_weight_g);
                payload["minimum_nozzle_mm"] = json!(minimum_nozzle_mm);
                payload["filament_length_m"] = json!(spool.length_m);
                payload["bed_min_c"] = json!(spool.bed_min_c);
                payload["bed_max_c"] = json!(spool.bed_max_c);
                payload["nozzle_temperature_min_c"] = json!(spool.nozzle_min_c);
                payload["nozzle_temperature_max_c"] = json!(spool.nozzle_max_c);
                payload["drying_temperature_c"] = json!(spool.drying_temperature_c);
                payload["drying_time_h"] = json!(spool.drying_time_h);
            }
            Ok(("openprinttag", payload))
        }
        ProductReference::FilaMan { .. } => Err("Native FilaMan spools cannot be imported".into()),
    }
}

fn optional_string(value: &str) -> Option<&str> {
    (!value.is_empty()).then_some(value)
}
