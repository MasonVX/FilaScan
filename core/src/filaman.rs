use alloc::{
    boxed::Box,
    ffi::CString,
    format,
    rc::Rc,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use core::{
    cell::{Cell, RefCell},
    net::{IpAddr, Ipv4Addr, SocketAddr},
};

use edge_http::{Method, io::client::Connection};
use edge_nal_embassy::{Tcp, TcpBuffers};
use embassy_net::IpAddress;
use embassy_time::{Duration, Instant, Timer, with_timeout};
use embedded_io_async::{Read, Write};
use esp_mbedtls::{Certificates, TlsVersion, X509};
use framework::{framework::Framework, utils::SpawnerHeapExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    diagnostics::LogBuffer,
    filaman_details::NativeDetails,
    spool::{FilamentSpool, ProductReference, SpoolSource},
};

mod catalog;
mod printer;
mod mode;
mod import_payload;
mod offline;
mod web_write;
pub(crate) mod web_protocol;

pub use catalog::{Catalog, CatalogFilament};
use mode::PluginFeatures;

use offline::{CachedSpool, OfflineState, PendingBinding, PendingMove, PreparedQueue};

// The SD card is mounted without long-file-name support. Keep every path
// component within the FAT 8.3 limits, including the three-character suffix.
const SETTINGS_PATH: &str = "/filascan/filaman/settings.jsn";
const INVENTORY_PATH: &str = "/filascan/filaman/invent.jsn";
const QUEUE_PATHS: [&str; 2] = ["/filascan/filaman/queue.jsn", "/filascan/filaman/queue2.jsn"];
const MAX_RESPONSE_BYTES: usize = 256 * 1024;
const CONNECTION_POLL_INTERVAL: Duration = Duration::from_millis(250);
const CONNECTION_RETRY_INTERVAL: Duration = Duration::from_secs(5);
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(60);
const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(20);
const INVENTORY_REFRESH_HEARTBEATS: u16 = 15;
const MAX_INVENTORY_SPOOLS: u16 = 5000;
// During refresh the ESP holds both snapshots and their JSON in memory.
const MAX_CACHED_DETAILS: usize = 128;
const MAX_SPOOL_PAGE_SIZE: u16 = 50;

const fn default_spool_page_size() -> u16 {
    10
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FilaManSettings {
    pub enabled: bool,
    pub base_url: String,
    pub device_token: String,
    pub ca_certificate_pem: String,
    #[serde(default = "default_spool_page_size")]
    pub spool_page_size: u16,
}

impl Default for FilaManSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            base_url: String::new(),
            device_token: String::new(),
            ca_certificate_pem: String::new(),
            spool_page_size: default_spool_page_size(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct FilaManScope([u8; 32]);

impl FilaManScope {
    fn from_settings(settings: &FilaManSettings) -> Option<Self> {
        device_id_from_token(&settings.device_token)?;
        if settings.base_url.is_empty() {
            return None;
        }
        let mut digest = Sha256::new();
        digest.update(settings.base_url.trim_end_matches('/').as_bytes());
        digest.update([0]);
        digest.update(settings.device_token.as_bytes());
        Some(Self(digest.finalize().into()))
    }
}

#[derive(Clone, Debug, Default)]
pub struct FilaManStatus {
    pub state: String,
    pub mode: &'static str,
    pub busy: bool,
    pub registered: bool,
    pub device_id: Option<u64>,
    pub device_name: Option<String>,
    pub offline: bool,
    pub cached_spools: usize,
    pub cached_locations: usize,
    pub pending_operations: usize,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct FilaManLocation {
    pub id: u64,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_uid: Option<[u8; 7]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spool_count: Option<u64>,
}

#[derive(Debug)]
pub enum SpoolRegistration {
    Archived(u64),
    Existing {
        spool_id: u64,
        location_id: Option<u64>,
        location_name: Option<String>,
        locations: Vec<FilaManLocation>,
        offline: bool,
    },
    New {
        locations: Vec<FilaManLocation>,
        offline: bool,
        inventory_known: bool,
    },
    Pending {
        location_id: u64,
        location_name: String,
        locations: Vec<FilaManLocation>,
    },
}

#[derive(Debug)]
pub struct ArchiveOutcome {
    pub spool_id: u64,
}

pub enum TagBindingOutcome {
    Assigned,
    Queued(String),
    RetryRequired(String),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct ExistingSpool {
    id: u64,
    location_id: Option<u64>,
}

#[derive(Debug)]
pub enum StorageOutcome {
    Review(Value),
    Applied {
        created: bool,
        spool_id: u64,
        location_id: u64,
        location_name: String,
    },
    Queued {
        location_id: u64,
        location_name: String,
    },
}

pub struct NativeSpool {
    pub name: Option<String>,
    pub details: Option<Box<NativeDetails>>,
    pub external_id: String,
    pub registration: SpoolRegistration,
}

pub struct SpoolChoicePage {
    pub spools: Vec<(u64, Option<String>)>,
    pub has_next: bool,
}

pub struct FilaManService {
    web_busy: Cell<bool>,
    catalog_cache: RefCell<Option<(FilaManScope, Instant, Vec<(u64, String, Vec<String>)>)>>,
    web_request: RefCell<Option<web_write::WebRequest>>,
    framework: Rc<RefCell<Framework>>,
    diagnostics: Rc<RefCell<LogBuffer>>,
    settings: RefCell<FilaManSettings>,
    state: RefCell<String>,
    device_name: RefCell<Option<String>>,
    busy: Cell<bool>,
    heartbeat_succeeded: Cell<bool>,
    heartbeat_failure_active: Cell<bool>,
    heartbeat_denied: Cell<bool>,
    plugin_features: Cell<Option<PluginFeatures>>,
    plugin_version: RefCell<Option<String>>,
    offline: OfflineState,
    inventory_refresh_ticks: Cell<u16>,
    last_inventory_refresh: Cell<Option<Instant>>,
    sdcard_available: bool,
}

impl FilaManService {
    pub fn new(framework: Rc<RefCell<Framework>>, diagnostics: Rc<RefCell<LogBuffer>>, sdcard_available: bool) -> Rc<Self> {
        Rc::new(Self {
            web_busy: Cell::new(false),
            catalog_cache: RefCell::new(None),
            web_request: RefCell::new(None),
            framework,
            diagnostics,
            settings: RefCell::new(FilaManSettings::default()),
            state: RefCell::new("Not configured".to_string()),
            device_name: RefCell::new(None),
            busy: Cell::new(false),
            heartbeat_succeeded: Cell::new(false),
            heartbeat_failure_active: Cell::new(false),
            heartbeat_denied: Cell::new(false),
            plugin_features: Cell::new(None),
            plugin_version: RefCell::new(None),
            offline: OfflineState::new(),
            inventory_refresh_ticks: Cell::new(0),
            last_inventory_refresh: Cell::new(None),
            sdcard_available,
        })
    }

    pub fn settings(&self) -> FilaManSettings {
        self.settings.borrow().clone()
    }

    pub fn scope(&self) -> Option<FilaManScope> {
        FilaManScope::from_settings(&self.settings.borrow())
    }

    pub fn plugin_version(&self) -> Option<String> {
        self.plugin_version.borrow().clone()
    }

    pub fn status(&self) -> FilaManStatus {
        let settings = self.settings.borrow();
        let device_id = device_id_from_token(&settings.device_token);
        let offline = self.offline.status();
        FilaManStatus {
            state: self.state.borrow().clone(),
            mode: self.integration_mode(),
            busy: self.busy.get(),
            registered: device_id.is_some(),
            device_id,
            device_name: self.device_name.borrow().clone(),
            offline: self.is_offline(),
            cached_spools: offline.cached_spools,
            cached_locations: offline.cached_locations,
            pending_operations: offline.pending_operations,
        }
    }

    pub fn integration_enabled(&self) -> bool {
        let settings = self.settings.borrow();
        settings.enabled && !settings.device_token.is_empty()
    }

    pub fn integration_mode(&self) -> &'static str {
        if !self.integration_enabled() {
            "disabled"
        } else {
            self.plugin_features.get().map_or("checking", PluginFeatures::label)
        }
    }

    pub fn pending_count(&self) -> usize {
        self.offline.status().pending_operations
    }

    pub fn has_inventory(&self) -> bool {
        self.offline.has_inventory()
    }

    pub fn can_queue_location(&self) -> bool {
        self.sdcard_available && self.offline.status().cached_locations > 0
    }

    pub fn plugin_moves(&self) -> bool {
        self.plugin_features.get().is_some_and(|plugin| plugin.move_location)
    }

    pub fn has_network(&self) -> bool {
        let stack = self.framework.borrow().stack;
        stack.is_link_up() && stack.config_v4().is_some()
    }

    pub fn inventory_counts(&self) -> Option<(usize, usize)> {
        self.offline.has_inventory().then(|| {
            let status = self.offline.status();
            (status.cached_spools, status.cached_locations)
        })
    }

    // A cached snapshot loaded after reboot has no known refresh time.
    pub fn inventory_sync_minutes(&self) -> Option<u64> {
        self.last_inventory_refresh.get().map(|time| (Instant::now() - time).as_secs() / 60)
    }

    pub fn checking_connection(&self) -> bool {
        !self.heartbeat_succeeded.get() && !self.heartbeat_failure_active.get()
    }

    pub fn access_denied(&self) -> bool {
        self.heartbeat_failure_active.get() && self.heartbeat_denied.get()
    }

    pub fn can_import(&self) -> bool {
        self.integration_enabled() && self.plugin_features.get().is_some_and(|plugin| plugin.import && plugin.import_review)
    }

    pub fn can_auto_assign(&self) -> bool {
        self.integration_enabled() && !self.is_offline() && self.plugin_features.get().is_some_and(|p| p.auto_assign)
    }

    // A scan is time-sensitive. Never replay it from the offline queue.
    pub async fn auto_assign_scan(&self, scope: &FilaManScope, spool_id: u64) {
        let Ok(settings) = self.settings_for_scope(scope) else { return };
        if !self.can_auto_assign() {
            return;
        }
        let path = format!("/devices/spool-scanner/spools/{spool_id}/auto-assign");
        match self.api_post_with_settings(&settings, &path, &json!({})).await {
            Ok(reply) if reply.get("armed").and_then(Value::as_bool) == Some(true) => {
                self.log_info(&format!("FilaMan auto-assignment armed for spool #{spool_id}"));
            }
            Ok(_) => self.log_info(&format!("FilaMan auto-assignment not armed for spool #{spool_id}")),
            Err(error) => self.log_warn(&format!("FilaMan auto-assignment for spool #{spool_id} failed: {error}")),
        }
    }

    pub fn can_archive(&self) -> bool {
        self.integration_enabled() && self.plugin_features.get().is_some_and(|plugin| plugin.archive)
    }

    pub fn can_reuse_sticker(&self) -> bool {
        self.can_write_tags() && !self.is_offline() && self.plugin_features.get().is_some_and(|p| p.sticker_reuse)
    }

    pub fn can_clear_sticker(&self) -> bool {
        self.can_reuse_sticker() && self.plugin_features.get().is_some_and(|p| p.sticker_clear)
    }

    pub fn can_write_tags(&self) -> bool {
        self.integration_enabled() && self.plugin_features.get().is_some_and(|plugin| plugin.tag_binding)
    }

    pub fn is_offline(&self) -> bool {
        self.integration_enabled() && self.use_offline_inventory()
    }

    fn use_offline_inventory(&self) -> bool {
        !self.has_network() || !self.heartbeat_succeeded.get() || self.heartbeat_failure_active.get()
    }

    pub async fn load_from_sd(&self) {
        if !self.sdcard_available {
            self.log_warn("FilaMan offline data cannot be persisted because no SD card is installed");
            return;
        }
        let file_store = self.framework.borrow().file_store();
        let result = file_store.lock().await.read_file_bytes(SETTINGS_PATH).await;
        if let Ok(bytes) = result {
            match serde_json::from_slice::<FilaManSettings>(&bytes) {
                Ok(settings) if validate_settings(&settings).is_ok() => {
                    let configured = settings.enabled && !settings.device_token.is_empty();
                    *self.settings.borrow_mut() = settings;
                    *self.state.borrow_mut() = if configured { "Ready" } else { "Disabled" }.to_string();
                    self.log_info("FilaMan settings loaded from SD card");
                }
                _ => self.log_warn("Ignoring invalid cached FilaMan settings"),
            }
        }

        if let Ok(bytes) = file_store.lock().await.read_file_bytes(INVENTORY_PATH).await {
            match self.offline.load_inventory(bytes) {
                Ok(status) => self.log_info(&format!(
                    "FilaMan offline inventory loaded from SD card: {} spools, {} locations",
                    status.cached_spools, status.cached_locations
                )),
                _ => self.log_warn("Ignoring invalid cached FilaMan inventory"),
            }
        }

        let scope = self.scope();
        if self.offline.has_different_inventory(scope.as_ref()) {
            self.offline.clear_inventory();
        }
        self.plugin_features.set(scope.as_ref().and_then(|scope| self.offline.plugin_features(scope)));
        *self.plugin_version.borrow_mut() = scope.as_ref().and_then(|scope| self.offline.plugin_version(scope));

        for (slot, path) in QUEUE_PATHS.iter().enumerate() {
            if let Ok(bytes) = file_store.lock().await.read_file_bytes(path).await {
                if let Err(error) = self.offline.load_queue(bytes, slot) {
                    self.log_warn(&format!("Ignoring invalid FilaMan offline queue at {path}: {error}"));
                }
            }
        }
        let count = self.offline.status().pending_operations;
        if count > 0 {
            self.log_info(&format!("FilaMan offline queue loaded from SD card: {count} pending operations"));
        }
        let legacy = self.offline.unscoped_operation_count();
        if legacy > 0 {
            self.log_warn(&format!("Holding {legacy} legacy FilaMan queue operation(s) without a registration; scan again to confirm"));
        }
    }

    pub fn start_heartbeat(self: &Rc<Self>) -> Result<(), String> {
        let service = self.clone();
        let spawner = self.framework.borrow().spawner;
        spawner
            .spawn_heap(async move {
                let mut previous_ip = None;
                let mut next_heartbeat = Instant::now();
                let mut next_sync = Instant::now();
                loop {
                    let ip = service.local_ipv4_address();
                    if ip != previous_ip {
                        previous_ip = ip.clone();
                        service.heartbeat_succeeded.set(false);
                        service.heartbeat_failure_active.set(false);
                        service.heartbeat_denied.set(false);
                        next_heartbeat = Instant::now();
                    }
                    if ip.is_some() && Instant::now() >= next_heartbeat {
                        if service.send_heartbeat_if_ready().await {
                            next_heartbeat = Instant::now() + if service.heartbeat_failure_active.get() {
                                CONNECTION_RETRY_INTERVAL
                            } else {
                                HEARTBEAT_INTERVAL
                            };
                            next_sync = Instant::now() + CONNECTION_RETRY_INTERVAL;
                        }
                    }
                    if !service.use_offline_inventory()
                        && !service.busy.get()
                        && Instant::now() >= next_sync
                        && service.has_syncable_offline_work()
                    {
                        service.run_online_maintenance(false).await;
                        next_sync = Instant::now() + CONNECTION_RETRY_INTERVAL;
                    }
                    Timer::after(CONNECTION_POLL_INTERVAL).await;
                }
            })
            .map_err(|_| "Could not start FilaMan heartbeat task".to_string())
    }

    async fn send_heartbeat_if_ready(&self) -> bool {
        let settings = self.settings.borrow().clone();
        if settings.base_url.is_empty() || device_id_from_token(&settings.device_token).is_none() {
            return false;
        }
        let Some(ip_address) = self.local_ipv4_address() else {
            return false;
        };
        if self.busy.replace(true) {
            return false;
        }

        let result = with_timeout(
            HEARTBEAT_TIMEOUT,
            self.api_post("/devices/heartbeat", &json!({ "ip_address": ip_address })),
        )
        .await;
        let error = match result {
            Ok(Ok(response)) if response.get("status").and_then(Value::as_str) == Some("ok") => {
                let recovered = self.heartbeat_failure_active.replace(false);
                self.heartbeat_denied.set(false);
                let first_success = !self.heartbeat_succeeded.replace(true);
                if first_success {
                    self.log_info(&format!("FilaMan heartbeat active; reporting local IP {ip_address}"));
                } else if recovered {
                    self.log_info(&format!("FilaMan heartbeat recovered; reporting local IP {ip_address}"));
                }
                let capabilities_changed = if self.integration_enabled() {
                    match self.probe_plugin(&settings).await {
                        Ok(changed) => changed,
                        Err(error) => {
                            self.log_warn(&format!("FilaMan plugin status could not be refreshed: {error}"));
                            false
                        }
                    }
                } else {
                    false
                };
                self.busy.set(false);
                self.run_online_maintenance(first_success || recovered || capabilities_changed).await;
                return true;
            }
            Ok(Ok(_)) => "FilaMan returned an invalid heartbeat response".to_string(),
            Ok(Err(error)) => error,
            Err(_) => "request timed out after 20 seconds".to_string(),
        };

        self.busy.set(false);
        self.heartbeat_denied.set(matches!(error.as_str(), "FilaMan returned HTTP 401" | "FilaMan returned HTTP 403"));
        if !self.heartbeat_failure_active.replace(true) {
            self.log_warn(&format!("FilaMan heartbeat failed: {error}"));
        }
        true
    }

    async fn await_initial_connection(&self) {
        if self.local_ipv4_address().is_none() || self.heartbeat_succeeded.get() || self.heartbeat_failure_active.get() {
            return;
        }
        self.log_info("Waiting for the initial FilaMan connection check");
        let deadline = Instant::now() + HEARTBEAT_TIMEOUT + Duration::from_secs(1);
        while !self.heartbeat_succeeded.get() && !self.heartbeat_failure_active.get()
            && self.local_ipv4_address().is_some() && Instant::now() < deadline
        {
            Timer::after(CONNECTION_POLL_INTERVAL).await;
        }
    }

    fn has_syncable_offline_work(&self) -> bool {
        self.integration_enabled() && self.scope().zip(self.plugin_features.get())
            .is_some_and(|(scope, plugin)| self.offline.has_syncable_work(&scope, plugin))
    }

    async fn run_online_maintenance(&self, force_inventory_refresh: bool) {
        let bindings_changed = self.synchronize_tag_bindings().await;
        let queue_changed = self.synchronize_offline_queue().await;
        let ticks = self.inventory_refresh_ticks.get().saturating_add(1);
        let refresh_due = force_inventory_refresh || bindings_changed || queue_changed || ticks >= INVENTORY_REFRESH_HEARTBEATS;
        if refresh_due {
            self.inventory_refresh_ticks.set(0);
            if let Err(error) = self.refresh_inventory().await {
                self.log_warn(&format!("FilaMan inventory refresh failed: {error}"));
            }
        } else {
            self.inventory_refresh_ticks.set(ticks);
        }
    }

    async fn refresh_inventory(&self) -> Result<(), String> {
        if self.busy.replace(true) {
            return Err("Another FilaMan request is already running".to_string());
        }
        let result = async {
            let scope = self.scope().ok_or("FilaMan registration is missing")?;
            let locations = self.load_locations().await?;
            let spools = self.load_inventory_spools(&scope).await?;
            if self.scope().as_ref() != Some(&scope) {
                return Err("FilaMan registration changed during refresh".into());
            }
            let prepared = self.offline.prepare_inventory(scope, self.plugin_features.get(), self.plugin_version(), locations, spools)?;
            let changed = prepared.changed;
            if changed && self.sdcard_available {
                let file_store = self.framework.borrow().file_store();
                file_store
                    .lock()
                    .await
                    .create_write_file_bytes(INVENTORY_PATH, &prepared.serialized)
                    .await
                    .map_err(|error| format!("SD write failed: {error:?}"))?;
            }
            let spool_count = prepared.spool_count();
            let location_count = prepared.location_count();
            self.offline.commit_inventory(prepared);
            self.last_inventory_refresh.set(Some(Instant::now()));
            if changed {
                self.log_info(&format!(
                    "FilaMan inventory refreshed: {spool_count} spools, {location_count} locations; snapshot {}",
                    if self.sdcard_available { "written to SD card" } else { "kept in RAM" }
                ));
            } else {
                self.log_info(&format!(
                    "FilaMan inventory unchanged: {spool_count} spools, {location_count} locations; SD write skipped"
                ));
            }
            Ok(())
        }
        .await;
        self.busy.set(false);
        result
    }

    async fn synchronize_offline_queue(&self) -> bool {
        let operations = self.offline.operations();
        if !self.has_syncable_offline_work() || operations.is_empty() || self.busy.replace(true) {
            return false;
        }

        self.log_info(&format!("Synchronizing {} queued FilaMan operations", operations.len()));
        let mut remaining = Vec::new();
        let mut completed = 0usize;
        let mut stop_after_failure = false;
        let mut paused = false;
        for mut operation in operations {
            if stop_after_failure || operation.review_required {
                remaining.push(operation);
                continue;
            }
            let Some(scope) = operation.operation_scope() else {
                remaining.push(operation);
                continue;
            };
            let Ok(settings) = self.settings_for_scope(scope) else {
                remaining.push(operation);
                continue;
            };
            let result = if let Some(existing) = &operation.existing {
                self.move_spool_with_settings(&settings, existing.spool_id, operation.location_id).await
            } else if !self.can_import() {
                remaining.push(operation);
                continue;
            } else if let Some(spool) = &operation.spool {
                self.apply_storage_online(&settings, spool, operation.location_id, None).await.map(|(id, _)| id)
            } else {
                Err("Saved location operation has no spool".into())
            };
            match result {
                Ok(spool_id) => {
                    completed += 1;
                    self.log_info(&format!(
                        "FilaMan offline operation {} synchronized as spool {spool_id} at {}",
                        operation.sequence, operation.location_name
                    ));
                }
                Err(error) => {
                    if operation.existing.is_none() && error == "FilaMan returned HTTP 409" {
                        operation.review_required = true;
                        paused = true;
                    }
                    stop_after_failure = is_transport_error(&error);
                    self.log_warn(&format!("FilaMan offline operation {} remains queued: {error}", operation.sequence));
                    remaining.push(operation);
                }
            }
        }
        if completed == 0 && !paused {
            self.busy.set(false);
            return false;
        }
        let prepared = match self.offline.prepare_remaining(remaining) {
            Ok(prepared) => prepared,
            Err(error) => {
                self.busy.set(false);
                self.log_warn(&format!("Could not prepare synchronized FilaMan queue: {error}"));
                return false;
            }
        };
        let result = match self.persist_queue(prepared).await {
            Ok(true) => true,
            Ok(false) => false,
            Err(error) => {
                self.log_warn(&format!("Could not persist synchronized FilaMan queue: {error}"));
                false
            }
        };
        self.busy.set(false);
        result
    }

    pub fn local_ipv4_address(&self) -> Option<String> {
        let stack = self.framework.borrow().stack;
        if !stack.is_link_up() {
            return None;
        }
        stack.config_v4().map(|config| config.address.address().to_string())
    }

    pub fn set_settings(self: &Rc<Self>, settings: FilaManSettings) -> Result<(), String> {
        validate_settings(&settings)?;
        if settings.base_url.is_empty() {
            self.log_info("FilaMan settings cleared; location-assisted import disabled");
        } else {
            let endpoint = parse_base_url(&settings.base_url)?;
            self.log_info(&format!(
                "FilaMan settings accepted: {}://{}:{}{}; location-assisted import {}",
                if endpoint.secure { "https" } else { "http" },
                endpoint.host,
                endpoint.port,
                endpoint.base_path,
                if settings.enabled { "enabled" } else { "disabled" }
            ));
        }
        if settings.spool_page_size != self.settings.borrow().spool_page_size {
            self.inventory_refresh_ticks.set(INVENTORY_REFRESH_HEARTBEATS);
        }
        if FilaManScope::from_settings(&settings) != self.scope() {
            self.offline.clear_inventory();
            self.last_inventory_refresh.set(None);
            self.plugin_features.set(None);
            self.plugin_version.borrow_mut().take();
            self.device_name.borrow_mut().take();
            self.heartbeat_succeeded.set(false);
            self.heartbeat_failure_active.set(false);
            self.inventory_refresh_ticks.set(INVENTORY_REFRESH_HEARTBEATS);
        }
        *self.settings.borrow_mut() = settings;
        *self.state.borrow_mut() = if self.settings.borrow().enabled { "Ready" } else { "Disabled" }.to_string();

        if !self.sdcard_available {
            return Err("FilaMan settings cannot be saved without an SD card".to_string());
        }
        let service = self.clone();
        let spawner = self.framework.borrow().spawner;
        spawner
            .spawn_heap(async move {
                if let Err(error) = service.persist_settings().await {
                    service.log_warn(&format!("Could not persist FilaMan settings: {error}"));
                }
            })
            .map_err(|_| "Could not start FilaMan settings save task".to_string())
    }

    pub fn update_connection_settings(
        self: &Rc<Self>,
        enabled: bool,
        base_url: String,
        ca_certificate_pem: String,
        spool_page_size: Option<u16>,
    ) -> Result<(), String> {
        let current = self.settings();
        self.set_settings(FilaManSettings {
            enabled,
            base_url,
            device_token: current.device_token,
            ca_certificate_pem,
            spool_page_size: spool_page_size.unwrap_or(current.spool_page_size),
        })
    }

    pub fn forget_registration(self: &Rc<Self>) -> Result<(), String> {
        let current = self.settings.borrow().clone();
        self.set_settings(FilaManSettings {
            enabled: false,
            device_token: String::new(),
            ..current
        })?;
        *self.device_name.borrow_mut() = None;
        *self.state.borrow_mut() = "Device registration removed from Spool Scanner".to_string();
        self.log_info("FilaMan device token removed from Spool Scanner");
        Ok(())
    }

    pub fn request_test(self: &Rc<Self>) -> Result<(), String> {
        let endpoint = parse_base_url(&self.settings.borrow().base_url)?;
        if self.busy.replace(true) {
            return Err("A FilaMan request is already running".to_string());
        }
        self.log_info(&format!(
            "FilaMan: testing {}://{}:{}{}",
            if endpoint.secure { "https" } else { "http" },
            endpoint.host,
            endpoint.port,
            endpoint.base_path
        ));
        let service = self.clone();
        let spawner = self.framework.borrow().spawner;
        if spawner
            .spawn_heap(async move {
                let settings = service.settings();
                let result = service.test_native_connection(&settings).await;
                service.busy.set(false);
                match result {
                    Ok(()) => {
                        *service.state.borrow_mut() = "Connected".to_string();
                        service.log_info("FilaMan native connection test succeeded");
                    }
                    Err(error) => {
                        *service.state.borrow_mut() = format!("Connection failed: {error}");
                        service.log_warn(&format!("FilaMan connection test failed: {error}"));
                    }
                }
            })
            .is_err()
        {
            self.busy.set(false);
            return Err("Could not start FilaMan connection test".to_string());
        }
        Ok(())
    }

    async fn test_native_connection(&self, settings: &FilaManSettings) -> Result<(), String> {
        for path in ["/spools?page=1&page_size=1", "/locations?page=1&page_size=1"] {
            let response = self.api_request_with_settings(settings, Method::Get, path, None, ApiAuthentication::DeviceToken).await?;
            if !response.get("items").is_some_and(Value::is_array) {
                return Err("FilaMan did not return a valid inventory response".into());
            }
        }
        match self.probe_plugin(settings).await {
            Ok(true) => self.inventory_refresh_ticks.set(INVENTORY_REFRESH_HEARTBEATS),
            Ok(false) => {}
            Err(error) => self.log_warn(&format!("FilaMan inventory is reachable; optional plugin check failed: {error}")),
        }
        Ok(())
    }

    async fn probe_plugin(&self, settings: &FilaManSettings) -> Result<bool, String> {
        let response = with_timeout(HEARTBEAT_TIMEOUT, self.api_request_with_settings(
            settings, Method::Get, "/devices/spool-scanner/status", None, ApiAuthentication::DeviceToken,
        )).await.map_err(|_| "FilaMan plugin status request timed out")?;
        if FilaManScope::from_settings(settings) != self.scope() {
            return Err("FilaMan registration changed while checking the connection".into());
        }
        let (plugin, name, version) = match response {
            Ok(response) => {
                let ready = response.get("status").and_then(Value::as_str) == Some("ready");
                let version = if ready {
                    response.get("version").and_then(Value::as_str).map(str::trim)
                        .filter(|value| !value.is_empty() && value.len() <= 24
                            && value.bytes().all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b)))
                        .map(String::from)
                } else { None };
                (
                    PluginFeatures::from_status(&response),
                    response.get("device_name").and_then(Value::as_str).map(str::trim)
                        .filter(|name| !name.is_empty()).map(String::from),
                    version,
                )
            },
            Err(error) if mode::plugin_unavailable(&error) => (PluginFeatures::default(), None, None),
            Err(error) => return Err(error),
        };
        *self.device_name.borrow_mut() = name;
        let version_changed = self.plugin_version.borrow().as_ref() != version.as_ref();
        *self.plugin_version.borrow_mut() = version;
        let changed = self.plugin_features.replace(Some(plugin)) != Some(plugin);
        if changed {
            self.log_info(match plugin.label() {
                "plugin" => "FilaMan connection supports Spool Scanner features",
                _ => "FilaMan base mode active (native inventory and location API)",
            });
        }
        Ok(changed || version_changed)
    }

    pub fn request_registration(
        self: &Rc<Self>,
        base_url: String,
        device_code: String,
        ca_certificate_pem: String,
        enabled: bool,
        spool_page_size: Option<u16>,
    ) -> Result<(), String> {
        if !self.sdcard_available {
            return Err("FilaMan device registration requires an SD card to store the issued token".to_string());
        }

        let device_code = device_code.trim().to_ascii_uppercase();
        validate_device_code(&device_code)?;
        let registration_settings = FilaManSettings {
            enabled: false,
            base_url,
            device_token: String::new(),
            ca_certificate_pem,
            spool_page_size: spool_page_size.unwrap_or(self.settings.borrow().spool_page_size),
        };
        validate_registration_settings(&registration_settings)?;
        let endpoint = parse_base_url(&registration_settings.base_url)?;

        if self.busy.replace(true) {
            return Err("A FilaMan request is already running".to_string());
        }
        self.log_info(&format!(
            "FilaMan: registering device at {}://{}:{}{}",
            if endpoint.secure { "https" } else { "http" },
            endpoint.host,
            endpoint.port,
            endpoint.base_path
        ));
        *self.state.borrow_mut() = "Registering device".to_string();

        let service = self.clone();
        let spawner = self.framework.borrow().spawner;
        if spawner
            .spawn_heap(async move {
                let result = service.register_device(&registration_settings, &device_code).await;
                match result {
                    Ok(device_token) => {
                        let settings = FilaManSettings {
                            enabled,
                            device_token,
                            ..registration_settings
                        };
                        service.offline.clear_inventory();
                        service.plugin_features.set(None);
                        service.plugin_version.borrow_mut().take();
                        service.heartbeat_succeeded.set(false);
                        service.heartbeat_failure_active.set(false);
                        *service.settings.borrow_mut() = settings;
                        *service.device_name.borrow_mut() = None;
                        match service.persist_settings().await {
                            Ok(()) => {
                                *service.state.borrow_mut() = "Device registered".to_string();
                                service.log_info("FilaMan device registration succeeded; device token stored on SD card");
                            }
                            Err(error) => {
                                *service.state.borrow_mut() = "Device registered, but the token could not be stored".to_string();
                                service.log_warn(&format!("FilaMan issued a device token, but it could not be persisted: {error}"));
                            }
                        }
                    }
                    Err(error) => {
                        *service.state.borrow_mut() = format!("Registration failed: {error}");
                        service.log_warn(&format!("FilaMan device registration failed: {error}"));
                    }
                }
                service.busy.set(false);
            })
            .is_err()
        {
            self.busy.set(false);
            return Err("Could not start FilaMan device registration".to_string());
        }
        Ok(())
    }

    pub async fn prepare_spool(&self, spool: &FilamentSpool) -> Result<SpoolRegistration, String> {
        if !self.integration_enabled() {
            return Err("FilaMan location-assisted import is disabled".to_string());
        }
        if let Err(error) = validate_spool(spool) {
            return Err(error.to_string());
        }
        self.await_initial_connection().await;
        if self.use_offline_inventory() {
            self.log_info(&format!(
                "FilaMan is offline; resolving external ID {} from the cached inventory",
                spool.external_id
            ));
            return Ok(self.offline.resolve(spool, true, self.scope().as_ref()));
        }
        if self.offline.has_inventory() {
            self.log_info(&format!(
                "FilaMan: resolving external ID {} from the in-memory inventory",
                spool.external_id
            ));
            return Ok(self.offline.resolve(spool, false, self.scope().as_ref()));
        }
        if self.busy.replace(true) {
            return Err("Another FilaMan request is already running".to_string());
        }

        self.log_info(&format!(
            "FilaMan: checking registration and locations for external ID {}",
            spool.external_id
        ));
        let result = self.prepare_spool_inner(spool).await;
        self.busy.set(false);
        match &result {
            Ok(SpoolRegistration::Archived(_)) => {}
            Ok(SpoolRegistration::Existing { spool_id, location_name, .. }) => {
                *self.state.borrow_mut() = format!("Spool {spool_id} already registered");
                self.log_info(&format!(
                    "FilaMan: external ID {} is already registered as spool {} at {}",
                    spool.external_id,
                    spool_id,
                    location_name.as_deref().unwrap_or("no location")
                ));
            }
            Ok(SpoolRegistration::New { locations, .. }) => {
                *self.state.borrow_mut() = format!("Choose one of {} locations", locations.len());
                self.log_info(&format!(
                    "FilaMan: external ID {} is new; {} eligible locations available",
                    spool.external_id,
                    locations.len()
                ));
            }
            Ok(SpoolRegistration::Pending { location_name, .. }) => {
                *self.state.borrow_mut() = format!("Pending synchronization at {location_name}");
            }
            Err(error) => {
                *self.state.borrow_mut() = format!("Lookup failed: {error}");
                self.log_warn(&format!("FilaMan lookup failed for external ID {}: {error}", spool.external_id));
            }
        }
        result
    }

    pub async fn store_spool_at(
        &self,
        spool: Option<&FilamentSpool>,
        existing: Option<u64>,
        scope: &FilaManScope,
        location_id: u64,
        location_name: &str,
        decision: Option<Value>,
    ) -> Result<StorageOutcome, String> {
        if !self.integration_enabled() {
            return Err("FilaMan location-assisted import is disabled".to_string());
        }
        if existing.is_none() {
            if !self.can_import() {
                return Err("Creating a spool requires the Spool Scanner plugin".into());
            }
            let spool = spool.ok_or("No spool to import")?;
            validate_spool(spool).map_err(String::from)?;
        }
        if location_id == 0 || location_name.trim().is_empty() {
            return Err("FilaMan location is invalid".to_string());
        }

        self.await_initial_connection().await;
        let settings = self.settings_for_scope(scope)?;
        let reviewed = decision.is_some();
        if reviewed && self.use_offline_inventory() {
            return Err("Review requires a live connection".into());
        }
        let pending_move = existing.map(|spool_id| PendingMove { spool_id, scope: scope.clone() });
        if self.busy.replace(true) {
            return Err("Another FilaMan request is already running".to_string());
        }
        if self.use_offline_inventory() {
            let result = self.enqueue_storage(spool, scope, pending_move, location_id, location_name).await;
            self.busy.set(false);
            result?;
            return Ok(StorageOutcome::Queued {
                location_id,
                location_name: location_name.to_string(),
            });
        }
        let result = async {
            let (spool_id, created) = if let Some(id) = existing {
                (self.move_spool_with_settings(&settings, id, location_id).await?, false)
            } else {
                let spool = spool.ok_or("No spool to store")?;
                if !reviewed {
                    let (_, payload) = import_payload::build(spool, location_id, true)?;
                    let preview = self.api_post_with_settings(&settings, "/devices/spool-scanner/match-spool", &payload).await?;
                    match preview["status"].as_str() {
                        Some("matched") => (),
                        Some("selection_required" | "not_found") if preview["revision"].is_string() => {
                            self.update_pending_import(scope, spool, true).await?;
                            return Ok(StorageOutcome::Review(preview));
                        }
                        _ => return Err(String::from("Invalid import preview")),
                    }
                }
                let id = self.apply_storage_online(&settings, spool, location_id, decision).await?;
                self.update_pending_import(scope, spool, false).await?;
                id
            };
            Ok(StorageOutcome::Applied { created, spool_id, location_id, location_name: location_name.into() })
        }.await;
        let outcome = match result {
            Ok(outcome) => Ok(outcome),
            Err(error) if !reviewed && is_transport_error(&error) => {
                self.heartbeat_failure_active.set(true);
                self.log_warn(&format!("FilaMan became unavailable; preserving the requested location offline: {error}"));
                self.enqueue_storage(spool, scope, pending_move, location_id, location_name).await.map(|()| StorageOutcome::Queued {
                    location_id,
                    location_name: location_name.to_string(),
                })
            }
            Err(error) => Err(error),
        };
        self.busy.set(false);
        outcome
    }

    // A rescan takes ownership of a queued import. Never replay a pending
    // decision in the background or move a confirmed spool back afterwards.
    async fn update_pending_import(&self, scope: &FilaManScope, spool: &FilamentSpool, pause: bool) -> Result<(), String> {
        let mut operations = self.offline.operations();
        let identity = canonical_external_id(spool);
        let Some(index) = operations.iter().position(|op| op.existing.is_none()
            && op.operation_scope() == Some(scope)
            && op.spool.as_ref().is_some_and(|s| canonical_external_id(s) == identity))
        else { return Ok(()) };
        if pause {
            if operations[index].review_required { return Ok(()); }
            operations[index].review_required = true;
        } else {
            operations.remove(index);
        }
        self.persist_queue(self.offline.prepare_remaining(operations)?).await?;
        Ok(())
    }

    async fn apply_storage_online(&self, settings: &FilaManSettings, spool: &FilamentSpool, location_id: u64, decision: Option<Value>) -> Result<(u64, bool), String> {
        if let Some(existing) = self.find_spool(settings, spool).await? {
            if existing.location_id != Some(location_id) {
                self.move_spool_with_settings(settings, existing.id, location_id).await?;
            }
            return Ok((existing.id, false));
        }

        let response = self.import_spool_inner(settings, spool, location_id, decision).await?;
        if response.status != "created" {
            self.move_spool_with_settings(settings, response.spool_id, location_id).await?;
        }
        Ok((response.spool_id, response.status == "created"))
    }

    async fn enqueue_storage(&self, spool: Option<&FilamentSpool>, scope: &FilaManScope, existing: Option<PendingMove>, location_id: u64, location_name: &str) -> Result<(), String> {
        if !self.sdcard_available {
            return Err("Offline storage requires an SD card".to_string());
        }
        let prepared = self.offline.prepare_storage(spool, scope, existing, location_id, location_name)?;
        self.persist_queue(prepared).await?;
        Ok(())
    }

    async fn persist_queue(&self, prepared: PreparedQueue) -> Result<bool, String> {
        if !prepared.changed {
            self.offline.commit_queue(prepared);
            return Ok(false);
        }
        // Keep the current generation readable while replacing the other file.
        let path = QUEUE_PATHS[prepared.slot()];
        let file_store = self.framework.borrow().file_store();
        let mut store = file_store.lock().await;
        store.create_write_file_bytes(path, &prepared.serialized)
            .await
            .map_err(|error| format!("SD write failed: {error:?}"))?;
        let written = store.read_file_bytes(path).await
            .map_err(|error| format!("SD verification failed: {error:?}"))?;
        if written != prepared.serialized {
            return Err("SD verification failed: queue content differs".into());
        }
        self.offline.commit_queue(prepared);
        Ok(true)
    }

    pub async fn archive_spool(&self, spool_id: u64, scope: &FilaManScope) -> Result<ArchiveOutcome, String> {
        if !self.can_archive() {
            return Err("Archiving a spool requires the Spool Scanner plugin".into());
        }
        if spool_id == 0 {
            return Err("FilaMan spool is invalid".to_string());
        }
        if self.busy.replace(true) {
            return Err("Another FilaMan request is already running".to_string());
        }

        self.log_info(&format!("FilaMan: archiving spool {spool_id}"));
        let result = match self.settings_for_scope(scope) {
            Ok(settings) => self.archive_spool_inner(&settings, spool_id).await,
            Err(error) => Err(error),
        };
        if result.is_ok() && self.scope().as_ref() == Some(scope) {
            if let Some(spool) = self.offline.archived_copy(scope, spool_id) {
                if let Err(error) = self.update_native_cache(scope, &spool).await {
                    self.log_warn(&format!("Archive cache update failed: {error}"));
                }
            }
        }
        self.busy.set(false);
        match &result {
            Ok(response) => {
                *self.state.borrow_mut() = format!("Archived spool {}", response.spool_id);
                self.log_info(&format!("FilaMan: archived spool {}", response.spool_id));
            }
            Err(error) => {
                *self.state.borrow_mut() = format!("Archive failed: {error}");
                self.log_warn(&format!("FilaMan archive failed for spool {spool_id}: {error}"));
            }
        }
        result.map(|response| ArchiveOutcome { spool_id: response.spool_id })
    }

    pub async fn list_spool_choices(&self, scope: &FilaManScope, page: u16) -> Result<SpoolChoicePage, String> {
        let settings = self.settings_for_scope(scope)?;
        if self.is_offline() {
            return Err("Connect to FilaMan to select a spool".into());
        }
        let path = format!("/spools?page={page}&page_size=10&include_archived=false");
        let response = self.api_request_with_settings(&settings, Method::Get, &path, None, ApiAuthentication::DeviceToken).await?;
        let items = response.get("items").and_then(Value::as_array).ok_or("Invalid FilaMan spool list")?;
        let spools = items.iter().filter_map(cached_spool).map(|spool| {
            let name = spool.details.as_ref().map(|details| details.choice_label()).or(spool.name);
            (spool.spool_id, name)
        }).collect();
        let has_next = response.get("total").and_then(Value::as_u64).is_some_and(|total| total > u64::from(page) * 10);
        Ok(SpoolChoicePage { spools, has_next })
    }

    pub async fn prepare_native_spool(&self, scope: &FilaManScope, spool_id: u64, uid: &[u8; 7]) -> Result<NativeSpool, String> {
        let settings = self.settings_for_scope(scope)?;
        self.await_initial_connection().await;
        let mut offline = self.is_offline();
        let scoped_spool = || self.offline.native_spool(scope, spool_id, uid);
        let (spool, locations) = if offline {
            scoped_spool()?
        } else {
            match self.lookup_native_spool(scope, &settings, spool_id, uid).await {
                Ok(found) => {
                    if !self.busy.get() && self.scope().as_ref() == Some(scope) {
                        if let Err(error) = self.update_native_cache(scope, &found.0).await {
                            self.log_warn(&format!("FilaMan native spool cache update failed: {error}"));
                        }
                    }
                    found
                },
                Err(error) if is_transport_error(&error) => {
                    self.heartbeat_failure_active.set(true);
                    offline = true;
                    scoped_spool()?
                }
                Err(error) => return Err(error),
            }
        };
        let location_name = spool.location_id.and_then(|id| locations.iter().find(|location| location.id == id).map(|location| location.name.clone()));
        Ok(NativeSpool {
            name: spool.name,
            details: spool.details,
            external_id: spool.external_id,
            registration: if spool.archived { SpoolRegistration::Archived(spool_id) } else { SpoolRegistration::Existing {
                spool_id,
                location_id: spool.location_id,
                location_name,
                locations,
                offline,
            } },
        })
    }

    async fn update_native_cache(&self, scope: &FilaManScope, spool: &CachedSpool) -> Result<(), String> {
        let Some(prepared) = self.offline.prepare_native_update(scope, spool)? else {
            return Ok(());
        };
        if self.sdcard_available && prepared.changed {
            let file_store = self.framework.borrow().file_store();
            file_store.lock().await.create_write_file_bytes(INVENTORY_PATH, &prepared.serialized)
                .await.map_err(|error| format!("SD write failed: {error:?}"))?;
        }
        if self.scope().as_ref() == Some(scope) {
            self.offline.commit_inventory(prepared);
        }
        Ok(())
    }

    async fn lookup_native_spool(&self, scope: &FilaManScope, settings: &FilaManSettings, spool_id: u64, uid: &[u8; 7]) -> Result<(CachedSpool, Vec<FilaManLocation>), String> {
        if self.can_write_tags() {
            let response = self.api_post_with_settings(
                settings,
                "/devices/spool-scanner/rfid-tags/resolve",
                &json!({ "spool_id": spool_id, "chip_uid": hex::encode_upper(uid) }),
            ).await?;
            if response.get("status").and_then(Value::as_str) != Some("found")
                || response.get("spool_id").and_then(Value::as_u64) != Some(spool_id)
                || response.get("chip_uid").and_then(Value::as_str).and_then(parse_type2_uid).as_ref() != Some(uid)
            {
                return Err("This NFC tag is not assigned to the stated FilaMan spool".into());
            }
        }
        let path = format!("/spools/{spool_id}");
        let response = self.api_request_with_settings(settings, Method::Get, &path, None, ApiAuthentication::DeviceToken).await?;
        let spool = cached_spool(&response).filter(|spool| {
            spool.spool_id == spool_id && spool.tag_uids.contains(uid)
        })
            .ok_or("This NFC tag is not assigned to the stated FilaMan spool")?;
        self.settings_for_scope(scope)?;
        let locations = if spool.archived { Vec::new() } else { self.load_locations().await? };
        self.settings_for_scope(scope)?;
        Ok((spool, locations))
    }

    pub fn pending_spool_location(&self, scope: &FilaManScope, spool_id: u64) -> Option<(u64, String)> {
        self.offline.pending_spool_location(scope, spool_id)
    }

    async fn location_record(&self, scope: &FilaManScope, id: u64) -> Result<Value, String> {
        let settings = self.settings_for_scope(scope)?;
        let record = self.api_request_with_settings(&settings, Method::Get,
            &format!("/locations/{id}"), None, ApiAuthentication::DeviceToken).await?;
        self.settings_for_scope(scope)?;
        if record.get("id").and_then(Value::as_u64) != Some(id) || is_ineligible_location(&record) {
            return Err("Invalid or managed location".into());
        }
        Ok(record)
    }

    // The scale endpoint can transfer a chip from another owner. Check both
    // sides before writing and again after physical verification.
    pub async fn check_location_tag(&self, scope: &FilaManScope, id: u64, uid: [u8; 7]) -> Result<(), String> {
        if !self.can_write_tags() || self.is_offline() || self.offline.bindings().iter().any(|b| b.uid == uid) {
            return Err("Location tag unavailable or assignment pending".into());
        }
        let settings = self.settings_for_scope(scope)?;
        let result = self.api_post_with_settings(&settings, "/devices/spool-scanner/rfid-tags/resolve",
            &json!({"chip_uid": hex::encode_upper(uid)})).await?;
        if result.get("status").and_then(Value::as_str) != Some("not_found")
            || result.get("chip_uid").and_then(Value::as_str).and_then(parse_type2_uid) != Some(uid)
            || !location_identifier_free(&self.location_record(scope, id).await?)
        {
            return Err("Sticker or location already assigned".into());
        }
        Ok(())
    }

    pub async fn bind_location_tag(&self, scope: &FilaManScope, id: u64, uid: [u8; 7]) -> Result<(), String> {
        self.check_location_tag(scope, id, uid).await?;
        let settings = self.settings_for_scope(scope)?;
        let body = json!({"success": true, "location_id": id, "tag_uuid": hex::encode_upper(uid)});
        self.inventory_refresh_ticks.set(INVENTORY_REFRESH_HEARTBEATS);
        let result = self.api_post_with_settings(&settings, "/devices/rfid-result", &body).await;
        // A timeout may still have committed the assignment. Never replay it blindly.
        let record = self.location_record(scope, id).await?;
        if record.get("identifier").and_then(Value::as_str).and_then(parse_type2_uid) != Some(uid) {
            result?;
            return Err("Location assignment not confirmed".into());
        }
        self.offline.update_location_tag(scope, id, Some(uid));
        Ok(())
    }

    pub fn can_clear_location(&self) -> bool {
        self.can_write_tags() && !self.is_offline() && self.plugin_features.get().is_some_and(|p| p.location_sticker_clear)
    }

    pub fn sticker_location(&self, scope: &FilaManScope, id: u64, uid: [u8; 7]) -> Option<FilaManLocation> {
        self.offline.sticker_location(scope, id, uid)
    }

    pub async fn release_sticker(&self, scope: &FilaManScope, id: u64, uid: [u8; 7], verified_empty: bool, location: bool) -> Result<(), String> {
        let (supported, key, route) = if location {
            (self.can_clear_location(), "location_id", "/devices/spool-scanner/rfid-tags/release-location")
        } else {
            (self.can_clear_sticker(), "spool_id", "/devices/spool-scanner/rfid-tags/release")
        };
        if !supported || self.offline.bindings().iter().any(|b| &b.scope == scope && b.uid == uid) {
            return Err("Sticker release unavailable or assignment pending".into());
        }
        let settings = self.settings_for_scope(scope)?;
        let body = json!({(key): id, "chip_uid": hex::encode_upper(uid), "verified_empty": verified_empty});
        let response = with_timeout(HEARTBEAT_TIMEOUT, self.api_post_with_settings(
            &settings, route, &body,
        )).await.map_err(|_| "Sticker release timed out")??;
        self.settings_for_scope(scope)?;
        let expected = if verified_empty { "released" } else { "ready" };
        if response.get("status").and_then(Value::as_str) != Some(expected)
            || response.get(key).and_then(Value::as_u64) != Some(id)
            || response.get("chip_uid").and_then(Value::as_str).and_then(parse_type2_uid) != Some(uid)
        {
            return Err("Unexpected sticker release response".into());
        }
        if verified_empty {
            if location { self.offline.update_location_tag(scope, id, None); }
            self.inventory_refresh_ticks.set(INVENTORY_REFRESH_HEARTBEATS);
        }
        Ok(())
    }

    pub async fn check_tag_binding(&self, scope: &FilaManScope, spool_id: u64, uid: [u8; 7], previous_spool_id: Option<u64>) -> Result<(), String> {
        if self.is_offline() {
            return Err("Connect to FilaMan before writing an NFC tag".into());
        }
        self.request_tag_binding(&PendingBinding { scope: scope.clone(), spool_id, uid, previous_spool_id }, false).await
    }

    pub async fn bind_written_tag(&self, scope: &FilaManScope, spool_id: u64, uid: [u8; 7], previous_spool_id: Option<u64>) -> TagBindingOutcome {
        let binding = PendingBinding { scope: scope.clone(), spool_id, uid, previous_spool_id };
        let deadline = Instant::now() + HEARTBEAT_TIMEOUT;
        while self.busy.replace(true) {
            if Instant::now() >= deadline {
                return TagBindingOutcome::RetryRequired("FilaMan is busy".into());
            }
            Timer::after(CONNECTION_POLL_INTERVAL).await;
        }
        let saved = self.save_pending_binding(&binding, true).await;
        let result = self.request_tag_binding(&binding, true).await;
        if result.is_ok() {
            if let Err(error) = self.save_pending_binding(&binding, false).await {
                self.log_warn(&format!("Confirmed NFC assignment will be retried: {error}"));
            }
            self.inventory_refresh_ticks.set(INVENTORY_REFRESH_HEARTBEATS);
        }
        self.busy.set(false);
        match (result, saved) {
            (Ok(()), _) => TagBindingOutcome::Assigned,
            (Err(error), Ok(())) => TagBindingOutcome::Queued(error),
            (Err(error), Err(save_error)) => TagBindingOutcome::RetryRequired(format!("{error}; SD queue: {save_error}")),
        }
    }

    async fn save_pending_binding(&self, binding: &PendingBinding, pending: bool) -> Result<(), String> {
        if !self.sdcard_available {
            return if pending { Err("Offline NFC assignment requires an SD card".into()) } else { Ok(()) };
        }
        let prepared = self.offline.prepare_binding(binding, pending)?;
        self.persist_queue(prepared).await?;
        Ok(())
    }

    async fn synchronize_tag_bindings(&self) -> bool {
        let bindings = self.offline.bindings();
        if bindings.is_empty() || !self.can_write_tags() || self.busy.replace(true) {
            return false;
        }
        let scope = self.scope();
        let mut changed = false;
        for binding in bindings.iter().filter(|binding| Some(&binding.scope) == scope.as_ref()) {
            match self.request_tag_binding(binding, true).await {
                Ok(()) => {
                    changed = true;
                    if let Err(error) = self.save_pending_binding(binding, false).await {
                        self.log_warn(&format!("Could not clear the confirmed NFC assignment: {error}"));
                        break;
                    }
                }
                Err(error) if is_transport_error(&error) => break,
                Err(error) => self.log_warn(&format!("NFC assignment for spool {} is pending: {error}", binding.spool_id)),
            }
        }
        self.busy.set(false);
        changed
    }

    async fn request_tag_binding(&self, binding: &PendingBinding, bind: bool) -> Result<(), String> {
        if !self.can_write_tags() {
            return Err("Writing and assigning stickers requires a compatible Spool Scanner plugin".into());
        }
        let settings = self.settings_for_scope(&binding.scope)?;
        let uid = hex::encode_upper(binding.uid);
        let path = if bind { "/devices/spool-scanner/rfid-tags/bind" } else { "/devices/spool-scanner/rfid-tags/check" };
        let mut body = json!({ "spool_id": binding.spool_id, "chip_uid": uid });
        if let Some(source) = binding.previous_spool_id {
            if !self.can_reuse_sticker() { return Err("Sticker reuse is unavailable".into()); }
            body["previous_spool_id"] = json!(source);
        }
        let response = with_timeout(HEARTBEAT_TIMEOUT, self.api_post_with_settings(&settings, path, &body))
            .await.map_err(|_| "HTTP request failed: FilaMan NFC assignment timed out")??;
        let expected = if bind { "bound" } else { "ready" };
        let status = response.get("status").and_then(Value::as_str);
        if !bind && binding.previous_spool_id.is_some() && status == Some("already_bound") {
            return Err("Sticker is no longer assigned to the confirmed source".into());
        }
        if status != Some(expected) && status != Some("already_bound")
            || response.get("spool_id").and_then(Value::as_u64) != Some(binding.spool_id)
            || response.get("chip_uid").and_then(Value::as_str).and_then(parse_type2_uid) != Some(binding.uid)
        {
            return Err("FilaMan returned an unexpected NFC assignment response".into());
        }
        Ok(())
    }

    async fn persist_settings(&self) -> Result<(), String> {
        let bytes = serde_json::to_vec(&*self.settings.borrow()).map_err(|error| format!("serialization failed: {error}"))?;
        let file_store = self.framework.borrow().file_store();
        file_store
            .lock()
            .await
            .create_write_file_bytes(SETTINGS_PATH, &bytes)
            .await
            .map_err(|error| format!("SD write failed: {error:?}"))
    }

    async fn prepare_spool_inner(&self, spool: &FilamentSpool) -> Result<SpoolRegistration, String> {
        let settings = self.settings();
        if let Some(existing) = self.find_spool(&settings, spool).await? {
            let location_name = match existing.location_id {
                Some(location_id) => Some(self.load_location_name(location_id).await?),
                None => None,
            };
            return Ok(SpoolRegistration::Existing {
                spool_id: existing.id,
                location_id: existing.location_id,
                location_name,
                locations: self.load_locations().await?,
                offline: false,
            });
        }
        Ok(SpoolRegistration::New {
            locations: self.load_locations().await?,
            offline: false,
            inventory_known: true,
        })
    }

    async fn find_spool(&self, settings: &FilaManSettings, spool: &FilamentSpool) -> Result<Option<ExistingSpool>, String> {
        let canonical_id = canonical_external_id(spool);
        let page_size = settings.spool_page_size;
        for page in 1..=MAX_INVENTORY_SPOOLS.div_ceil(page_size) {
            let (items, finished) = self.load_spool_page(settings, page, page_size).await?;
            for item in items {
                let external_id = item.get("external_id").and_then(Value::as_str);
                if external_id
                    .map(|value| value.eq_ignore_ascii_case(&canonical_id) || value.eq_ignore_ascii_case(&spool.external_id))
                    .unwrap_or(false)
                {
                    let id = item
                        .get("id")
                        .and_then(Value::as_u64)
                        .ok_or_else(|| "FilaMan spool list contains an item without a numeric id".to_string())?;
                    return Ok(Some(ExistingSpool {
                        id,
                        location_id: item.get("location_id").and_then(Value::as_u64),
                    }));
                }
            }
            if finished {
                return Ok(None);
            }
        }
        Err(format!("FilaMan spool list exceeds {MAX_INVENTORY_SPOOLS} entries"))
    }

    async fn load_location_name(&self, location_id: u64) -> Result<String, String> {
        let response = self.api_get(&format!("/locations/{location_id}")).await?;
        response
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(ToString::to_string)
            .ok_or_else(|| "FilaMan location response has no name".to_string())
    }

    async fn load_locations(&self) -> Result<Vec<FilaManLocation>, String> {
        self.location_list(false).await
    }

    pub async fn list_location_choices(&self, scope: &FilaManScope) -> Result<SpoolChoicePage, String> {
        self.settings_for_scope(scope)?;
        let locations = self.location_list(true).await?;
        self.settings_for_scope(scope)?;
        Ok(SpoolChoicePage {
            spools: locations.into_iter().map(|l| (l.id, Some(l.name))).collect(),
            has_next: false,
        })
    }

    async fn location_list(&self, unassigned_only: bool) -> Result<Vec<FilaManLocation>, String> {
        let mut locations = Vec::new();
        for page in 1..=20 {
            let response = self.api_get(&format!("/locations?page={page}&page_size=200")).await?;
            let items = response
                .get("items")
                .and_then(Value::as_array)
                .ok_or_else(|| "FilaMan location list response is invalid".to_string())?;
            for item in items {
                if is_ineligible_location(item) || (unassigned_only && !location_identifier_free(item)) {
                    continue;
                }
                let Some(id) = item.get("id").and_then(Value::as_u64) else {
                    continue;
                };
                let Some(name) = item.get("name").and_then(Value::as_str) else {
                    continue;
                };
                if id > 0 && !name.trim().is_empty() {
                    locations.push(FilaManLocation {
                        id,
                        name: name.trim().to_string(),
                        spool_count: item.get("spool_count").and_then(Value::as_u64),
                        tag_uid: item.get("identifier").and_then(Value::as_str).and_then(parse_type2_uid),
                    });
                }
            }
            let total = response.get("total").and_then(Value::as_u64).unwrap_or(items.len() as u64);
            if page as u64 * 200 >= total {
                return Ok(locations);
            }
        }
        Err("FilaMan location list exceeds 4000 entries".to_string())
    }

    async fn load_inventory_spools(&self, scope: &FilaManScope) -> Result<Vec<CachedSpool>, String> {
        let mut spools = Vec::new();
        let mut detail_slots = MAX_CACHED_DETAILS;
        let settings = self.settings();
        let page_size = settings.spool_page_size;
        for page in 1..=MAX_INVENTORY_SPOOLS.div_ceil(page_size) {
            let (items, finished) = self.load_spool_page(&settings, page, page_size).await?;
            for item in items {
                if let Some(mut spool) = cached_spool(&item) {
                    if spool.tag_uids.is_empty() || detail_slots == 0 {
                        spool.details = None;
                    } else {
                        // Some list responses omit the nested filament returned by /spools/{id}.
                        if spool.details.is_none() && item.get("filament").is_none() {
                            spool.details = self.offline.previous_details(scope, &spool);
                        }
                        if spool.details.is_some() {
                            detail_slots -= 1;
                        }
                    }
                    if !spool.external_id.is_empty() || !spool.tag_uids.is_empty() {
                        spools.push(spool);
                    }
                }
            }
            if finished {
                return Ok(spools);
            }
        }
        Err(format!("FilaMan spool list exceeds {MAX_INVENTORY_SPOOLS} entries"))
    }

    async fn load_spool_page(&self, settings: &FilaManSettings, page: u16, page_size: u16) -> Result<(Vec<Value>, bool), String> {
        let path = format!("/spools?page={page}&page_size={page_size}&include_archived=false");
        let mut response = self.api_request_with_settings(settings, Method::Get, &path, None, ApiAuthentication::DeviceToken).await?;
        let total = response.get("total").and_then(Value::as_u64);
        let items = response
            .get_mut("items")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| "FilaMan spool list response is invalid".to_string())?;
        let offset = (page - 1) * page_size;
        let end = (offset + page_size).min(MAX_INVENTORY_SPOOLS);
        let finished = u64::from(end) >= total.unwrap_or(items.len() as u64);
        items.truncate(usize::from(end - offset));
        Ok((core::mem::take(items), finished))
    }

    async fn import_spool_inner(&self, settings: &FilaManSettings, spool: &FilamentSpool, location_id: u64, decision: Option<Value>) -> Result<ImportResponse, String> {
        if FilaManScope::from_settings(settings).filter(|scope| self.scope().as_ref() == Some(scope)).is_none() {
            return Err("FilaMan registration changed".into());
        }
        if !self.can_import() {
            return Err("Creating a spool requires the Spool Scanner plugin".into());
        }
        let extended = self.plugin_features.get().is_some_and(|p| p.openprinttag_metadata);
        let (spool_type, mut payload) = import_payload::build(spool, location_id, extended)?;
        if let Some(decision) = decision { payload["decision"] = decision; }
        let response = self
            .api_post_with_settings(settings, &format!("/devices/spool-scanner/import-reviewed?type={spool_type}"), &payload)
            .await?;
        let result: ImportResponse = serde_json::from_value(response).map_err(|error| format!("invalid FilaMan plugin import response: {error}"))?;
        if !matches!(result.status.as_str(), "created" | "existing" | "updated") {
            return Err(format!("FilaMan plugin returned unsupported import status '{}'", result.status));
        }
        let canonical_id = canonical_external_id(spool);
        if !result.external_id.eq_ignore_ascii_case(&canonical_id) && !result.external_id.eq_ignore_ascii_case(&spool.external_id) {
            return Err("FilaMan plugin response external_id does not match the requested spool identity".to_string());
        }
        Ok(result)
    }

    async fn move_spool_with_settings(&self, settings: &FilaManSettings, spool_id: u64, location_id: u64) -> Result<u64, String> {
        let scope = FilaManScope::from_settings(settings).filter(|scope| self.scope().as_ref() == Some(scope))
            .ok_or("FilaMan registration changed")?;
        let plugin = self.plugin_features.get().ok_or("FilaMan capabilities have not been checked yet")?;
        if plugin.move_location {
            let response = self.api_post_with_settings(
                settings,
                &format!("/devices/spool-scanner/spools/{spool_id}/location"),
                &json!({ "location_id": location_id }),
            ).await?;
            let result: MoveResponse = serde_json::from_value(response)
                .map_err(|error| format!("invalid FilaMan plugin move response: {error}"))?;
            if result.status != "moved" || result.spool_id != spool_id || result.location_id != location_id {
                return Err("FilaMan plugin move response does not match the request".into());
            }
        } else {
            self.move_spool_natively(settings, spool_id, location_id).await?;
        }
        self.offline.update_location(&scope, spool_id, location_id);
        Ok(spool_id)
    }

    async fn move_spool_natively(&self, settings: &FilaManSettings, spool_id: u64, location_id: u64) -> Result<(), String> {
        // Recheck the target after an interrupted request and before replaying a cached move.
        let spool = self.api_request_with_settings(
            settings, Method::Get, &format!("/spools/{spool_id}"), None, ApiAuthentication::DeviceToken,
        ).await?;
        if spool.get("id").and_then(Value::as_u64) != Some(spool_id)
            || spool.get("archived_at").is_some_and(|value| !value.is_null())
        {
            return Err("FilaMan returned no active spool for this move".into());
        }
        if spool.get("location_id").and_then(Value::as_u64) == Some(location_id) {
            return Ok(());
        }
        let location = self.api_request_with_settings(
            settings, Method::Get, &format!("/locations/{location_id}"), None, ApiAuthentication::DeviceToken,
        ).await?;
        if location.get("id").and_then(Value::as_u64) != Some(location_id) || is_ineligible_location(&location) {
            return Err("FilaMan location is not a regular storage location".into());
        }
        let response = self.api_post_with_settings(
            settings, &format!("/spools/{spool_id}/move"), &mode::native_move_body(location_id),
        ).await?;
        if !mode::native_move_confirmed(&response, spool_id, location_id) {
            return Err("FilaMan native move response does not match the request".into());
        }
        Ok(())
    }

    async fn archive_spool_inner(&self, settings: &FilaManSettings, spool_id: u64) -> Result<ArchiveResponse, String> {
        let response = self.api_post_with_settings(settings, &format!("/devices/spool-scanner/spools/{spool_id}/archive"), &json!({})).await?;
        let result: ArchiveResponse =
            serde_json::from_value(response).map_err(|error| format!("invalid FilaMan plugin archive response: {error}"))?;
        if result.status != "archived" || result.spool_id != spool_id {
            return Err("FilaMan plugin archive response does not match the request".to_string());
        }
        Ok(result)
    }

    async fn api_get(&self, path: &str) -> Result<Value, String> {
        self.api_request(Method::Get, path, None).await
    }

    fn settings_for_scope(&self, scope: &FilaManScope) -> Result<FilaManSettings, String> {
        let settings = self.settings();
        if !settings.enabled || FilaManScope::from_settings(&settings).as_ref() != Some(scope) {
            return Err("FilaMan registration changed".into());
        }
        Ok(settings)
    }

    async fn api_post_with_settings(&self, settings: &FilaManSettings, path: &str, payload: &Value) -> Result<Value, String> {
        let body = serde_json::to_vec(payload).map_err(|error| format!("request serialization failed: {error}"))?;
        self.api_request_with_settings(settings, Method::Post, path, Some(&body), ApiAuthentication::DeviceToken).await
    }

    async fn api_post(&self, path: &str, payload: &Value) -> Result<Value, String> {
        let body = serde_json::to_vec(payload).map_err(|error| format!("request serialization failed: {error}"))?;
        self.api_request(Method::Post, path, Some(&body)).await
    }

    async fn api_request(&self, method: Method, path: &str, body: Option<&[u8]>) -> Result<Value, String> {
        let settings = self.settings.borrow().clone();
        self.api_request_with_settings(&settings, method, path, body, ApiAuthentication::DeviceToken)
            .await
    }

    async fn register_device(&self, settings: &FilaManSettings, device_code: &str) -> Result<String, String> {
        let response = self
            .api_request_with_settings(
                settings,
                Method::Post,
                "/devices/register",
                None,
                ApiAuthentication::RegistrationCode(device_code),
            )
            .await?;
        let token = response
            .get("token")
            .and_then(Value::as_str)
            .ok_or_else(|| "FilaMan registration response does not contain a device token".to_string())?
            .to_string();
        validate_device_token(&token)?;
        Ok(token)
    }

    async fn api_request_with_settings(
        &self,
        settings: &FilaManSettings,
        method: Method,
        path: &str,
        body: Option<&[u8]>,
        authentication: ApiAuthentication<'_>,
    ) -> Result<Value, String> {
        let endpoint = parse_base_url(&settings.base_url)?;
        let (stack, tls) = {
            let framework = self.framework.borrow();
            (framework.stack, framework.tls)
        };
        let address = match endpoint.host.parse::<Ipv4Addr>() {
            Ok(address) => address,
            Err(_) => {
                let ips = stack
                    .dns_query(&endpoint.host, embassy_net::dns::DnsQueryType::A)
                    .await
                    .map_err(|error| format!("DNS lookup failed: {error:?}"))?;
                match ips.first().copied() {
                    Some(IpAddress::Ipv4(address)) => address,
                    _ => return Err("DNS lookup returned no IPv4 address".to_string()),
                }
            }
        };
        let authorization = format!("Device {}", settings.device_token);
        let content_length = body.map(|value| value.len()).unwrap_or(0).to_string();
        let mut headers = vec![
            ("Host", endpoint.host.as_str()),
            ("Accept", "application/json"),
            ("User-Agent", "FilaScan"),
            ("Connection", "close"),
        ];
        match authentication {
            ApiAuthentication::DeviceToken => headers.push(("Authorization", authorization.as_str())),
            ApiAuthentication::RegistrationCode(device_code) => headers.push(("X-Device-Code", device_code)),
        }
        if body.is_some() {
            headers.push(("Content-Type", "application/json"));
            headers.push(("Content-Length", content_length.as_str()));
        }

        let api_path = format!("{}/api/v1{}", endpoint.base_path, path);
        let socket_address = SocketAddr::new(IpAddr::V4(address), endpoint.port);

        if endpoint.secure {
            let mut tcp_buffers = Box::new(TcpBuffers::<1, 2048, 8192>::new());
            let tcp = Tcp::new(stack, &mut *tcp_buffers);
            let ca_pem = CString::new(settings.ca_certificate_pem.as_str()).map_err(|_| "FilaMan CA certificate contains a null byte".to_string())?;
            let ca_chain = X509::pem(ca_pem.as_bytes_with_nul()).map_err(|error| format!("Invalid FilaMan CA certificate: {error:?}"))?;
            let certificates = Certificates {
                ca_chain: Some(ca_chain),
                ..Default::default()
            };
            let server_name = CString::new(endpoint.host.as_str()).map_err(|_| "FilaMan host contains a null byte".to_string())?;
            let tls_connector = Box::new(esp_mbedtls::asynch::TlsConnector::new(
                tcp,
                &server_name,
                TlsVersion::Tls1_2,
                certificates,
                tls,
            ));
            let mut connection_buffer = Box::new([0_u8; 4096]);
            let mut connection: Box<Connection<_, 32>> = Box::new(Connection::new(&mut *connection_buffer, &*tls_connector, socket_address));
            connection
                .initiate_request(true, method, &api_path, &headers)
                .await
                .map_err(|error| format!("HTTPS request failed: {error:?}"))?;
            if let Some(body) = body {
                connection
                    .write_all(body)
                    .await
                    .map_err(|error| format!("HTTPS body write failed: {error:?}"))?;
            }
            connection
                .initiate_response()
                .await
                .map_err(|error| format!("HTTPS response failed: {error:?}"))?;
            self.read_api_response(&mut connection, "HTTPS", method, path).await
        } else {
            let mut tcp_buffers = Box::new(TcpBuffers::<1, 2048, 8192>::new());
            let tcp = Tcp::new(stack, &mut *tcp_buffers);
            let mut connection_buffer = Box::new([0_u8; 4096]);
            let mut connection: Box<Connection<_, 32>> = Box::new(Connection::new(&mut *connection_buffer, &tcp, socket_address));
            connection
                .initiate_request(true, method, &api_path, &headers)
                .await
                .map_err(|error| format!("HTTP request failed: {error:?}"))?;
            if let Some(body) = body {
                connection
                    .write_all(body)
                    .await
                    .map_err(|error| format!("HTTP body write failed: {error:?}"))?;
            }
            connection
                .initiate_response()
                .await
                .map_err(|error| format!("HTTP response failed: {error:?}"))?;
            self.read_api_response(&mut connection, "HTTP", method, path).await
        }
    }

    async fn read_api_response<T: edge_nal::TcpConnect>(
        &self,
        connection: &mut Connection<'_, T, 32>,
        protocol: &str,
        method: Method,
        path: &str,
    ) -> Result<Value, String> {
        let (headers, body) = connection.split();
        let status = headers.code;
        let content_length = headers.headers.get("Content-Length").and_then(|value| value.parse::<u64>().ok());
        let transfer_encoding = match headers.headers.transfer_encoding() {
            Some(value) if value.eq_ignore_ascii_case("chunked") => "chunked",
            Some(_) => "other",
            None => "absent",
        };
        let log_failure = |received: usize, end: &str| {
            let content_length = content_length.map_or_else(|| "absent or invalid".to_string(), |length| length.to_string());
            self.log_warn(&format!(
                "FilaMan {protocol} {method:?} /api/v1{path}: status={status}, Content-Length={content_length}, Transfer-Encoding={transfer_encoding}, received={received} bytes, read_end={end}",
            ));
        };

        let mut response = Vec::new();
        let mut chunk = [0_u8; 2048];
        let read_end = loop {
            let length = match body.read(&mut chunk).await {
                Ok(length) => length,
                Err(error) => {
                    log_failure(response.len(), "read error");
                    return Err(format!("FilaMan response read failed: {error:?}"));
                }
            };
            if length == 0 {
                break if !body.is_complete() {
                    "early EOF"
                } else if transfer_encoding == "absent" && content_length == Some(response.len() as u64) {
                    "Content-Length reached"
                } else {
                    "body reader EOF"
                };
            }
            if response.len() + length > MAX_RESPONSE_BYTES {
                log_failure(response.len() + length, "256 KiB limit exceeded");
                return Err("FilaMan response exceeds 256 KiB".to_string());
            }
            response.extend_from_slice(&chunk[..length]);
        };

        if !(200..300).contains(&status) {
            log_failure(response.len(), read_end);
            return Err(format!("FilaMan returned HTTP {status}"));
        }
        serde_json::from_slice(&response).map_err(|error| {
            log_failure(response.len(), read_end);
            format!("invalid FilaMan JSON response: {error}")
        })
    }

    fn log_info(&self, message: &str) {
        log::info!("{}", message);
        self.diagnostics.borrow_mut().info(message);
    }

    fn log_warn(&self, message: &str) {
        log::warn!("{}", message);
        self.diagnostics.borrow_mut().warn(message);
    }
}

#[derive(Debug, Deserialize)]
struct ImportResponse {
    status: String,
    spool_id: u64,
    external_id: String,
}

#[derive(Debug, Deserialize)]
struct MoveResponse {
    status: String,
    spool_id: u64,
    location_id: u64,
}

#[derive(Debug, Deserialize)]
struct ArchiveResponse {
    status: String,
    spool_id: u64,
}

struct Endpoint {
    host: String,
    port: u16,
    base_path: String,
    secure: bool,
}

enum ApiAuthentication<'a> {
    DeviceToken,
    RegistrationCode(&'a str),
}

fn validate_settings(settings: &FilaManSettings) -> Result<(), String> {
    validate_spool_page_size(settings.spool_page_size)?;
    if !settings.enabled && settings.base_url.is_empty() && settings.device_token.is_empty() && settings.ca_certificate_pem.is_empty() {
        return Ok(());
    }
    let endpoint = parse_base_url(&settings.base_url)?;
    if settings.device_token.len() > 512
        || settings
            .device_token
            .bytes()
            .any(|byte| byte.is_ascii_control() || byte.is_ascii_whitespace())
    {
        return Err("FilaMan device token contains invalid characters".to_string());
    }
    if settings.enabled && settings.device_token.is_empty() {
        return Err("FilaMan device token is required when location-assisted import is enabled".to_string());
    }
    if settings.enabled && endpoint.secure && !settings.ca_certificate_pem.contains("-----BEGIN CERTIFICATE-----") {
        return Err("FilaMan CA certificate in PEM format is required when location-assisted import is enabled".to_string());
    }
    Ok(())
}

fn validate_registration_settings(settings: &FilaManSettings) -> Result<(), String> {
    validate_spool_page_size(settings.spool_page_size)?;
    let endpoint = parse_base_url(&settings.base_url)?;
    if endpoint.secure && !settings.ca_certificate_pem.contains("-----BEGIN CERTIFICATE-----") {
        return Err("FilaMan CA certificate in PEM format is required for HTTPS device registration".to_string());
    }
    Ok(())
}

fn validate_spool_page_size(page_size: u16) -> Result<(), String> {
    if !(1..=MAX_SPOOL_PAGE_SIZE).contains(&page_size) {
        return Err(format!("FilaMan spools per request must be between 1 and {MAX_SPOOL_PAGE_SIZE}"));
    }
    Ok(())
}

fn validate_device_code(code: &str) -> Result<(), String> {
    if code.len() != 6 || !code.bytes().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit()) {
        return Err("FilaMan device registration code must contain exactly 6 letters or digits".to_string());
    }
    Ok(())
}

