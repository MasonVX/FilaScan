use alloc::{format, string::String, vec::Vec};

use slint::Color;

use super::ReaderState;
use crate::spool::{FilamentSpool, ProductReference, SpoolSource};

pub fn render(state: &ReaderState, spool: &FilamentSpool, german: bool) {
    state.set_material_name(spool.display_name().into());
    state.set_material_detail(format!("{} · {}", spool.material_type, spool.source_detail).into());
    let color_code = |color: &[u8; 4]| format!("#{}", hex::encode_upper(color));
    state.set_color_code(spool.colors.first().map(color_code).unwrap_or_default().into());
    state.set_secondary_color_code(spool.colors.get(1).map(color_code).unwrap_or_default().into());
    let bambu_color_code = match &spool.product_reference {
        ProductReference::Bambu { color_code, .. } => color_code.as_str(),
        ProductReference::OpenPrintTag { .. } => "",
    };
    state.set_bambu_color_code(bambu_color_code.into());
    state.set_show_bambu_color_code(spool.source == SpoolSource::BambuLab && !bambu_color_code.is_empty());
    let color_name = if spool.color_name.is_empty() && !spool.colors.is_empty() {
        approximate_color_name(spool.primary_color(), german)
    } else {
        spool.color_name.clone()
    };
    state.set_color_name(color_name.into());
    state.set_primary_color(to_slint_color(spool.primary_color()));
    state.set_has_secondary_color(spool.colors.len() > 1);
    if let Some(color) = spool.colors.get(1) {
        state.set_secondary_color(to_slint_color(*color));
    }
    state.set_physical_parameters(physical_parameters(spool, german).into());
    state.set_temperature_parameters(temperature_parameters(spool, german).into());
    state.set_drying_parameters(drying_parameters(spool, german).into());
    state.set_production_parameters(spool.additional_details.join(" · ").into());
    state.set_identifier_parameters(
        format!(
            "{} {} · Tag UID {}",
            text(german, "External ID", "Externe ID"),
            spool.external_id,
            spool.tag_uid
        )
        .into(),
    );
}

fn physical_parameters(spool: &FilamentSpool, german: bool) -> String {
    let mut values = Vec::new();
    if let Some(weight) = spool.remaining_weight_g.or(spool.nominal_weight_g) {
        values.push(format!("{weight:.0} g"));
    }
    if let Some(diameter) = spool.diameter_mm {
        values.push(format!("Ø {diameter:.2} mm"));
    }
    if let Some(length) = spool.length_m {
        values.push(format!("{length:.0} m"));
    }
    if let Some(empty_weight) = spool.empty_container_weight_g {
        values.push(format!("{} {empty_weight:.0} g", text(german, "empty", "leer")));
    }
    values.join(" · ")
}

fn temperature_parameters(spool: &FilamentSpool, german: bool) -> String {
    let mut values = Vec::new();
    match (spool.nozzle_min_c, spool.nozzle_max_c) {
        (Some(minimum), Some(maximum)) => values.push(format!("{} {minimum:.0}–{maximum:.0} °C", text(german, "Nozzle", "Düse"))),
        (Some(value), None) | (None, Some(value)) => values.push(format!("{} {value:.0} °C", text(german, "Nozzle", "Düse"))),
        (None, None) => {}
    }
    match (spool.bed_min_c, spool.bed_max_c) {
        (Some(minimum), Some(maximum)) if minimum != maximum => values.push(format!("{} {minimum:.0}–{maximum:.0} °C", text(german, "Bed", "Bett"))),
        (Some(value), _) | (_, Some(value)) => values.push(format!("{} {value:.0} °C", text(german, "Bed", "Bett"))),
        (None, None) => {}
    }
    values.join(" · ")
}

fn drying_parameters(spool: &FilamentSpool, german: bool) -> String {
    match (spool.drying_temperature_c, spool.drying_time_h) {
        (Some(temperature), Some(hours)) => {
            format!("{} {temperature:.0} °C / {hours:.1} h", text(german, "Dry", "Trocknen"))
        }
        (Some(temperature), None) => format!("{} {temperature:.0} °C", text(german, "Dry", "Trocknen")),
        (None, Some(hours)) => format!("{} {hours:.1} h", text(german, "Dry", "Trocknen")),
        (None, None) => String::new(),
    }
}

fn text(german: bool, english: &'static str, german_text: &'static str) -> &'static str {
    if german { german_text } else { english }
}

fn to_slint_color([red, green, blue, alpha]: [u8; 4]) -> Color {
    Color::from_argb_u8(alpha, red, green, blue)
}

fn approximate_color_name([red, green, blue, alpha]: [u8; 4], german: bool) -> String {
    const PALETTE: [([u8; 3], &str, &str); 26] = [
        ([0, 0, 0], "Black", "Schwarz"),
        ([54, 69, 79], "Charcoal", "Anthrazit"),
        ([75, 75, 75], "Dark gray", "Dunkelgrau"),
        ([128, 128, 128], "Gray", "Grau"),
        ([195, 195, 195], "Light gray", "Hellgrau"),
        ([255, 255, 255], "White", "Weiß"),
        ([220, 35, 45], "Red", "Rot"),
        ([125, 20, 25], "Dark red", "Dunkelrot"),
        ([255, 125, 20], "Orange", "Orange"),
        ([120, 70, 35], "Brown", "Braun"),
        ([225, 198, 153], "Beige", "Beige"),
        ([245, 215, 40], "Yellow", "Gelb"),
        ([212, 175, 55], "Gold", "Gold"),
        ([130, 230, 35], "Lime", "Limettengrün"),
        ([30, 160, 70], "Green", "Grün"),
        ([0, 90, 45], "Dark green", "Dunkelgrün"),
        ([128, 128, 25], "Olive", "Olivgrün"),
        ([55, 185, 170], "Turquoise", "Türkis"),
        ([0, 190, 220], "Cyan", "Cyan"),
        ([100, 180, 240], "Light blue", "Hellblau"),
        ([40, 90, 210], "Blue", "Blau"),
        ([20, 40, 100], "Navy", "Marineblau"),
        ([105, 55, 150], "Purple", "Purpur"),
        ([150, 70, 205], "Violet", "Violett"),
        ([220, 40, 180], "Magenta", "Magenta"),
        ([240, 140, 180], "Pink", "Rosa"),
    ];

    let mut closest = PALETTE[0];
    let mut closest_distance = u64::MAX;
    for entry in PALETTE {
        let red_delta = red as i32 - entry.0[0] as i32;
        let green_delta = green as i32 - entry.0[1] as i32;
        let blue_delta = blue as i32 - entry.0[2] as i32;
        let distance = (3 * red_delta * red_delta + 4 * green_delta * green_delta + 2 * blue_delta * blue_delta) as u64;
        if distance < closest_distance {
            closest = entry;
            closest_distance = distance;
        }
    }

    let name = if german { closest.2 } else { closest.1 };
    if alpha < 64 {
        String::from("Transparent")
    } else if alpha < 230 {
        if german {
            format!("Transparentes {name}")
        } else {
            format!("Translucent {name}")
        }
    } else {
        String::from(name)
    }
}
