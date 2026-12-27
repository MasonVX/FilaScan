use alloc::{format, string::String, vec::Vec};

use slint::{Color, ModelRc, VecModel};

use super::{ReaderState, SpoolDetail};
use crate::spool::{FilamentSpool, ProductReference, SpoolSource};

pub fn render(state: &ReaderState, spool: &FilamentSpool, german: bool) {
    state.set_material_name(spool.display_name().into());
    let detail = if spool.material_type.is_empty() {
        spool.source_detail.clone()
    } else {
        format!("{} · {}", spool.material_type, spool.source_detail)
    };
    state.set_material_detail(detail.into());
    state.set_color_code(spool.colors.first().map(color_code).unwrap_or_default().into());
    let bambu_color_code = match &spool.product_reference {
        ProductReference::Bambu { color_code, .. } => color_code.as_str(),
        ProductReference::OpenPrintTag { .. } => "",
        ProductReference::FilaMan { .. } => "",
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
    state.set_external_id(spool.external_id.as_str().into());
    state.set_tag_uid(spool.tag_uid.as_str().into());
    state.set_spool_details(detail_rows(spool, german));
}

fn color_code(color: &[u8; 4]) -> String {
    format!("#{}", hex::encode_upper(color))
}

fn detail_rows(spool: &FilamentSpool, german: bool) -> ModelRc<SpoolDetail> {
    let mut rows = Vec::new();
    let mut add = |en, de, value: &str| {
        if !value.is_empty() {
            rows.push(SpoolDetail { label: text(german, en, de).into(), value: value.into() });
        }
    };
    if let Some(brand) = &spool.brand {
        add("Brand", "Hersteller", brand);
    }
    for color in &spool.colors {
        let mut value = color_code(color);
        if color[3] < 255 {
            let percent = (u16::from(color[3]) * 100 + 127) / 255;
            value.push_str(&format!(" · {} {percent} %", text(german, "Opacity", "Deckkraft")));
        }
        add("Color (RGBA)", "Farbe (RGBA)", &value);
    }
    if let Some(g) = spool.nominal_weight_g {
        add("Full weight", "Füllgewicht", &format!("{g:.0} g"));
    }
    if let Some(g) = spool.remaining_weight_g {
        add("Remaining", "Restmenge", &format!("{g:.0} g"));
    }
    if let Some(g) = spool.empty_container_weight_g {
        add("Empty spool", "Leerspule", &format!("{g:.0} g"));
    }
    if let Some(mm) = spool.diameter_mm {
        add("Diameter", "Durchmesser", &format!("{mm:.2} mm"));
    }
    if let Some(m) = spool.length_m {
        add("Length", "Länge", &format!("{m:.0} m"));
    }
    match &spool.product_reference {
        ProductReference::Bambu { color_code, detailed_filament_type, production_date, .. } => {
            add("Bambu color", "Bambu-Farbe", color_code);
            add("Tag type", "Tag-Typ", detailed_filament_type);
            add("Produced", "Produktion", production_date);
        }
        ProductReference::OpenPrintTag { brand_uuid, material_uuid, gtin, ndef_uri, .. } => {
            if let Some(gtin) = gtin {
                add("GTIN", "GTIN", &format!("{gtin}"));
            }
            if let Some(uuid) = brand_uuid {
                add("Brand UUID", "Marken-UUID", &crate::spool::format_uuid(*uuid));
            }
            if let Some(uuid) = material_uuid {
                add("Material UUID", "Material-UUID", &crate::spool::format_uuid(*uuid));
            }
            if let Some(uri) = ndef_uri {
                add("NDEF URI", "NDEF-URI", uri);
            }
        }
        ProductReference::FilaMan { article_number, .. } => {
            if let Some(number) = article_number {
                add("Article number", "Artikelnummer", number);
            }
        }
    }
    for detail in &spool.additional_details {
        add("Additional info", "Zusatzinfo", detail);
    }
    ModelRc::new(VecModel::from(rows))
}

fn physical_parameters(spool: &FilamentSpool, german: bool) -> String {
    let mut values = Vec::new();
    if spool.source == SpoolSource::FilaMan {
        if let Some(weight) = spool.remaining_weight_g {
            values.push(format!("{} {weight:.0} g", text(german, "Remaining", "Rest")));
        } else if let Some(weight) = spool.nominal_weight_g {
            values.push(format!("{} {weight:.0} g", text(german, "Full", "Voll")));
        }
    } else if let Some(weight) = spool.remaining_weight_g.or(spool.nominal_weight_g) {
        values.push(format!("{weight:.0} g"));
    }
    if let Some(diameter) = spool.diameter_mm {
        values.push(format!("Ø {diameter:.2} mm"));
    }
    if spool.source == SpoolSource::FilaMan {
        return values.join(" · ");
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
        (Some(minimum), Some(maximum)) if minimum != maximum => values.push(format!("{} {minimum:.0}–{maximum:.0} °C", text(german, "Nozzle", "Düse"))),
        (Some(value), _) | (_, Some(value)) => values.push(format!("{} {value:.0} °C", text(german, "Nozzle", "Düse"))),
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

pub(super) fn to_slint_color([red, green, blue, alpha]: [u8; 4]) -> Color {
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
