//! Compact display data from FilaMan. Identity and UID verification stay in the inventory.
use alloc::{format, string::String, vec::Vec};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::spool::{FilamentSpool, ProductReference, SpoolSource};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NativeDetails {
    brand: Option<String>,
    name: String,
    material: String,
    color_name: String,
    colors: Vec<[u8; 4]>,
    nominal: Option<f64>,
    remaining: Option<f64>,
    empty: Option<f64>,
    diameter: Option<f64>,
    length: Option<f64>,
    nozzle: [Option<f64>; 2],
    bed: [Option<f64>; 2],
    drying: [Option<f64>; 2],
    article: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    image: Option<String>,
}

fn text<'a>(item: &'a Value, path: &str) -> Option<&'a str> {
    item.pointer(path)?.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn number(item: &Value, path: &str) -> Option<f64> {
    item.pointer(path)?.as_f64().filter(|n| n.is_finite() && *n >= 0.0)
}

pub(crate) fn rgba(code: &str) -> Option<[u8; 4]> {
    let code = code.strip_prefix('#').unwrap_or(code);
    if !matches!(code.len(), 6 | 8) {
        return None;
    }
    let mut color = [255; 4];
    hex::decode_to_slice(code, &mut color[..code.len() / 2]).ok()?;
    Some(color)
}

// The catalog may supply only RGB. Never apply tag alpha to a different
// product color or replace a native RGBA value.
fn spool_color(item: &Value, entry: &Value, index: usize) -> Option<[u8; 4]> {
    let code = text(entry, "/color/hex_code")?;
    let mut color = rgba(code)?;
    if code.trim_start_matches('#').len() == 6 {
        let saved = match index {
            0 => text(item, "/custom_fields/bambu_primary_rgba").or_else(|| text(item, "/custom_fields/openprinttag_primary_rgba")),
            1 => text(item, "/custom_fields/bambu_secondary_rgba").or_else(|| text(item, "/custom_fields/openprinttag_secondary_rgba")),
            n => item.pointer("/custom_fields/openprinttag_additional_rgba").and_then(|v| v.get(n - 2)).and_then(Value::as_str),
        };
        if let Some(tag) = saved.and_then(rgba).filter(|tag| tag[..3] == color[..3]) {
            color[3] = tag[3];
        }
    }
    Some(color)
}

impl NativeDetails {
    pub fn parse(item: &Value) -> Option<Self> {
        let f = item.get("filament")?;
        let brand = text(f, "/manufacturer/name");
        let material = text(f, "/material_type").unwrap_or_default();
        let name = text(f, "/custom_fields/bambu_detailed_filament_type")
            .or_else(|| text(f, "/designation"))
            .or_else(|| text(f, "/name"))
            .or_else(|| text(item, "/filament_name"))
            .or_else(|| text(f, "/material_type"))?;
        let mut entries: Vec<_> = f.get("colors").and_then(Value::as_array).into_iter().flatten().collect();
        entries.sort_by_key(|entry| entry.get("position").and_then(Value::as_u64).unwrap_or(u64::MAX));
        let color_name = text(f, "/manufacturer_color_name").or_else(|| {
            let first = entries.first()?;
            text(first, "/display_name_override").or_else(|| text(first, "/color/name"))
        });
        let image = ["/custom_fields/filament_image_url", "/image_url", "/custom_fields/bambu_shop_image_url"]
            .iter()
            .filter_map(|path| text(f, path))
            .find(|url| {
                url.len() <= 512
                    && !url.bytes().any(|b| b <= 32 || b == 127)
                    && ["https://store.bblcdn.eu/", "https://store.bblcdn.com/", "https://files.openprinttag.org/"]
                        .iter()
                        .any(|prefix| url.starts_with(prefix))
            });
        Some(Self {
            brand: brand.map(String::from),
            name: name.into(),
            material: material.into(),
            color_name: color_name.unwrap_or_default().into(),
            colors: entries.into_iter().take(6).enumerate().filter_map(|(i, entry)| spool_color(item, entry, i)).collect(),
            nominal: number(f, "/raw_material_weight_g"),
            remaining: number(item, "/remaining_weight_g"),
            empty: number(item, "/empty_spool_weight_g"),
            diameter: number(f, "/diameter_mm"),
            length: number(item, "/custom_fields/bambu_filament_length_m"),
            nozzle: [number(f, "/extruder_temp_range_c/min"), number(f, "/extruder_temp_range_c/max")],
            bed: [number(f, "/bed_temp_range_c/min"), number(f, "/bed_temp_range_c/max")],
            drying: [number(f, "/drying_temp_c"), number(f, "/drying_time_hours")],
            article: text(f, "/custom_fields/article_number")
                .or_else(|| text(f, "/manufacturer_sku"))
                .map(String::from),
            image: image.map(String::from),
        })
    }

    pub fn choice_label(&self) -> String {
        let title = match self.brand.as_deref() {
            Some(brand) if !self.name.starts_with(brand) => format!("{brand} {}", self.name),
            _ => self.name.clone(),
        };
        if self.color_name.is_empty() || title.contains(&self.color_name) {
            title
        } else {
            format!("{title} · {}", self.color_name)
        }
    }

    pub fn to_spool(&self, external_id: &str, uid: &str) -> FilamentSpool {
        FilamentSpool {
            source: SpoolSource::FilaMan,
            external_id: external_id.into(),
            tag_uid: uid.into(),
            brand: self.brand.clone(),
            material_name: self.name.clone(),
            material_type: self.material.clone(),
            source_detail: "FilaMan · NFC".into(),
            color_name: self.color_name.clone(),
            colors: self.colors.clone(),
            nominal_weight_g: self.nominal,
            remaining_weight_g: self.remaining,
            empty_container_weight_g: self.empty,
            diameter_mm: self.diameter,
            length_m: self.length,
            nozzle_min_c: self.nozzle[0],
            nozzle_max_c: self.nozzle[1],
            bed_min_c: self.bed[0],
            bed_max_c: self.bed[1],
            drying_temperature_c: self.drying[0],
            drying_time_h: self.drying[1],
            additional_details: Vec::new(),
            product_reference: ProductReference::FilaMan {
                article_number: self.article.clone(),
                image_url: self.image.clone(),
            },
        }
    }
}

#[cfg(test)]
mod color_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tag_alpha_only_fills_a_matching_rgb_color() {
        let item = json!({
            "custom_fields": {"openprinttag_primary_rgba":"#F74E0280", "openprinttag_secondary_rgba":"#01020300",
                "openprinttag_additional_rgba":["#11223300"]},
            "filament":{"designation":"Sample", "colors":[
                {"position":2,"color":{"hex_code":"#010203FF"}},
                {"position":1,"color":{"hex_code":"#f74e02"}},
                {"position":3,"color":{"hex_code":"#112234"}}]}
        });
        assert_eq!(NativeDetails::parse(&item).unwrap().colors, [[247,78,2,128], [1,2,3,255], [17,34,52,255]]);
    }
}
