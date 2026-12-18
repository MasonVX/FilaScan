use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct CatalogFilament {
    pub id: u64,
    pub maker: String,
    pub material: String,
    pub name: String,
    pub rgb: [u8; 3],
    pub weight: i32,
    pub image_url: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub filaments: Vec<CatalogFilament>,
    pub locations: Vec<(u64, String, Option<[u8; 7]>)>,
}

pub(super) fn label<'a>(item: &'a Value, path: &str) -> Option<&'a str> {
    item.pointer(path)?.as_str().map(str::trim).filter(|s| !s.is_empty())
}

pub(super) fn makers(data: &Value) -> Option<Vec<(u64, String, Vec<String>)>> {
    data.get("manufacturers")?
        .as_array()?
        .iter()
        .map(|item| {
            let id = label(item, "/value")?.parse::<u64>().ok().filter(|id| *id > 0)?;
            let materials = item
                .get("materials")?
                .as_array()?
                .iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect();
            Some((id, label(item, "/label")?.to_string(), materials))
        })
        .collect()
}

pub(super) fn filament(item: &Value, makers: &[(u64, String)]) -> Option<CatalogFilament> {
    let id = item.get("id")?.as_u64().filter(|id| *id > 0)?;
    let maker = label(item, "/manufacturer/name").map(String::from).or_else(|| {
        let id = item.get("manufacturer_id")?.as_u64()?;
        makers.iter().find(|(key, _)| *key == id).map(|(_, name)| name.clone())
    })?;
    let material = label(item, "/material_type")?.to_string();
    let name = label(item, "/designation")
        .or_else(|| label(item, "/name"))?
        .to_string();
    let mut rgb = [128; 3];
    if let Some(first) = item.get("colors").and_then(Value::as_array).and_then(|colors| {
        colors
            .iter()
            .min_by_key(|c| c.get("position").and_then(Value::as_u64).unwrap_or(u64::MAX))
    }) {
        if let Some(hex) = label(first, "/color/hex_code").map(|s| s.trim_start_matches('#')) {
            if matches!(hex.len(), 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                let _ = hex::decode_to_slice(&hex[..6], &mut rgb);
            }
        }
    }
    let weight = item
        .get("raw_material_weight_g")
        .and_then(Value::as_f64)
        .filter(|w| *w >= 1.0 && *w <= 100_000.0)
        .map(|w| (w + 0.5) as i32)
        .unwrap_or(1000);
    let image_url = [
        "/custom_fields/filament_image_url",
        "/image_url",
        "/custom_fields/bambu_shop_image_url",
    ]
    .iter()
    .filter_map(|path| label(item, path))
    .find(|url| {
        url.len() <= 512
            && !url.bytes().any(|b| b <= 32 || b == 127)
            && [
                "https://store.bblcdn.eu/",
                "https://store.bblcdn.com/",
                "https://files.openprinttag.org/",
            ]
            .iter()
            .any(|prefix| url.starts_with(prefix))
    })
    .map(String::from);
    Some(CatalogFilament {
        id,
        maker,
        material,
        name,
        rgb,
        weight,
        image_url,
    })
}

pub(super) fn uuid_valid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

pub(super) fn created_id(response: &Value) -> Option<u64> {
    match response.get("status")?.as_str()? {
        "created" | "existing" => response.get("spool_id")?.as_u64().filter(|id| *id > 0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn manufacturer_choices_preserve_filter_ids() {
        let data = json!({"manufacturers":[{"value":"82","label":"A","materials":["PLA"]},{"value":"3","label":"B","materials":["PETG"]}]});
        assert_eq!(
            makers(&data).unwrap(),
            [
                (82, "A".into(), vec!["PLA".into()]),
                (3, "B".into(), vec!["PETG".into()])
            ]
        );
        assert!(makers(&json!({"manufacturers":[{"value":"0","label":"A","materials":["PLA"]}]})).is_none());
    }

    #[test]
    fn catalog_uses_native_filament_fields() {
        let item = json!({
            "id": 8, "manufacturer_id": 3, "designation": "Forest",
            "material_type": "PLA", "raw_material_weight_g": 750,
            "colors": [
                {"position": 1, "color": {"hex_code": "#FFFFFF"}},
                {"position": 0, "color": {"hex_code": "#123456"}}
            ]
        });
        let result = filament(&item, &[(3, "Maker".into())]).unwrap();
        assert_eq!(result.maker, "Maker");
        assert_eq!(result.rgb, [0x12, 0x34, 0x56]);
        assert_eq!(result.weight, 750);
        assert!(filament(&item, &[]).is_none());
        let mut uncolored = item.clone();
        uncolored["colors"] = json!([]);
        assert_eq!(filament(&uncolored, &[(3, "Maker".into())]).unwrap().rgb, [128; 3]);
    }

    #[test]
    fn only_confirmed_new_or_retried_ids_can_be_written() {
        for status in ["created", "existing"] {
            assert_eq!(created_id(&json!({"status": status, "spool_id": 66})), Some(66));
        }
        for invalid in [
            json!({"status":"created","spool_id":0}),
            json!({"status":"existing"}),
            json!({"status":"pending","spool_id":66}),
            json!({"spool_id":66}),
        ] {
            assert_eq!(created_id(&invalid), None);
        }
    }

    #[test]
    fn request_id_requires_uuid_format() {
        assert!(uuid_valid("12345678-1234-1234-1234-123456789abc"));
        assert!(!uuid_valid("12345678-1234-1234-1234-123456789abz"));
    }
}