fn validate_device_token(token: &str) -> Result<(), String> {
    if token.len() > 512 || token.bytes().any(|byte| byte.is_ascii_control() || byte.is_ascii_whitespace()) {
        return Err("FilaMan returned an invalid device token".to_string());
    }
    let mut parts = token.splitn(3, '.');
    let prefix = parts.next();
    let device_id = parts.next();
    let secret = parts.next();
    if prefix != Some("dev")
        || device_id.and_then(|value| value.parse::<u64>().ok()).filter(|value| *value > 0).is_none()
        || secret.is_none_or(|value| value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'))
    {
        return Err("FilaMan returned an invalid device token".to_string());
    }
    Ok(())
}

fn device_id_from_token(token: &str) -> Option<u64> {
    if validate_device_token(token).is_err() {
        return None;
    }
    token.split('.').nth(1)?.parse().ok()
}

fn parse_base_url(url: &str) -> Result<Endpoint, String> {
    let (rest, secure) = if let Some(rest) = url.strip_prefix("https://") {
        (rest, true)
    } else if let Some(rest) = url.strip_prefix("http://") {
        (rest, false)
    } else {
        return Err("FilaMan URL must start with http:// or https://".to_string());
    };
    let (authority, raw_path) = rest.split_once('/').unwrap_or((rest, ""));
    if authority.is_empty() || authority.len() > 253 || authority.contains('@') {
        return Err("FilaMan URL has an invalid host".to_string());
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !host.is_empty() => (host, port.parse::<u16>().map_err(|_| "FilaMan URL has an invalid port".to_string())?),
        _ => (authority, if secure { 443 } else { 80 }),
    };
    let base_path = if raw_path.is_empty() {
        String::new()
    } else {
        format!("/{}", raw_path.trim_end_matches('/'))
    };
    Ok(Endpoint {
        host: host.to_string(),
        port,
        base_path,
        secure,
    })
}

fn parse_type2_uid(value: &str) -> Option<[u8; 7]> {
    let mut compact = [0; 14];
    let mut length = 0;
    for byte in value.bytes().filter(|byte| !matches!(byte, b':' | b'-' | b' ')) {
        *compact.get_mut(length)? = byte;
        length += 1;
    }
    if length != compact.len() {
        return None;
    }
    let mut uid = [0; 7];
    hex::decode_to_slice(compact, &mut uid).ok()?;
    Some(uid)
}

fn cached_spool(item: &Value) -> Option<CachedSpool> {
    let spool_id = item.get("id").and_then(Value::as_u64).filter(|id| *id > 0)?;
    let external_id = item.get("external_id").and_then(Value::as_str)
        .and_then(canonicalize_remote_external_id).unwrap_or_default();
    let tag_uids = ["rfid_uid", "rfid_uid_2"].iter()
        .filter_map(|field| item.get(*field).and_then(Value::as_str).and_then(parse_type2_uid)).collect();
    let name = item.pointer("/filament/name").or_else(|| item.get("filament_name"))
        .and_then(Value::as_str).filter(|name| !name.trim().is_empty()).map(String::from);
    Some(CachedSpool {
        archived: item.get("archived_at").is_some_and(|v| !v.is_null()),
        spool_id, external_id, tag_uids, name,
        details: NativeDetails::parse(item).map(Box::new),
        location_id: item.get("location_id").and_then(Value::as_u64),
    })
}

fn validate_spool(spool: &FilamentSpool) -> Result<(), &'static str> {
    if spool.external_id.is_empty() || spool.material_type.is_empty() || spool.material_name.is_empty() {
        return Err("required decoded filament metadata is missing");
    }
    match &spool.product_reference {
        ProductReference::Bambu {
            material_id,
            variant_id,
            detailed_filament_type,
            color_name,
            ..
        } => {
            if spool.external_id.len() != 32 || !spool.external_id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err("Bambu Tray UID is missing or invalid");
            }
            if material_id.is_empty() || variant_id.is_empty() || detailed_filament_type.is_empty() || color_name.is_empty() {
                return Err("required decoded Bambu filament metadata is missing");
            }
        }
        ProductReference::OpenPrintTag { .. } => {
            if spool.external_id.len() != 36 {
                return Err("OpenPrintTag instance UUID is missing or invalid");
            }
        }
        ProductReference::FilaMan { .. } => return Err("Native FilaMan spools cannot be imported".into()),
    }
    Ok(())
}

