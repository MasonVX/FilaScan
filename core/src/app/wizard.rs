use super::*;
use crate::filaman::{Catalog as FilamentCatalog, CatalogFilament};
use alloc::vec;

pub(super) struct Wizard {
    scope: FilaManScope,
    token: Rc<()>,
    catalog: Option<FilamentCatalog>,
    makers: Vec<(u64, String, Vec<String>)>,
    selected: usize,
    loaded_maker: Option<u64>,
    material: String,
    filament: Option<u64>,
    location: Option<u64>,
}

fn set_choices(state: &ReaderState, entries: Vec<WizardChoice>) {
    state.set_wizard_choices(ModelRc::new(VecModel::from(entries)));
}

fn choice(index: usize, name: &str, rgba: [u8; 4]) -> WizardChoice {
    WizardChoice {
        id: index as i32 + 1,
        name: name.into(),
        tint: super::spool_view::to_slint_color(rgba),
    }
}

impl Wizard {
    fn names(&self, step: i32) -> Vec<String> {
        if step == 1 {
            return self.makers.iter().map(|(_, name, _)| name.clone()).collect();
        }
        if !self.makers[self.selected].2.is_empty() {
            return self.makers[self.selected].2.clone();
        }
        let mut names = Vec::new();
        if let Some(catalog) = &self.catalog {
            for f in &catalog.filaments {
                let name = &f.material;
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
        }
        names.sort();
        names
    }

    fn matching(&self) -> Vec<&CatalogFilament> {
        let mut items: Vec<_> = self
            .catalog
            .iter()
            .flat_map(|c| c.filaments.iter())
            .filter(|f| f.material == self.material)
            .collect();
        items.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        items
    }

    fn show(&self, state: &ReaderState, step: i32) {
        state.set_wizard_notice("".into());
        match step {
            1 | 2 => set_choices(
                state,
                self.names(step)
                    .iter()
                    .enumerate()
                    .map(|(i, n)| choice(i, n, [0, 0, 0, 255]))
                    .collect(),
            ),
            3 => set_choices(
                state,
                self.matching()
                    .iter()
                    .enumerate()
                    .map(|(i, f)| choice(i, &f.name, f.rgba))
                    .collect(),
            ),
            5 => set_choices(
                state,
                self.catalog
                    .iter()
                    .flat_map(|c| c.locations.iter())
                    .enumerate()
                    .map(|(i, (_, n, _))| choice(i, n, [0, 0, 0, 255]))
                    .collect(),
            ),
            _ => {}
        }
        state.set_wizard_step(step);
    }
}

pub(super) fn connect(controller: &Rc<RefCell<ReaderController>>) {
    let window = controller.borrow().ui.unwrap();
    let state = window.global::<ReaderState>();
    let weak = Rc::downgrade(controller);
    state.on_start_spool_wizard(move || {
        let Some(controller) = weak.upgrade() else { return };
        let mut controller = controller.borrow_mut();
        if !controller.filaman.can_create_spool() || controller.nfc_session.is_some() {
            return;
        }
        controller.armed_for_location = false;
        let Some(scope) = controller.filaman.scope() else {
            return;
        };
        let window = controller.ui.unwrap();
        let state = window.global::<ReaderState>();
        let token = Rc::new(());
        controller.wizard = Some(Wizard {
            scope: scope.clone(),
            token: token.clone(),
            catalog: None,
            makers: Vec::new(),
            selected: 0,
            loaded_maker: None,
            material: String::new(),
            filament: None,
            location: None,
        });
        state.set_tag_dialog(false);
        state.set_spool_picker(false);
        state.set_wizard_weight(1000);
        state.set_wizard_manufacturer("".into());
        state.set_wizard_material("".into());
        state.set_wizard_filament("".into());
        state.set_wizard_location("".into());
        state.set_wizard_has_image(false);
        state.set_wizard_notice(
            controller
                .t("Loading manufacturers…", "Hersteller werden geladen…")
                .into(),
        );
        set_choices(&state, vec![]);
        state.set_wizard_step(1);
        let service = controller.filaman.clone();
        let weak = controller.self_ref.clone();
        let spawner = controller.framework.borrow().spawner;
        let session = Rc::downgrade(&token);
        let result = spawner.spawn_heap(async move {
            let result = service.catalog_makers(&scope, &session).await;
            let Some(token) = session.upgrade() else { return };
            let Some(controller) = weak.upgrade() else { return };
            let mut controller = controller.borrow_mut();
            if controller.filaman.scope().as_ref() != Some(&scope) || !controller.filaman.can_create_spool() {
                if controller.wizard.as_ref().is_some_and(|w| Rc::ptr_eq(&w.token, &token)) {
                    controller.wizard = None;
                    controller.ui.unwrap().global::<ReaderState>().set_wizard_step(0);
                }
                return;
            }
            let window = controller.ui.unwrap();
            let state = window.global::<ReaderState>();
            let Some(wizard) = controller.wizard.as_mut().filter(|w| Rc::ptr_eq(&w.token, &token)) else {
                return;
            };
            state.set_wizard_notice("".into());
            match result {
                Ok(makers) if makers.is_empty() => {
                    state.set_wizard_notice(
                        controller
                            .t(
                                "Add a filament and a storage location in FilaMan first.",
                                "Zuerst Filament und Lagerort in FilaMan anlegen.",
                            )
                            .into(),
                    );
                }
                Ok(makers) => {
                    wizard.makers = makers;
                    wizard.show(&state, 1);
                }
                Err(error) => {
                    controller.log_warn(&format!("FilaMan catalog failed: {error}"));
                    state.set_wizard_notice(
                        controller
                            .t(
                                "Could not load catalog. Check the FilaMan connection.",
                                "Katalog konnte nicht geladen werden. FilaMan-Verbindung prüfen.",
                            )
                            .into(),
                    );
                }
            }
        });
        if result.is_err() {
            controller.wizard = None;
            state.set_wizard_step(0);
        }
    });
    let weak = Rc::downgrade(controller);
    state.on_wizard_select(move |id| {
        let Some(controller) = weak.upgrade() else { return };
        let mut controller = controller.borrow_mut();
        let window = controller.ui.unwrap();
        let state = window.global::<ReaderState>();
        let Some(w) = controller.wizard.as_mut() else { return };
        match state.get_wizard_step() {
            1 | 2 if id > 0 => {
                let step = state.get_wizard_step();
                let Some(name) = w.names(step).get((id - 1) as usize).cloned() else {
                    return;
                };
                if step == 1 {
                    w.selected = (id - 1) as usize;
                    let maker = &w.makers[w.selected];
                    state.set_wizard_manufacturer(name.into());
                    if !maker.2.is_empty() || w.loaded_maker == Some(maker.0) {
                        w.show(&state, 2);
                    } else {
                        controller.load_maker(String::new());
                    }
                } else {
                    w.material = name.clone();
                    state.set_wizard_material(name.into());
                    if w.loaded_maker == Some(w.makers[w.selected].0) && !w.matching().is_empty() {
                        w.show(&state, 3);
                    } else {
                        let material = w.material.clone();
                        controller.load_maker(material);
                    }
                }
            }
            3 if id > 0 => {
                let Some(f) = w.matching().get((id - 1) as usize).copied() else {
                    return;
                };
                let (fid, name, rgba, url, token) = (f.id, f.name.clone(), f.rgba, f.image_url.clone(), w.token.clone());
                if state.get_reviewing() {
                    let Ok(id) = i32::try_from(fid) else { return };
                    state.set_review_name(format!("#{fid} · {name} · #{}", hex::encode_upper(rgba)).into());
                    state.set_review_id(id);
                    state.set_wizard_step(0);
                    controller.wizard = None;
                    return;
                }
                if w.filament != Some(fid) {
                    state.set_wizard_weight(f.weight.clamp(50, 100000));
                }
                w.filament = Some(fid);
                state.set_wizard_filament(name.into());
                state.set_wizard_tint(super::spool_view::to_slint_color(rgba));
                state.set_wizard_has_image(false);
                state.set_wizard_image(slint::Image::default());
                w.show(&state, 4);
                if let Some(url) = url {
                    let framework = controller.framework.clone();
                    let spawner = framework.borrow().spawner;
                    let weak = controller.self_ref.clone();
                    let _ = spawner.spawn_heap(async move {
                        let result = image_loader::load_product_image(framework, None, Some(&url)).await;
                        let Some(controller) = weak.upgrade() else { return };
                        let controller = controller.borrow();
                        if controller
                            .wizard
                            .as_ref()
                            .is_some_and(|w| Rc::ptr_eq(&w.token, &token) && w.filament == Some(fid))
                        {
                            if let Ok(image) = result {
                                let window = controller.ui.unwrap();
                                let state = window.global::<ReaderState>();
                                state.set_wizard_image(image.image);
                                state.set_wizard_has_image(true);
                            }
                        }
                    });
                }
            }
            4 if id == -1 => w.show(&state, 5),
            5 if id == -2 => {
                set_choices(&state, vec![]);
                state.set_wizard_step(6);
            }
            5 if id > 0 => {
                let Some((location, name, _)) = w.catalog.as_ref().and_then(|c| c.locations.get((id - 1) as usize))
                else {
                    return;
                };
                w.location = Some(*location);
                state.set_wizard_location(name.as_str().into());
                w.show(&state, 4);
            }
            _ => {}
        }
    });
    let weak = Rc::downgrade(controller);
    state.on_wizard_back(move || {
        let Some(controller) = weak.upgrade() else { return };
        let mut controller = controller.borrow_mut();
        let window = controller.ui.unwrap();
        let state = window.global::<ReaderState>();
        if state.get_creating_spool() {
            controller.back_from_creation();
            return;
        }
        let Some(w) = controller.wizard.as_mut() else { return };
        if state.get_reviewing() {
            controller.wizard = None;
            state.set_wizard_step(0);
            return;
        }
        match state.get_wizard_step() {
            2 => {
                w.token = Rc::new(());
                w.show(&state, 1);
            }
            3 => {
                w.token = Rc::new(());
                w.show(&state, 2);
            }
            4 => w.show(&state, 3),
            5 => w.show(&state, 4),
            6 => w.show(&state, 5),
            _ => {
                state.set_wizard_step(0);
                controller.wizard = None;
            }
        }
    });
    let weak = Rc::downgrade(controller);
    state.on_wizard_weight_change(move |delta| {
        let Some(controller) = weak.upgrade() else { return };
        let window = controller.borrow().ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_wizard_weight((state.get_wizard_weight() + delta).clamp(50, 100000));
    });
    let weak = Rc::downgrade(controller);
    state.on_wizard_create(move || {
        let Some(controller) = weak.upgrade() else { return };
        let mut controller = controller.borrow_mut();
        let window = controller.ui.unwrap();
        let state = window.global::<ReaderState>();
        if state.get_wizard_step() != 4 || !controller.filaman.can_create_spool() {
            return;
        }
        let Some(w) = controller.wizard.as_ref() else { return };
        if controller.filaman.scope().as_ref() != Some(&w.scope) {
            return;
        }
        let Some(filament) = w.filament else { return };
        let Some(location) = w.location else { return };
        let scope = w.scope.clone();
        controller.begin_creation(filament, location, state.get_wizard_weight(), scope);
    });
}

impl ReaderController {
    pub(super) fn search_scan(&mut self, maker: u64, material: String) {
        let Some(scope) = self.inventory_scope.clone() else { return };
        let name = self.pending_spool.as_ref().and_then(|s| s.brand.clone()).unwrap_or_default();
        self.wizard = Some(Wizard {
            scope, token: Rc::new(()), catalog: None, makers: vec![(maker, name, vec![])],
            selected: 0, loaded_maker: None, material: material.clone(), filament: None, location: None,
        });
        self.load_maker(material);
    }

