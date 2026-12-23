use alloc::{format, string::String, vec::Vec};

use formats::openprinttag::{self, OpenPrintTag};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum SpoolSource {
    BambuLab,
    OpenPrintTag,
    FilaMan,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub enum ProductReference {
    FilaMan {
        article_number: Option<String>,
        image_url: Option<String>,
    },
    Bambu {
        color_code: String,
        color_name: String,
        material_id: String,
        variant_id: String,
        detailed_filament_type: String,
        production_date: String,
    },
    OpenPrintTag {
        brand_uuid: Option<[u8; 16]>,
        material_uuid: Option<[u8; 16]>,
        gtin: Option<u64>,
        brand_name: Option<String>,
        ndef_uri: Option<String>,
        #[serde(default)]
        nominal_weight_g: Option<f64>,
        #[serde(default)]
        minimum_nozzle_mm: Option<f64>,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FilamentSpool {
    pub source: SpoolSource,
    pub external_id: String,
    #[serde(default, skip_serializing)]
    pub tag_uid: String,
    pub brand: Option<String>,
    pub material_name: String,
    pub material_type: String,
    pub source_detail: String,
    pub color_name: String,
    pub colors: Vec<[u8; 4]>,
    pub nominal_weight_g: Option<f64>,
    pub remaining_weight_g: Option<f64>,
    pub empty_container_weight_g: Option<f64>,
    pub diameter_mm: Option<f64>,
    pub length_m: Option<f64>,
    pub nozzle_min_c: Option<f64>,
    pub nozzle_max_c: Option<f64>,
    pub bed_min_c: Option<f64>,
    pub bed_max_c: Option<f64>,
    pub drying_temperature_c: Option<f64>,
    pub drying_time_h: Option<f64>,
    pub additional_details: Vec<String>,
    pub product_reference: ProductReference,
}

impl FilamentSpool {
    pub fn from_openprinttag(tag_uid: &[u8], tag: &OpenPrintTag) -> Self {
        let material_type = tag
            .material_abbreviation
            .clone()
            .or_else(|| tag.material_type.and_then(openprinttag::material_type_abbreviation).map(String::from))
            .unwrap_or_else(|| String::from("FFF"));
        let material_name = tag.material_name.clone().unwrap_or_else(|| material_type.clone());
        let colors: Vec<[u8; 4]> = tag
            .primary_color
            .iter()
            .chain(tag.secondary_colors.iter())
            .map(|color| [color.red, color.green, color.blue, color.alpha])
            .collect();
        let full_weight = tag.actual_weight_g.or(tag.nominal_weight_g);
        let remaining_weight_g = full_weight.map(|weight| (weight - tag.consumed_weight_g.unwrap_or(0.0)).max(0.0));
        let external_id = tag
            .instance_uuid
            .or_else(|| <[u8; 8]>::try_from(tag_uid).ok().map(|uid| openprinttag::derive_instance_uuid(&uid)))
            .map(format_uuid)
            .unwrap_or_else(|| hex::encode_upper(tag_uid));
        let mut additional_details = Vec::new();
        if let Some(location) = &tag.storage_location {
            additional_details.push(format!("Tag location {location}"));
        }
        let color_name = manufacturer_color_name(tag.brand_name.as_deref(), &material_name, &material_type);
        Self {
            source: SpoolSource::OpenPrintTag,
            external_id,
            tag_uid: hex::encode_upper(tag_uid),
            brand: tag.brand_name.clone(),
            material_name,
            material_type,
            source_detail: String::from("OpenPrintTag"),
            color_name,
            colors,
            nominal_weight_g: full_weight,
            remaining_weight_g,
            empty_container_weight_g: tag.empty_container_weight_g,
            diameter_mm: tag.filament_diameter_um.map(|value| value / 1000.0),
            length_m: tag.actual_length_mm.or(tag.nominal_length_mm).map(|value| value / 1000.0),
            nozzle_min_c: tag.nozzle_temperature.minimum_celsius,
            nozzle_max_c: tag.nozzle_temperature.maximum_celsius,
            bed_min_c: tag.bed_temperature.minimum_celsius,
            bed_max_c: tag.bed_temperature.maximum_celsius,
            drying_temperature_c: tag.drying_temperature_celsius,
            drying_time_h: tag.drying_time_minutes.map(|value| value / 60.0),
            additional_details,
            product_reference: ProductReference::OpenPrintTag {
                brand_uuid: tag.brand_uuid,
                material_uuid: tag.material_uuid,
                gtin: tag.gtin,
                brand_name: tag.brand_name.clone(),
                ndef_uri: tag.ndef_uri.clone(),
                nominal_weight_g: tag.nominal_weight_g,
                minimum_nozzle_mm: tag.minimum_nozzle_diameter_um.map(|um| um / 1000.0),
            },
        }
    }

    pub fn display_name(&self) -> String {
        if self.source == SpoolSource::BambuLab {
            return self.material_name.clone();
        }
        match self.brand.as_deref() {
            Some(brand) if !self.material_name.starts_with(brand) => format!("{brand} {}", self.material_name),
            _ => self.material_name.clone(),
        }
    }

    pub fn primary_color(&self) -> [u8; 4] {
        self.colors.first().copied().unwrap_or([0x33, 0x3b, 0x45, 0xff])
    }
}

pub(crate) fn format_uuid(uuid: [u8; 16]) -> String {
    let encoded = hex::encode(uuid);
    format!(
        "{}-{}-{}-{}-{}",
        &encoded[0..8],
        &encoded[8..12],
        &encoded[12..16],
        &encoded[16..20],
        &encoded[20..32]
    )
}

fn manufacturer_color_name(brand: Option<&str>, material_name: &str, material_type: &str) -> String {
    match brand {
        Some(brand) if brand.eq_ignore_ascii_case("Prusament") || brand.eq_ignore_ascii_case("Prusa") => material_name
            .strip_prefix(material_type)
            .map(|suffix| suffix.trim_start_matches([' ', '-', '·', '/']).trim())
            .filter(|suffix| !suffix.is_empty())
            .map(String::from)
            .unwrap_or_default(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::manufacturer_color_name;

    #[test]
    fn uses_prusament_material_suffix_as_color_name() {
        assert_eq!(manufacturer_color_name(Some("Prusament"), "PLA Galaxy Black", "PLA"), "Galaxy Black");
        assert_eq!(
            manufacturer_color_name(Some("Prusa"), "PETG Prusa Galaxy Black", "PETG"),
            "Prusa Galaxy Black"
        );
        assert_eq!(manufacturer_color_name(Some("Prusament"), "PETG", "PETG"), "");
    }

    #[test]
    fn does_not_apply_prusament_naming_to_other_manufacturers() {
        assert_eq!(manufacturer_color_name(Some("Other Brand"), "PLA Galaxy Black", "PLA"), "");
        assert_eq!(manufacturer_color_name(None, "PLA Galaxy Black", "PLA"), "");
    }
}