fn canonical_external_id(spool: &FilamentSpool) -> String {
    match spool.source {
        SpoolSource::BambuLab => format!("bambulab:{}", spool.external_id.to_ascii_uppercase()),
        SpoolSource::OpenPrintTag => format!("openprinttag:{}", spool.external_id.to_ascii_lowercase()),
        SpoolSource::FilaMan => spool.external_id.clone(),
    }
}

fn canonicalize_remote_external_id(value: &str) -> Option<String> {
    let value = value.trim();
    if let Some(id) = value.strip_prefix("bambulab:") {
        return (!id.is_empty()).then(|| format!("bambulab:{}", id.to_ascii_uppercase()));
    }
    if let Some(id) = value.strip_prefix("openprinttag:") {
        return (!id.is_empty()).then(|| format!("openprinttag:{}", id.to_ascii_lowercase()));
    }
    if value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Some(format!("bambulab:{}", value.to_ascii_uppercase()));
    }
    if value.len() == 36 {
        return Some(format!("openprinttag:{}", value.to_ascii_lowercase()));
    }
    None
}

fn is_transport_error(error: &str) -> bool {
    error.starts_with("DNS lookup failed")
        || error.starts_with("DNS lookup returned")
        || error.starts_with("HTTP request failed")
        || error.starts_with("HTTP body write failed")
        || error.starts_with("HTTP response failed")
        || error.starts_with("HTTPS request failed")
        || error.starts_with("HTTPS body write failed")
        || error.starts_with("HTTPS response failed")
        || error.starts_with("FilaMan response read failed")
        || error.contains("request timed out")
}

fn starts_with_bambulab(value: &str) -> bool {
    value
        .get(.."bambulab".len())
        .map(|prefix| prefix.eq_ignore_ascii_case("bambulab"))
        .unwrap_or(false)
}

fn location_identifier_free(location: &Value) -> bool {
    match location.get("identifier") {
        Some(Value::Null) => true,
        Some(Value::String(value)) => value.trim().is_empty(),
        _ => false,
    }
}

fn is_ineligible_location(location: &Value) -> bool {
    let external_identifier = location
        .get("identifier")
        .or_else(|| location.get("rfuid"))
        .and_then(Value::as_str)
        .map(starts_with_bambulab)
        .unwrap_or(false);
    let driver_managed = location
        .get("custom_fields")
        .and_then(|fields| fields.get("managed_by"))
        .and_then(Value::as_str)
        .map(|value| value.to_ascii_lowercase().ends_with("_plugin"))
        .unwrap_or(false);
    external_identifier || driver_managed
}
