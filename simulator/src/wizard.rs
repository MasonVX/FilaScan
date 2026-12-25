use super::*;

struct Filament {
    maker: &'static str,
    material: &'static str,
    color: &'static str,
    rgb: [u8; 3],
}

const CATALOG: &[Filament] = &[
    Filament {
        maker: "Prusament",
        material: "PLA",
        color: "Galaxy Black",
        rgb: [40, 43, 50],
    },
    Filament {
        maker: "Prusament",
        material: "PLA",
        color: "Galaxy Silver",
        rgb: [135, 140, 148],
    },
    Filament {
        maker: "Prusament",
        material: "PETG",
        color: "Prusa Orange",
        rgb: [245, 105, 25],
    },
    Filament {
        maker: "Bambu Lab",
        material: "PLA Basic",
        color: "Jade White",
        rgb: [245, 245, 235],
    },
    Filament {
        maker: "Bambu Lab",
        material: "PLA Basic",
        color: "Black",
        rgb: [30, 30, 30],
    },
    Filament {
        maker: "Bambu Lab",
        material: "PETG Basic",
        color: "Red",
        rgb: [205, 45, 45],
    },
    Filament {
        maker: "Polymaker",
        material: "PolyLite PLA",
        color: "Blue",
        rgb: [40, 90, 190],
    },
    Filament {
        maker: "Polymaker",
        material: "PolyLite PLA",
        color: "White",
        rgb: [235, 235, 230],
    },
];

pub fn sample_image(maker: &str, material: &str, color: &str) -> Option<slint::Image> {
    match (maker, material, color) {
        ("Prusament", "PLA", "Galaxy Black") => fixtures::spool_image(Spool::Prusament),
        ("Bambu Lab", "PLA Basic", "Black") => fixtures::spool_image(Spool::Bambu),
        _ => None,
    }
}

fn choices(entries: Vec<WizardChoice>) -> ModelRc<WizardChoice> {
    ModelRc::new(VecModel::from(entries))
}

fn choice(id: usize, name: &str, rgb: [u8; 3]) -> WizardChoice {
    WizardChoice {
        id: id as i32,
        name: name.into(),
        tint: slint::Color::from_rgb_u8(rgb[0], rgb[1], rgb[2]),
    }
}

fn manufacturers(s: &ReaderState) {
    let names = makers();
    s.set_wizard_choices(choices(
        names
            .iter()
            .enumerate()
            .map(|(i, n)| choice(i + 1, n, [0; 3]))
            .collect(),
    ));
    s.set_wizard_step(1);
}

fn makers() -> Vec<&'static str> {
    let mut names = Vec::new();
    for f in CATALOG {
        if !names.contains(&f.maker) {
            names.push(f.maker);
        }
    }
    names
}

fn material_names(s: &ReaderState) -> Vec<&'static str> {
    let mut names = Vec::new();
    for f in CATALOG
        .iter()
        .filter(|f| f.maker == s.get_wizard_manufacturer().as_str())
    {
        if !names.contains(&f.material) {
            names.push(f.material);
        }
    }
    names
}

fn materials(s: &ReaderState) {
    let names = material_names(s);
    s.set_wizard_choices(choices(
        names
            .iter()
            .enumerate()
            .map(|(i, n)| choice(i + 1, n, [0; 3]))
            .collect(),
    ));
    s.set_wizard_step(2);
}

fn matching(s: &ReaderState) -> Vec<&'static Filament> {
    CATALOG
        .iter()
        .filter(|f| {
            f.maker == s.get_wizard_manufacturer().as_str()
                && f.material == s.get_wizard_material().as_str()
        })
        .collect()
}

fn filaments(s: &ReaderState) {
    s.set_wizard_choices(choices(
        matching(s)
            .iter()
            .enumerate()
            .map(|(i, f)| choice(i + 1, f.color, f.rgb))
            .collect(),
    ));
    s.set_wizard_step(3);
}

fn locations(s: &ReaderState) {
    s.set_wizard_choices(choices(
        LOCATIONS
            .iter()
            .enumerate()
            .map(|(i, n)| choice(i, n, [0; 3]))
            .collect(),
    ));
    s.set_wizard_step(5);
}

