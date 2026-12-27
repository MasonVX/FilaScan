use super::MatchChoice;
use alloc::{format, string::String, vec::Vec};
use serde_json::Value;

pub(super) fn choices(preview: &Value, german: bool) -> Vec<MatchChoice> {
    let t = |en: &'static str, de: &'static str| if german { de } else { en };
    preview["candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .take(5)
        .filter_map(|row| {
            let id = i32::try_from(row["filament_id"].as_u64()?).ok().filter(|id| *id > 0)?;
            let label = |key: &str| match key {
                "code" => t("Product code", "Produktcode"),
                "ids" => t("Material + variant", "Material + Variante"),
                "name" => "Name",
                "color" => t("Color", "Farbe"),
                "near" => t("Similar color", "Ähnliche Farbe"),
                "family" => t("Family", "Serie"),
                "variant" => t("Variant", "Variante"),
                "alpha" => t("Opacity", "Deckkraft"),
                "diameter" => t("Diameter", "Durchmesser"),
                _ => t("Colors", "Farben"),
            };
            let mut reason = String::from(label(row["reason"].as_str()?));
            for (index, diff) in row["differences"].as_array()?.iter().enumerate() {
                reason.push_str(if index == 0 { t(" · differs: ", " · abweichend: ") } else { ", " });
                reason.push_str(label(diff.as_str()?));
            }
            for key in ["codes", "colors"] {
                for part in row[key].as_array()? {
                    reason.push_str(" · ");
                    reason.push_str(part.as_str()?);
                }
            }
            Some(MatchChoice {
                id,
                name: format!("#{id} · {}", row["name"].as_str()?).into(),
                reason: reason.into(),
            })
        })
        .collect()
}

pub(super) fn decision(revision: &str, id: i32) -> Option<Value> {
    match id {
        0 => Some(serde_json::json!({"revision": revision, "create": true})),
        1.. => Some(serde_json::json!({"revision": revision, "filament_id": id})),
        _ => None,
    }
}
