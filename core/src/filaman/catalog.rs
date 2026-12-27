use alloc::{
    format,
    rc::Weak,
    string::{String, ToString},
    vec::Vec,
};
use edge_http::Method;
use serde_json::{Value, json};

use super::{
    ApiAuthentication, FilaManScope, FilaManService, HEARTBEAT_TIMEOUT, is_ineligible_location, parse_type2_uid,
    with_timeout,
};

#[path = "catalog_parse.rs"]
mod parse;
pub use parse::{Catalog, CatalogFilament};
use parse::{created_id, filament, label, uuid_valid};

const MAX_PAGES: u16 = 500;

impl FilaManService {
    pub fn can_create_spool(&self) -> bool {
        self.integration_enabled()
            && !self.is_offline()
            && self.can_write_tags()
            && self.plugin_features.get().is_some_and(|p| p.create_spool)
    }

    async fn catalog_pages<T>(
        &self,
        scope: &FilaManScope,
        resource: &str,
        filter: &str,
        session: &Weak<()>,
        mut project: impl FnMut(&Value) -> Option<T>,
    ) -> Result<Vec<T>, String> {
        let mut result = Vec::new();
        for page in 1..=MAX_PAGES {
            if session.strong_count() == 0 {
                return Err("Catalog closed".into());
            }
            let settings = self.settings_for_scope(scope)?;
            if !self.can_create_spool() {
                return Err("FilaMan spool creation unavailable".into());
            }
            let size = settings.spool_page_size;
            let path = format!("/{resource}?page={page}&page_size={size}{filter}");
            let response = with_timeout(
                HEARTBEAT_TIMEOUT,
                self.api_request_with_settings(&settings, Method::Get, &path, None, ApiAuthentication::DeviceToken),
            )
            .await
            .map_err(|_| "FilaMan catalog request timed out".to_string())??;
            self.settings_for_scope(scope)?;
            let total = response.get("total").and_then(Value::as_u64);
            let items = response
                .get("items")
                .and_then(Value::as_array)
                .ok_or_else(|| format!("Invalid FilaMan {resource} list"))?;
            result.extend(items.iter().filter_map(&mut project));
            let finished = total.map_or(items.len() < usize::from(size), |n| {
                u64::from(page) * u64::from(size) >= n
            });
            if finished {
                return Ok(result);
            }
            if items.is_empty() {
                return Err(format!("Incomplete FilaMan {resource} list"));
            }
        }
        Err(format!("FilaMan {resource} list exceeds catalog limit"))
    }

    pub async fn catalog_makers(
        &self,
        scope: &FilaManScope,
        session: &Weak<()>,
    ) -> Result<Vec<(u64, String, Vec<String>)>, String> {
        if let Some((owner, time, makers)) = self.catalog_cache.borrow().as_ref() {
            if owner == scope && time.elapsed().as_secs() < 120 {
                return Ok(makers.clone());
            }
        }
        let settings = self.settings_for_scope(scope)?;
        let result = with_timeout(
            HEARTBEAT_TIMEOUT,
            self.api_request_with_settings(
                &settings,
                Method::Get,
                "/devices/spool-scanner/catalog",
                None,
                ApiAuthentication::DeviceToken,
            ),
        )
        .await
        .map_err(|_| "FilaMan catalog request timed out".to_string())?;
        self.settings_for_scope(scope)?;
        match result {
            Ok(data) => {
                let makers = parse::makers(&data).ok_or("Invalid FilaMan manufacturer filters")?;
                *self.catalog_cache.borrow_mut() = Some((scope.clone(), super::Instant::now(), makers.clone()));
                Ok(makers)
            }
            Err(error) if error.contains("HTTP 404") || error.contains("HTTP 422") => {
                self.catalog_pages(scope, "manufacturers", "", session, |v| {
                    Some((
                        v.get("id")?.as_u64().filter(|id| *id > 0)?,
                        label(v, "/name")?.to_string(),
                        Vec::new(),
                    ))
                })
                .await
            }
            Err(error) => Err(error),
        }
    }

    pub async fn load_catalog(
        &self,
        scope: &FilaManScope,
        session: &Weak<()>,
        maker: (u64, String),
        material: &str,
    ) -> Result<Catalog, String> {
        let mut filter = format!("&sort_by=id&manufacturer_id={}", maker.0);
        if !material.is_empty() {
            filter.push_str("&type=");
            for b in material.bytes() {
                if b.is_ascii_alphanumeric() {
                    filter.push(b as char);
                } else {
                    filter.push_str(&format!("%{b:02X}"));
                }
            }
        }
        let filaments = self
            .catalog_pages(scope, "filaments", &filter, session, |v| {
                if v.get("manufacturer_id")?.as_u64()? != maker.0 {
                    return None;
                }
                filament(v, core::slice::from_ref(&maker))
            })
            .await?;
        let locations = self
            .catalog_pages(scope, "locations", "", session, |v| {
                if is_ineligible_location(v) {
                    return None;
                }
                Some((
                    v.get("id")?.as_u64().filter(|id| *id > 0)?,
                    label(v, "/name")?.to_string(),
                    label(v, "/identifier").and_then(parse_type2_uid),
                ))
            })
            .await?;
        self.settings_for_scope(scope)?;
        Ok(Catalog { filaments, locations })
    }

    pub async fn create_spool(
        &self,
        scope: &FilaManScope,
        filament_id: u64,
        location_id: u64,
        weight: i32,
        request_id: &str,
        uid: [u8; 7],
        previous_spool_id: Option<u64>,
    ) -> Result<(u64,bool), String> {
        let settings = self.settings_for_scope(scope)?;
        if !self.can_create_spool() {
            return Err("FilaMan spool creation unavailable".into());
        }
        if location_id == 0 || filament_id == 0 || !(1..=100_000).contains(&weight) || !uuid_valid(request_id) {
            return Err("Invalid spool creation request".into());
        }
        let mut payload = json!({"filament_id":filament_id, "location_id":location_id,
            "filament_weight_g":weight, "request_id":request_id, "chip_uid":hex::encode_upper(uid)});
        if let Some(source) = previous_spool_id {
            if !self.can_reuse_sticker() { return Err("Sticker reuse is unavailable".into()); }
            payload["previous_spool_id"] = json!(source);
        }
        let response = with_timeout(
            HEARTBEAT_TIMEOUT,
            self.api_post_with_settings(&settings, "/devices/spool-scanner/spools", &payload),
        )
        .await
        .map_err(|_| "FilaMan creation timed out; retry with the same request ID".to_string())??;
        self.settings_for_scope(scope)?;
        created_id(&response).map(|id| (id, response["status"] == "created")).ok_or_else(|| "Unconfirmed FilaMan spool creation".into())
    }
}