pub fn connect_wizard(view: &AppWindow, model: &Rc<RefCell<Model>>) {
    let s = view.global::<ReaderState>();
    let weak = view.as_weak();
    let review_view = view.as_weak();
    s.on_decide_import(move |id| {
        let v = review_view.unwrap();
        let s = v.global::<ReaderState>();
        if id == -2 {
            s.set_wizard_manufacturer("Bambu Lab".into());
            s.set_wizard_material("PLA Basic".into());
            s.set_wizard_notice("".into());
            filaments(&s);
            return;
        }
        s.set_reviewing(false);
        s.set_wizard_step(0);
        let message = match match_choices::decision("demo", id) {
            None => Message("Import abgebrochen", "Import cancelled"),
            Some(_) if id == 0 => Message("Filament und Spule angelegt", "Filament and spool created"),
            Some(_) => Message("Spule angelegt", "Spool created"),
        };
        if id >= 0 { crate::printer::automatic(&s, 101); }
        s.set_status_text(message.text(s.get_german()).into());
    });
    s.on_start_spool_wizard(move || {
        let v = weak.unwrap();
        let s = v.global::<ReaderState>();
        if !s.get_can_create_spool() {
            return;
        }
        s.set_tag_dialog(false);
        s.set_spool_picker(false);
        s.set_wizard_weight(1000);
        s.set_wizard_location(LOCATIONS[0].into());
        s.set_wizard_manufacturer("".into());
        s.set_wizard_material("".into());
        s.set_wizard_filament("".into());
        manufacturers(&s);
    });
    let weak = view.as_weak();
    s.on_wizard_select(move |id| {
        let v = weak.unwrap();
        let s = v.global::<ReaderState>();
        match s.get_wizard_step() {
            1 if id > 0 => {
                if let Some(name) = makers().get((id - 1) as usize) {
                    s.set_wizard_manufacturer((*name).into());
                    materials(&s);
                }
            }
            2 if id > 0 => {
                let names = material_names(&s);
                if let Some(name) = names.get((id - 1) as usize) {
                    s.set_wizard_material((*name).into());
                    filaments(&s);
                }
            }
            3 if id > 0 => {
                if let Some(f) = matching(&s).get((id - 1) as usize) {
                    if s.get_reviewing() {
                        s.set_review_id(id);
                        s.set_review_name(format!("#{id} · {}", f.color).into());
                        s.set_wizard_step(0);
                        return;
                    }
                    let image = sample_image(f.maker, f.material, f.color);
                    s.set_wizard_has_image(image.is_some());
                    s.set_wizard_image(image.unwrap_or_default());
                    s.set_wizard_filament(f.color.into());
                    s.set_wizard_tint(slint::Color::from_rgb_u8(f.rgb[0], f.rgb[1], f.rgb[2]));
                    s.set_wizard_step(4);
                }
            }
            4 if id == -1 => locations(&s),
            5 if id == -2 => {
                s.set_wizard_choices(choices(vec![
                    choice(
                        1,
                        if s.get_german() {
                            "Test-Tag · Regal A2"
                        } else {
                            "Test tag · Regal A2"
                        },
                        [0; 3],
                    ),
                    choice(
                        2,
                        if s.get_german() {
                            "Test-Tag · Trockenbox 1"
                        } else {
                            "Test tag · Trockenbox 1"
                        },
                        [0; 3],
                    ),
                ]));
                s.set_wizard_step(6);
            }
            5 if id >= 0 && (id as usize) < LOCATIONS.len() => {
                s.set_wizard_location(LOCATIONS[id as usize].into());
                s.set_wizard_step(4);
            }
            6 if id == 1 || id == 2 => {
                s.set_wizard_location(LOCATIONS[if id == 1 { 0 } else { 2 }].into());
                s.set_wizard_step(4);
            }
            _ => {}
        }
    });
    let weak = view.as_weak();
    let back_model = model.clone();
    s.on_wizard_back(move || {
        let v = weak.unwrap();
        let s = v.global::<ReaderState>();
        if s.get_reviewing() { s.set_wizard_step(0); return; }
        if s.get_creating_spool() {
            back_model.borrow_mut().reset_session();
            s.set_creating_spool(false);
            s.set_tag_dialog(false);
            s.set_tag_can_confirm(false);
            s.set_wizard_step(4);
            return;
        }
        match s.get_wizard_step() {
            2 => manufacturers(&s),
            3 => materials(&s),
            4 => filaments(&s),
            5 => s.set_wizard_step(4),
            6 => locations(&s),
            _ => s.set_wizard_step(0),
        }
    });
    let weak = view.as_weak();
    s.on_wizard_weight_change(move |delta| {
        let v = weak.unwrap();
        let s = v.global::<ReaderState>();
        s.set_wizard_weight((s.get_wizard_weight() + delta).clamp(50, 100000));
    });
    let (weak, model) = (view.as_weak(), model.clone());
    s.on_wizard_create(move || {
        let v = weak.unwrap();
        let s = v.global::<ReaderState>();
        if s.get_wizard_step() != 4 || !s.get_can_create_spool() {
            return;
        }
        let Some(f) = matching(&s)
            .into_iter()
            .find(|f| f.color == s.get_wizard_filament().as_str())
        else {
            return;
        };
        let mut data = fixtures::spool_data(Spool::Bambu);
        data.source = crate::spool::SpoolSource::FilaMan;
        data.brand = Some(f.maker.into());
        data.material_name = f.material.into();
        data.material_type = f.material.into();
        data.color_name = f.color.into();
        data.colors = vec![[f.rgb[0], f.rgb[1], f.rgb[2], 255]];
        data.nominal_weight_g = Some(s.get_wizard_weight() as f64);
        data.remaining_weight_g = data.nominal_weight_g;
        data.empty_container_weight_g = None;
        data.length_m = None;
        data.diameter_mm = Some(1.75);
        data.product_reference = crate::spool::ProductReference::FilaMan {
            article_number: None,
            image_url: None,
        };
        data.external_id.clear();
        data.tag_uid.clear();
        data.additional_details.clear();
        data.source_detail = "FilaMan".into();
        data.nozzle_min_c = None;
        data.nozzle_max_c = None;
        data.bed_min_c = None;
        data.bed_max_c = None;
        data.drying_temperature_c = None;
        data.drying_time_h = None;
        let location = LOCATIONS
            .iter()
            .position(|n| *n == s.get_wizard_location().as_str())
            .unwrap_or(0) as i32
            + 1;
        model.borrow_mut().stage_spool(data, location);
        s.set_wizard_step(0);
        s.set_tag_dialog(true);
        s.set_tag_can_confirm(false);
        let label = if s.get_german() { "Neue Spule" } else { "New spool" };
        s.set_tag_target(format!("{label} · {} {} · {}", f.maker, f.material, f.color).into());
        scan(&s, &mut model.borrow_mut());
    });
}