    fn load_maker(&mut self, material: String) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_wizard_notice(self.t("Loading materials…", "Materialien werden geladen…").into());
        let step = if material.is_empty() { 2 } else { 3 };
        if step == 3 {
            state.set_wizard_notice(self.t("Loading filaments…", "Filamente werden geladen…").into());
        }
        state.set_wizard_step(step);
        let Some(w) = self.wizard.as_mut() else { return };
        let session = Rc::downgrade(&w.token);
        let scope = w.scope.clone();
        let weak = self.self_ref.clone();
        let service = self.filaman.clone();
        let spawner = self.framework.borrow().spawner;
        let id = w.makers[w.selected].0;
        let maker = (id, w.makers[w.selected].1.clone());
        if spawner
            .spawn_heap(async move {
                let result = service.load_catalog(&scope, &session, maker, &material).await;
                let (Some(controller), Some(token)) = (weak.upgrade(), session.upgrade()) else {
                    return;
                };
                let mut controller = controller.borrow_mut();
                let window = controller.ui.unwrap();
                let state = window.global::<ReaderState>();
                let Some(w) = controller.wizard.as_mut().filter(|w| Rc::ptr_eq(&w.token, &token)) else {
                    return;
                };
                match result {
                    Ok(catalog) if catalog.filaments.is_empty() || catalog.locations.is_empty() => {
                        state.set_wizard_notice(
                            controller
                                .t(
                                    "No filaments or storage locations available.",
                                    "Keine Filamente oder Lagerorte verfügbar.",
                                )
                                .into(),
                        );
                    }
                    Ok(catalog) => {
                        let location = catalog
                            .locations
                            .iter()
                            .find(|(id, _, _)| Some(*id) == w.location)
                            .unwrap_or(&catalog.locations[0]);
                        w.location = Some(location.0);
                        state.set_wizard_location(location.1.as_str().into());
                        w.loaded_maker = Some(id);
                        w.catalog = Some(catalog);
                        w.show(&state, step);
                    }
                    Err(error) => {
                        controller.log_warn(&format!("FilaMan materials failed: {error}"));
                        state.set_wizard_notice(
                            controller
                                .t(
                                    "Could not load materials. Go back and try again.",
                                    "Materialien nicht geladen. Zurückgehen und erneut versuchen.",
                                )
                                .into(),
                        );
                    }
                }
            })
            .is_err()
        {
            state.set_wizard_notice(
                self.t("Could not start request.", "Abfrage konnte nicht gestartet werden.")
                    .into(),
            );
        }
    }

    pub(super) fn wizard_back_from_tag(&mut self) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        if let Some(w) = &self.wizard {
            w.show(&state, 4);
        } else {
            state.set_wizard_step(0);
        }
    }

    pub(super) fn wizard_location_tag(&mut self, id: u64, uid: [u8; 7]) {
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        if !matches!(state.get_wizard_step(), 5 | 6) {
            return;
        }
        let Some(w) = self.wizard.as_mut() else { return };
        if let Some((_, name, _)) = w.catalog.as_ref().and_then(|c| {
            c.locations
                .iter()
                .find(|(location, _, tag)| *location == id && *tag == Some(uid))
        }) {
            w.location = Some(id);
            state.set_wizard_location(name.as_str().into());
            w.show(&state, 4);
        } else {
            state.set_wizard_notice(
                self.t(
                    "Location tag not assigned in this inventory.",
                    "Lagerort-Tag ist in diesem Bestand nicht zugeordnet.",
                )
                .into(),
            );
        }
    }
}
