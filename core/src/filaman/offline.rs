use alloc::{boxed::Box, format, string::String, vec::Vec};
use core::cell::RefCell;

use hashbrown::HashMap;
use serde::{Deserialize, Serialize};

use crate::{filaman_details::NativeDetails, spool::FilamentSpool};

use super::{FilaManLocation, FilaManScope, PluginFeatures, SpoolRegistration, canonical_external_id};

pub(super) const SCHEMA_VERSION: u8 = 1;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(super) struct CachedSpool {
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    pub archived: bool,
    pub external_id: String,
    pub spool_id: u64,
    pub location_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tag_uids: Vec<[u8; 7]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Box<NativeDetails>>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct InventorySnapshot {
    schema: u8,
    #[serde(default)]
    scope: Option<FilaManScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plugin: Option<PluginFeatures>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plugin_version: Option<String>,
    locations: Vec<FilaManLocation>,
    spools: Vec<CachedSpool>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct PendingStorage {
    #[serde(default)]
    pub review_required: bool,
    pub sequence: u64,
    /// Missing only in queue files written before operations were scoped.
    /// Legacy entries are retained for review, never replayed into a new account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<FilaManScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spool: Option<FilamentSpool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub existing: Option<PendingMove>,
    pub location_id: u64,
    pub location_name: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(super) struct PendingMove {
    pub scope: FilaManScope,
    pub spool_id: u64,
}

impl PendingStorage {
    pub fn operation_scope(&self) -> Option<&FilaManScope> {
        self.scope.as_ref().or_else(|| self.existing.as_ref().map(|existing| &existing.scope))
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(super) struct PendingBinding {
    pub scope: FilaManScope,
    pub spool_id: u64,
    pub uid: [u8; 7],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_spool_id: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct OfflineQueue {
    schema: u8,
    next_sequence: u64,
    operations: Vec<PendingStorage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    bindings: Vec<PendingBinding>,
    #[serde(default)]
    generation: u64,
}

impl Default for OfflineQueue {
    fn default() -> Self {
        Self {
            schema: SCHEMA_VERSION,
            next_sequence: 1,
            operations: Vec::new(),
            bindings: Vec::new(),
            generation: 0,
        }
    }
}

pub(super) struct PreparedInventory {
    snapshot: InventorySnapshot,
    pub serialized: Vec<u8>,
    pub changed: bool,
}

impl PreparedInventory {
    pub fn spool_count(&self) -> usize {
        self.snapshot.spools.len()
    }

    pub fn location_count(&self) -> usize {
        self.snapshot.locations.len()
    }
}

pub(super) struct PreparedQueue {
    queue: OfflineQueue,
    pub serialized: Vec<u8>,
    pub changed: bool,
}

impl PreparedQueue {
    pub fn slot(&self) -> usize {
        self.queue.generation as usize % 2
    }
}

pub(super) struct OfflineStatus {
    pub cached_spools: usize,
    pub cached_locations: usize,
    pub pending_operations: usize,
}

pub(super) struct OfflineState {
    inventory: RefCell<Option<InventorySnapshot>>,
    inventory_index: RefCell<HashMap<String, usize>>,
    inventory_serialized: RefCell<Vec<u8>>,
    queue: RefCell<OfflineQueue>,
    queue_serialized: RefCell<Vec<u8>>,
}

impl OfflineState {
    pub fn new() -> Self {
        Self {
            inventory: RefCell::new(None),
            inventory_index: RefCell::new(HashMap::new()),
            inventory_serialized: RefCell::new(Vec::new()),
            queue: RefCell::new(OfflineQueue::default()),
            queue_serialized: RefCell::new(Vec::new()),
        }
    }

    pub fn status(&self) -> OfflineStatus {
        let inventory = self.inventory.borrow();
        OfflineStatus {
            cached_spools: inventory.as_ref().map(|snapshot| snapshot.spools.len()).unwrap_or(0),
            cached_locations: inventory.as_ref().map(|snapshot| snapshot.locations.len()).unwrap_or(0),
            pending_operations: {
                let queue = self.queue.borrow();
                queue.operations.len() + queue.bindings.len()
            },
        }
    }

    pub fn has_inventory(&self) -> bool {
        self.inventory.borrow().is_some()
    }

    pub fn clear_inventory(&self) {
        *self.inventory.borrow_mut() = None;
        self.inventory_index.borrow_mut().clear();
        self.inventory_serialized.borrow_mut().clear();
    }

    pub fn has_different_inventory(&self, scope: Option<&FilaManScope>) -> bool {
        self.inventory.borrow().as_ref().is_some_and(|snapshot| {
            snapshot.scope.as_ref().is_some_and(|saved| Some(saved) != scope)
        })
    }

    pub fn load_inventory(&self, bytes: Vec<u8>) -> Result<OfflineStatus, String> {
        let snapshot: InventorySnapshot = serde_json::from_slice(&bytes).map_err(|error| format!("inventory deserialization failed: {error}"))?;
        if snapshot.schema != SCHEMA_VERSION {
            return Err("unsupported inventory schema".into());
        }
        self.commit_inventory(PreparedInventory {
            snapshot,
            serialized: bytes,
            changed: false,
        });
        Ok(self.status())
    }

    pub fn load_queue(&self, bytes: Vec<u8>, slot: usize) -> Result<(), String> {
        let queue: OfflineQueue = serde_json::from_slice(&bytes).map_err(|error| format!("queue deserialization failed: {error}"))?;
        if queue.schema != SCHEMA_VERSION {
            return Err("unsupported queue schema".into());
        }
        if queue.generation as usize % 2 != slot {
            return Err("invalid queue generation for slot".into());
        }
        if self.queue_serialized.borrow().is_empty() || queue.generation > self.queue.borrow().generation {
            *self.queue.borrow_mut() = queue;
            *self.queue_serialized.borrow_mut() = bytes;
        }
        Ok(())
    }

    pub fn resolve(
        &self,
        spool: &FilamentSpool,
        offline: bool,
        scope: Option<&FilaManScope>,
    ) -> SpoolRegistration {
        let external_id = canonical_external_id(spool);
        let locations = self
            .inventory
            .borrow()
            .as_ref()
            .map(|snapshot| snapshot.locations.clone())
            .unwrap_or_default();

        if let Some(operation) = self
            .queue
            .borrow()
            .operations
            .iter()
            .find(|operation| operation.existing.is_none()
                && scope.is_some_and(|scope| operation.scope.as_ref() == Some(scope))
                && operation.spool.as_ref().is_some_and(|spool| canonical_external_id(spool) == external_id))
        {
            return SpoolRegistration::Pending {
                location_id: operation.location_id,
                location_name: operation.location_name.clone(),
                locations,
            };
        }

        let index = self.inventory_index.borrow().get(&external_id).copied();
        let inventory = self.inventory.borrow();
        if let Some(existing) = index.and_then(|index| inventory.as_ref()?.spools.get(index)) {
            let location_name = existing.location_id.and_then(|location_id| {
                locations
                    .iter()
                    .find(|location| location.id == location_id)
                    .map(|location| location.name.clone())
            });
            if existing.archived {
                return SpoolRegistration::Archived(existing.spool_id);
            }
            return SpoolRegistration::Existing {
                spool_id: existing.spool_id,
                location_id: existing.location_id,
                location_name,
                locations,
                offline,
            };
        }

        SpoolRegistration::New {
            locations,
            offline,
            inventory_known: self.inventory.borrow().is_some(),
        }
    }

    pub fn plugin_features(&self, scope: &FilaManScope) -> Option<PluginFeatures> {
        self.inventory.borrow().as_ref()
            .filter(|snapshot| snapshot.scope.as_ref() == Some(scope))
            .and_then(|snapshot| snapshot.plugin)
    }

    pub fn plugin_version(&self, scope: &FilaManScope) -> Option<String> {
        self.inventory.borrow().as_ref()
            .filter(|snapshot| snapshot.scope.as_ref() == Some(scope))
            .and_then(|snapshot| snapshot.plugin_version.clone())
    }

    pub fn archived_copy(&self, scope: &FilaManScope, id: u64) -> Option<CachedSpool> {
        let inventory = self.inventory.borrow();
        let snapshot = inventory.as_ref().filter(|s| s.scope.as_ref() == Some(scope))?;
        let mut spool = snapshot.spools.iter().find(|s| s.spool_id == id)?.clone();
        spool.archived = true;
        Some(spool)
    }

    pub fn sticker_location(&self, scope: &FilaManScope, id: u64, uid: [u8; 7]) -> Option<FilaManLocation> {
        let inventory = self.inventory.borrow();
        let snapshot = inventory.as_ref().filter(|s| s.scope.as_ref() == Some(scope))?;
        snapshot.locations.iter().find(|l| l.id == id && l.tag_uid == Some(uid)).cloned()
    }

    pub fn update_location_tag(&self, scope: &FilaManScope, id: u64, uid: Option<[u8; 7]>) {
        let mut inventory = self.inventory.borrow_mut();
        if let Some(location) = inventory.as_mut().filter(|s| s.scope.as_ref() == Some(scope))
            .and_then(|s| s.locations.iter_mut().find(|l| l.id == id))
        {
            location.tag_uid = uid;
        }
    }

    pub fn update_location(&self, scope: &FilaManScope, spool_id: u64, location_id: u64) {
        let mut inventory = self.inventory.borrow_mut();
        let Some(snapshot) = inventory.as_mut().filter(|snapshot| snapshot.scope.as_ref() == Some(scope)) else {
            return;
        };
        let Some(spool) = snapshot.spools.iter_mut().find(|spool| spool.spool_id == spool_id) else {
            return;
        };
        if spool.location_id == Some(location_id) { return; }
        for location in &mut snapshot.locations {
            if let Some(count) = location.spool_count.as_mut() {
                if Some(location.id) == spool.location_id { *count = count.saturating_sub(1); }
                if location.id == location_id { *count = count.saturating_add(1); }
            }
        }
        spool.location_id = Some(location_id);
    }

    pub fn prepare_inventory(&self, scope: FilaManScope, plugin: Option<PluginFeatures>, plugin_version: Option<String>, mut locations: Vec<FilaManLocation>, mut spools: Vec<CachedSpool>) -> Result<PreparedInventory, String> {
        locations.sort_by_key(|location| location.id);
        locations.dedup_by_key(|location| location.id);
        spools.sort_by_key(|spool| spool.spool_id);
        spools.dedup_by_key(|spool| spool.spool_id);
        let snapshot = InventorySnapshot {
            schema: SCHEMA_VERSION,
            scope: Some(scope),
            plugin,
            plugin_version,
            locations,
            spools,
        };
        let serialized = serde_json::to_vec(&snapshot).map_err(|error| format!("inventory serialization failed: {error}"))?;
        let changed = serialized.as_slice() != self.inventory_serialized.borrow().as_slice();
        Ok(PreparedInventory {
            snapshot,
            serialized,
            changed,
        })
    }

    pub fn commit_inventory(&self, prepared: PreparedInventory) {
        let mut index = HashMap::with_capacity(prepared.snapshot.spools.len());
        for (position, spool) in prepared.snapshot.spools.iter().enumerate() {
            if !spool.external_id.is_empty() {
                index.entry(spool.external_id.clone()).or_insert(position);
            }
        }
        *self.inventory_index.borrow_mut() = index;
        *self.inventory.borrow_mut() = Some(prepared.snapshot);
        *self.inventory_serialized.borrow_mut() = prepared.serialized;
    }

    pub fn has_syncable_work(&self, scope: &FilaManScope, plugin: PluginFeatures) -> bool {
        let queue = self.queue.borrow();
        queue.operations.iter().any(|operation| match operation.existing.as_ref() {
            Some(existing) => &existing.scope == scope && operation.operation_scope() == Some(scope),
            None => plugin.import && plugin.import_review && !operation.review_required && operation.scope.as_ref() == Some(scope),
        }) || (plugin.tag_binding && queue.bindings.iter().any(|binding| &binding.scope == scope))
    }

    pub fn operations(&self) -> Vec<PendingStorage> {
        self.queue.borrow().operations.clone()
    }

    pub fn unscoped_operation_count(&self) -> usize {
        self.queue.borrow().operations.iter().filter(|operation| operation.operation_scope().is_none()).count()
    }

    pub fn native_spool(&self, scope: &FilaManScope, spool_id: u64, uid: &[u8; 7]) -> Result<(CachedSpool, Vec<FilaManLocation>), String> {
        let inventory = self.inventory.borrow();
        let snapshot = inventory.as_ref().filter(|snapshot| snapshot.scope.as_ref() == Some(scope))
            .ok_or("No cached FilaMan inventory for this registration")?;
        let mut matches = snapshot.spools.iter().filter(|spool| spool.tag_uids.contains(uid));
        let spool = matches.next().filter(|spool| spool.spool_id == spool_id && matches.next().is_none())
            .ok_or("This NFC tag is not assigned to the stated FilaMan spool")?;
        Ok((spool.clone(), snapshot.locations.clone()))
    }

    pub fn previous_details(&self, scope: &FilaManScope, spool: &CachedSpool) -> Option<Box<NativeDetails>> {
        let inventory = self.inventory.borrow();
        let snapshot = inventory.as_ref().filter(|s| s.scope.as_ref() == Some(scope))?;
        let i = snapshot.spools.binary_search_by_key(&spool.spool_id, |s| s.spool_id).ok()?;
        let previous = &snapshot.spools[i];
        if previous.external_id != spool.external_id || previous.tag_uids != spool.tag_uids {
            return None;
        }
        previous.details.clone()
    }

    pub fn prepare_native_update(&self, scope: &FilaManScope, spool: &CachedSpool) -> Result<Option<PreparedInventory>, String> {
        let inventory = self.inventory.borrow();
        let Some(snapshot) = inventory.as_ref().filter(|snapshot| snapshot.scope.as_ref() == Some(scope)) else {
            return Ok(None);
        };
        let existing = snapshot.spools.iter().position(|entry| entry.spool_id == spool.spool_id);
        if existing.is_some_and(|i| snapshot.spools[i] == *spool)
            || (existing.is_none() && snapshot.spools.len() >= super::MAX_INVENTORY_SPOOLS as usize)
        {
            return Ok(None);
        }
        let mut spools = snapshot.spools.clone();
        if let Some(i) = existing {
            spools.remove(i);
        }
        if spool.details.is_some() && spools.iter().filter(|s| s.details.is_some()).count() >= super::MAX_CACHED_DETAILS {
            if let Some(entry) = spools.iter_mut().rev().find(|s| s.details.is_some()) {
                entry.details = None;
            }
        }
        spools.push(spool.clone());
        self.prepare_inventory(scope.clone(), snapshot.plugin, snapshot.plugin_version.clone(), snapshot.locations.clone(), spools).map(Some)
    }

    pub fn prepare_storage(
        &self,
        spool: Option<&FilamentSpool>,
        scope: &FilaManScope,
        existing: Option<PendingMove>,
        location_id: u64,
        location_name: &str,
    ) -> Result<PreparedQueue, String> {
        let external_id = spool.map(canonical_external_id);
        let mut queue = self.queue.borrow().clone();
        if let Some(operation) = queue.operations.iter_mut().find(|operation| match (&existing, &operation.existing) {
            (Some(left), Some(right)) => left == right,
            (None, None) => operation.scope.as_ref() == Some(scope)
                && external_id == operation.spool.as_ref().map(canonical_external_id),
            _ => false,
        }) {
            operation.spool = spool.cloned();
            operation.location_id = location_id;
            operation.location_name = location_name.into();
        } else {
            let sequence = queue.next_sequence;
            queue.next_sequence = queue.next_sequence.saturating_add(1);
            queue.operations.push(PendingStorage {
                review_required: false,
                sequence,
                scope: Some(scope.clone()),
                spool: spool.cloned(),
                existing,
                location_id,
                location_name: location_name.into(),
            });
        }
        self.prepare_queue(queue)
    }

    pub fn pending_spool_location(&self, scope: &FilaManScope, spool_id: u64) -> Option<(u64, String)> {
        self.queue.borrow().operations.iter().find(|operation| {
            operation.existing.as_ref().is_some_and(|existing| existing.spool_id == spool_id && &existing.scope == scope)
        }).map(|operation| (operation.location_id, operation.location_name.clone()))
    }

    pub fn bindings(&self) -> Vec<PendingBinding> {
        self.queue.borrow().bindings.clone()
    }

    pub fn prepare_binding(&self, binding: &PendingBinding, pending: bool) -> Result<PreparedQueue, String> {
        let mut queue = self.queue.borrow().clone();
        queue.bindings.retain(|candidate| candidate != binding);
        if pending {
            queue.bindings.push(binding.clone());
        }
        self.prepare_queue(queue)
    }

    pub fn prepare_remaining(&self, operations: Vec<PendingStorage>) -> Result<PreparedQueue, String> {
        let mut queue = self.queue.borrow().clone();
        queue.operations = operations;
        self.prepare_queue(queue)
    }

    fn prepare_queue(&self, mut queue: OfflineQueue) -> Result<PreparedQueue, String> {
        let serialize = |queue: &OfflineQueue| {
            serde_json::to_vec(queue).map_err(|error| format!("queue serialization failed: {error}"))
        };
        let mut serialized = serialize(&queue)?;
        let changed = serialized.as_slice() != self.queue_serialized.borrow().as_slice();
        if changed {
            queue.generation = queue.generation.checked_add(1).ok_or("Queue generation exhausted")?;
            serialized = serialize(&queue)?;
        }
        Ok(PreparedQueue { queue, serialized, changed })
    }

    pub fn commit_queue(&self, prepared: PreparedQueue) {
        *self.queue.borrow_mut() = prepared.queue;
        *self.queue_serialized.borrow_mut() = prepared.serialized;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_details_require_matching_registration_spool_and_uid() {
        let scope = FilaManScope([1; 32]);
        let state = OfflineState::new();
        state.commit_inventory(state.prepare_inventory(scope.clone(), None, None, Vec::new(), Vec::new()).unwrap());
        let item = serde_json::json!({"id": 66, "rfid_uid": "04010203040506",
            "filament": {"designation": "PLA"}, "remaining_weight_g": 0});
        let spool = super::super::cached_spool(&item).unwrap();
        let uid = spool.tag_uids[0];
        let saved = state.prepare_native_update(&scope, &spool).unwrap().unwrap();
        let restored = OfflineState::new();
        restored.load_inventory(saved.serialized).unwrap();
        let cached = restored.native_spool(&scope, 66, &uid).unwrap().0;
        assert!(cached.details.is_some());
        assert_eq!(cached, spool);
        let mut sparse = spool.clone();
        sparse.details = None;
        assert_eq!(restored.previous_details(&scope, &sparse), spool.details);
        sparse.tag_uids[0] = [9; 7];
        assert!(restored.previous_details(&scope, &sparse).is_none());
        assert!(restored.prepare_native_update(&scope, &spool).unwrap().is_none());
        assert!(restored.native_spool(&scope, 66, &[9; 7]).is_err());
        assert!(restored.native_spool(&scope, 67, &uid).is_err());
        assert!(restored.native_spool(&FilaManScope([2; 32]), 66, &uid).is_err());
    }

    #[test]
    fn legacy_inventory_without_details_remains_readable() {
        let json = br#"{"schema":1,"locations":[],"spools":[{"external_id":"","spool_id":7,"location_id":null,"tag_uids":[[1,2,3,4,5,6,7]]}]}"#;
        let state = OfflineState::new();
        state.load_inventory(json.to_vec()).unwrap();
        let inventory = state.inventory.borrow();
        let spool = &inventory.as_ref().unwrap().spools[0];
        assert!(spool.details.is_none());
        assert_eq!(spool.tag_uids, [[1, 2, 3, 4, 5, 6, 7]]);
    }

    #[test]
    fn queue_recovers_previous_generation_when_new_write_is_truncated() {
        let binding = PendingBinding { scope: FilaManScope([1; 32]), spool_id: 7, uid: [4; 7], previous_spool_id: None };
        let state = OfflineState::new();
        let first = state.prepare_binding(&binding, true).unwrap();
        let first_bytes = first.serialized.clone();
        assert_eq!(first.slot(), 1);
        state.commit_queue(first);
        let second = state.prepare_binding(&binding, false).unwrap();
        assert_eq!(second.slot(), 0);

        let recovered = OfflineState::new();
        assert!(recovered.load_queue(second.serialized[..second.serialized.len() - 3].to_vec(), 0).is_err());
        recovered.load_queue(first_bytes.clone(), 1).unwrap();
        assert_eq!(recovered.bindings(), [binding]);

        recovered.load_queue(second.serialized, 0).unwrap();
        recovered.load_queue(first_bytes, 1).unwrap();
        assert!(recovered.bindings().is_empty());
    }

    #[test]
    fn legacy_queue_retains_unknown_origin_and_replays_only_the_scoped_move() {
        let state = OfflineState::new();
        let scope = FilaManScope([1; 32]);
        let queue = serde_json::json!({
            "schema": 1,
            "next_sequence": 3,
            "operations": [
                {"sequence": 1, "location_id": 1, "location_name": "Shelf"},
                {"sequence": 2, "location_id": 2, "location_name": "Shelf",
                 "existing": {"scope": scope, "spool_id": 7}},
            ],
        });
        state.load_queue(serde_json::to_vec(&queue).unwrap(), 0).unwrap();
        assert_eq!(state.status().pending_operations, 2);
        assert_eq!(state.unscoped_operation_count(), 1);
        assert!(state.has_syncable_work(&scope, PluginFeatures::default()));
        assert!(!state.has_syncable_work(&FilaManScope([2; 32]), PluginFeatures { import: true, ..Default::default() }));
    }
}
