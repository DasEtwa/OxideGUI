//! Bounded, pin-aware LRU cache with configurable byte & entry budgets,
//! memory pressure trimming, anti-thrashing oversized bypass, and observable statistics.
//!
//! 100% platform- and rendering-independent (reusable across GUI and future TUI modules).

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;

use crate::resource::{MemoryPressure, ResourceCategory, ResourceLease, ResourceRegistry};

/// Outcome of inserting a value into a `BoundedCache`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheInsertOutcome {
    /// Entry was stored in the cache (possibly after evicting older unpinned entries).
    Cached { evicted_count: usize },
    /// Entry alone exceeds `max_bytes`, so it was NOT cached to avoid thrashing existing entries.
    /// The caller still retains full-fidelity ownership of the value.
    BypassedOversized,
    /// Cache could not free enough space because all existing entries are currently pinned.
    BypassedAllPinned,
}

/// Observable cache metrics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub current_bytes: usize,
    pub peak_bytes: usize,
    pub max_bytes: usize,
    pub entry_count: usize,
    pub max_entries: usize,
    pub pinned_entries: usize,
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    pub pressure_evictions: u64,
    pub pinned_skips: u64,
    pub oversized_bypasses: u64,
}

impl CacheStats {
    pub fn hit_rate(&self) -> f64 {
        let total = self.hits.saturating_add(self.misses);
        if total == 0 {
            0.0
        } else {
            (self.hits as f64) / (total as f64)
        }
    }
}

struct CacheEntry<V> {
    value: V,
    bytes: usize,
    last_used: u64,
    pin_count: u32,
    _lease: Option<ResourceLease>,
}

/// Bounded LRU cache supporting byte/entry budgets, explicit pinning (never evicts in-use items),
/// memory-pressure trimming, and optional `ResourceRegistry` integration.
pub struct BoundedCache<K, V> {
    entries: HashMap<K, CacheEntry<V>>,
    max_bytes: usize,
    max_entries: usize,
    current_bytes: usize,
    peak_bytes: usize,
    clock: u64,
    hits: u64,
    misses: u64,
    evictions: u64,
    pressure_evictions: u64,
    pinned_skips: u64,
    oversized_bypasses: u64,
    accounting: Option<(Arc<ResourceRegistry>, ResourceCategory)>,
}

