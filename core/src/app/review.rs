use super::*;
use serde_json::Value;

pub(super) struct Review {
    location: i32,
    revision: String,
    maker: Option<u64>,
    material: String,
}

pub(super) fn connect(controller: &Rc<RefCell<ReaderController>>) {
    let weak = Rc::downgrade(controller);
    controller.borrow().ui.unwrap().global::<ReaderState>().on_decide_import(move |id| {
        let Some(controller) = weak.upgrade() else { return };
        let mut c = controller.borrow_mut();
        let Some(review) = c.review.as_ref() else { return };
        if id == -2 {
            if let Some(maker) = review.maker {
                let material = review.material.clone();
                c.search_scan(maker, material);
            }
            return;
        }
        if id < 0 {
            c.close_review();
            c.cancel_import();
            return;
        }
        let location = review.location;
        let Some(decision) = super::match_choices::decision(&review.revision, id) else {
            return;
        };
        c.close_review();
        c.ui.unwrap().global::<ReaderState>().set_choosing_location(true);
        c.save_location(location, Some(decision));
    });
}

impl ReaderController {
    pub(super) fn close_review(&mut self) {
        if self.review.take().is_none() {
            return;
        }
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        state.set_reviewing(false);
        state.set_review_id(-1);
        state.set_candidates(ModelRc::default());
        state.set_wizard_step(0);
        self.wizard = None;
    }

    pub(super) fn open_review(&mut self, location: FilaManLocation, preview: Value) {
        let Some(spool) = self.pending_spool.as_ref() else { return };
        let Some(revision) = preview["revision"].as_str() else { return };
        let maker = preview["manufacturer_id"].as_u64();
        let window = self.ui.unwrap();
        let state = window.global::<ReaderState>();
        let colors = spool.colors.iter().map(|c| hex::encode_upper(c)).collect::<Vec<_>>().join("/");
        let code = match &spool.product_reference {
            ProductReference::Bambu { color_code, .. } => color_code.as_str(),
            _ => "",
        };
        state.set_review_scan(
            format!(
                "{} · {} {} · {} · {}",
                spool.display_name(),
                spool.color_name,
                code,
                colors,
                location.name
            )
            .into(),
        );
        state.set_review_search(maker.is_some());
        state.set_review_create(spool.diameter_mm.is_some());
        let choices = super::match_choices::choices(&preview, state.get_german());
        state.set_candidates(ModelRc::new(VecModel::from(choices)));
        self.review = Some(Review {
            location: location.id as i32,
            revision: revision.into(),
            maker,
            material: preview["material"].as_str().unwrap_or(&spool.material_type).into(),
        });
        self.armed_for_location = false;
        state.set_review_id(-1);
        state.set_reviewing(true);
    }
}