impl<K, V> BoundedCache<K, V>
where
    K: Eq + Hash + Clone,
{
    /// Creates a bounded LRU cache without automatic `ResourceRegistry` leasing
    /// (use when cached values such as `Image` already carry their own RAII `ResourceLease`
    /// to avoid double-counting!).
    pub fn new(max_bytes: usize, max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            max_bytes,
            max_entries: max_entries.max(1),
            current_bytes: 0,
            peak_bytes: 0,
            clock: 0,
            hits: 0,
            misses: 0,
            evictions: 0,
            pressure_evictions: 0,
            pinned_skips: 0,
            oversized_bypasses: 0,
            accounting: None,
        }
    }

    /// Enables RAII byte accounting in `registry` under `category` for entries that do NOT
    /// already track themselves via a `ResourceLease`.
    pub fn with_accounting(
        mut self,
        registry: Arc<ResourceRegistry>,
        category: ResourceCategory,
    ) -> Self {
        self.accounting = Some((registry, category));
        self
    }

    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    pub fn max_entries(&self) -> usize {
        self.max_entries
    }

    pub fn current_bytes(&self) -> usize {
        self.current_bytes
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Reconfigures budgets and immediately evicts unpinned LRU entries exceeding the new limits.
    pub fn set_limits(&mut self, max_bytes: usize, max_entries: usize) -> usize {
        self.max_bytes = max_bytes;
        self.max_entries = max_entries.max(1);
        self.evict_until(self.max_bytes, self.max_entries, false)
    }

    /// Looks up `key`, updating its LRU recency timestamp and hit/miss counters.
    pub fn get(&mut self, key: &K) -> Option<&V> {
        self.clock = self.clock.wrapping_add(1);
        let tick = self.clock;
        if let Some(entry) = self.entries.get_mut(key) {
            entry.last_used = tick;
            self.hits += 1;
            Some(&entry.value)
        } else {
            self.misses += 1;
            None
        }
    }

    /// Looks up `key` without modifying recency or statistics.
    pub fn peek(&self, key: &K) -> Option<&V> {
        self.entries.get(key).map(|e| &e.value)
    }

    /// Pins an entry so it will never be evicted while in active use.
    pub fn pin(&mut self, key: &K) -> bool {
        if let Some(entry) = self.entries.get_mut(key) {
            entry.pin_count = entry.pin_count.saturating_add(1);
            true
        } else {
            false
        }
    }

    /// Releases one pin reference on `key`.
    pub fn unpin(&mut self, key: &K) -> bool {
        if let Some(entry) = self.entries.get_mut(key) {
            entry.pin_count = entry.pin_count.saturating_sub(1);
            true
        } else {
            false
        }
    }

    /// Checks whether `key` is currently pinned.
    pub fn is_pinned(&self, key: &K) -> bool {
        self.entries
            .get(key)
            .map(|e| e.pin_count > 0)
            .unwrap_or(false)
    }

    /// Inserts `value` with accounted size `bytes`.
    ///
    /// If `bytes > max_bytes`, returns `CacheInsertOutcome::BypassedOversized` rather than
    /// evicting everything or downscaling the resource.
    pub fn insert(&mut self, key: K, value: V, bytes: usize) -> CacheInsertOutcome {
        if bytes > self.max_bytes {
            self.oversized_bypasses += 1;
            return CacheInsertOutcome::BypassedOversized;
        }

        // Verify upfront that pinned entries (excluding any entry being replaced for `key`)
        // leave enough room so we never destroy a pinned existing key or thrash unpinned items
        // on an impossible insertion.
        let mut pinned_bytes_other = 0usize;
        let mut pinned_count_other = 0usize;
        for (k, entry) in &self.entries {
            if k != &key && entry.pin_count > 0 {
                pinned_bytes_other = pinned_bytes_other.saturating_add(entry.bytes);
                pinned_count_other += 1;
            }
        }
        if pinned_bytes_other.saturating_add(bytes) > self.max_bytes
            || pinned_count_other >= self.max_entries
        {
            self.pinned_skips += 1;
            return CacheInsertOutcome::BypassedAllPinned;
        }

        // Preserve existing pin count if replacing an already-cached key.
        let prev_pins = if let Some(old) = self.entries.remove(&key) {
            self.current_bytes = self.current_bytes.saturating_sub(old.bytes);
            old.pin_count
        } else {
            0
        };

        let target_bytes = self.max_bytes.saturating_sub(bytes);
        let target_entries = self.max_entries.saturating_sub(1);
        let evicted = self.evict_until(target_bytes, target_entries, false);

        if self.current_bytes.saturating_add(bytes) > self.max_bytes
            || self.entries.len() >= self.max_entries
        {
            return CacheInsertOutcome::BypassedAllPinned;
        }

        self.clock = self.clock.wrapping_add(1);
        let lease = self
            .accounting
            .as_ref()
            .map(|(reg, cat)| reg.lease(*cat, bytes));
        self.entries.insert(
            key,
            CacheEntry {
                value,
                bytes,
                last_used: self.clock,
                pin_count: prev_pins,
                _lease: lease,
            },
        );
        self.current_bytes = self.current_bytes.saturating_add(bytes);
        self.peak_bytes = self.peak_bytes.max(self.current_bytes);

        CacheInsertOutcome::Cached {
            evicted_count: evicted,
        }
    }

    /// Explicitly removes an entry (even if pinned) and releases its memory immediately.
    pub fn remove(&mut self, key: &K) -> Option<V> {
        let entry = self.entries.remove(key)?;
        self.current_bytes = self.current_bytes.saturating_sub(entry.bytes);
        Some(entry.value)
    }

    /// Responds to advisory memory pressure by evicting unpinned LRU entries.
    /// Pinned (in-use) entries are always preserved.
    pub fn handle_pressure(&mut self, pressure: MemoryPressure) -> usize {
        let target_bytes = match pressure {
            MemoryPressure::Normal => return 0,
            MemoryPressure::Moderate => self.max_bytes / 2,
            MemoryPressure::High => self.max_bytes / 4,
            MemoryPressure::Critical => 0,
        };
        let target_entries = if pressure == MemoryPressure::Critical {
            0
        } else {
            self.max_entries
        };
        self.evict_until(target_bytes, target_entries, true)
    }

    /// Removes all unpinned entries (e.g., on minimize or explicit trim).
    pub fn clear_unpinned(&mut self) -> usize {
        self.evict_until(0, 0, true)
    }

    /// Removes every entry regardless of pin state (e.g. during full shutdown).
    pub fn clear_all(&mut self) {
        self.entries.clear();
        self.current_bytes = 0;
    }

    /// Returns observable cache metrics.
    pub fn stats(&self) -> CacheStats {
        let pinned_entries = self.entries.values().filter(|e| e.pin_count > 0).count();
        CacheStats {
            current_bytes: self.current_bytes,
            peak_bytes: self.peak_bytes,
            max_bytes: self.max_bytes,
            entry_count: self.entries.len(),
            max_entries: self.max_entries,
            pinned_entries,
            hits: self.hits,
            misses: self.misses,
            evictions: self.evictions,
            pressure_evictions: self.pressure_evictions,
            pinned_skips: self.pinned_skips,
            oversized_bypasses: self.oversized_bypasses,
        }
    }

    /// Resets peak statistics to current live usage.
    pub fn reset_peaks(&mut self) {
        self.peak_bytes = self.current_bytes;
    }

    fn evict_until(
        &mut self,
        target_bytes: usize,
        target_entries: usize,
        is_pressure: bool,
    ) -> usize {
        let mut evicted = 0usize;
        while self.current_bytes > target_bytes || self.entries.len() > target_entries {
            // Find least-recently-used unpinned entry.
            let victim = self
                .entries
                .iter()
                .filter(|(_, e)| e.pin_count == 0)
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone());

            let Some(victim_key) = victim else {
                // Only pinned entries remain; refuse to evict actively used resources!
                if !self.entries.is_empty() {
                    self.pinned_skips += 1;
                }
                break;
            };
            if let Some(removed) = self.entries.remove(&victim_key) {
                self.current_bytes = self.current_bytes.saturating_sub(removed.bytes);
                self.evictions += 1;
                if is_pressure {
                    self.pressure_evictions += 1;
                }
                evicted += 1;
            }
        }
        evicted
    }
}
