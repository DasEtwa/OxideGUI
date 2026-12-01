//! Platform-neutral, overflow-safe RAII resource accounting, memory budgets, and diagnostics.
//!
//! Designed to be shared across graphical (GUI) and text-based (TUI) applications without
//! depending on any OS windowing or pixel-rendering backend.
//!
//! ## Units
//! All byte counters use exact bytes (`u64`). Helper functions explicitly distinguish
//! binary mebibytes (`MiB` = 1,048,576 bytes) from decimal megabytes (`MB` = 1,000,000 bytes).

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

/// Binary kibibyte (1,024 bytes).
pub const KIB: u64 = 1024;
/// Binary mebibyte (1,048,576 bytes).
pub const MIB: u64 = 1024 * 1024;
/// Decimal megabyte (1,000,000 bytes).
pub const DECIMAL_MB: u64 = 1_000_000;

/// Converts bytes to binary mebibytes (`MiB`, 1,048,576 bytes).
#[inline]
pub fn bytes_to_mib(bytes: u64) -> f64 {
    (bytes as f64) / (MIB as f64)
}

/// Converts bytes to decimal megabytes (`MB`, 1,000,000 bytes).
#[inline]
pub fn bytes_to_decimal_mb(bytes: u64) -> f64 {
    (bytes as f64) / (DECIMAL_MB as f64)
}

/// Formats a byte count cleanly showing both `MiB` and decimal `MB` (or `KiB` for small values).
pub fn format_bytes_dual(bytes: u64) -> String {
    if bytes >= MIB {
        format!(
            "{:.2} MiB ({:.2} MB)",
            bytes_to_mib(bytes),
            bytes_to_decimal_mb(bytes)
        )
    } else if bytes >= KIB {
        format!("{:.1} KiB ({} B)", (bytes as f64) / (KIB as f64), bytes)
    } else {
        format!("{} B", bytes)
    }
}

/// Logical resource buckets tracked by OxideGUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum ResourceCategory {
    /// Primary and offscreen layer pixel buffers (`Framebuffer`).
    Framebuffer = 0,
    /// Compressed or raw asset file bytes held in RAM (e.g. PNG/text bytes).
    RawAssetBytes = 1,
    /// Decoded full-resolution RGBA pixel buffers (`Image`).
    DecodedImage = 2,
    /// Derived/scaled image cache entries (evictable).
    ImageCache = 3,
    /// Font / rasterized glyph cache entries (evictable).
    GlyphCache = 4,
    /// Retained widget state, text buffers, layout state, window metadata.
    WidgetState = 5,
    /// Queued input and application events.
    EventQueue = 6,
    /// Miscellaneous framework-owned heap allocations.
    Other = 7,
}

impl ResourceCategory {
    pub const COUNT: usize = 8;

    pub const ALL: [ResourceCategory; Self::COUNT] = [
        ResourceCategory::Framebuffer,
        ResourceCategory::RawAssetBytes,
        ResourceCategory::DecodedImage,
        ResourceCategory::ImageCache,
        ResourceCategory::GlyphCache,
        ResourceCategory::WidgetState,
        ResourceCategory::EventQueue,
        ResourceCategory::Other,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            ResourceCategory::Framebuffer => "Framebuffers",
            ResourceCategory::RawAssetBytes => "Raw Asset Bytes",
            ResourceCategory::DecodedImage => "Decoded Images",
            ResourceCategory::ImageCache => "Image Cache",
            ResourceCategory::GlyphCache => "Glyph Cache",
            ResourceCategory::WidgetState => "Widget State",
            ResourceCategory::EventQueue => "Event Queues",
            ResourceCategory::Other => "Other",
        }
    }
}

/// Advisory memory pressure level used to trim evictable caches without losing app state
/// or silently downgrading active image quality.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum MemoryPressure {
    #[default]
    Normal,
    /// Trim caches down to 50% of configured budget.
    Moderate,
    /// Trim caches down to 25% of configured budget.
    High,
    /// Evict all unpinned cache entries immediately.
    Critical,
}

/// Configurable budgets for **evictable** caches only.
///
/// Budgets never impose a hard crash cap on mandatory display framebuffers or silently
/// downsample a 4K image. Oversized active resources bypass evictable caches cleanly at
/// full fidelity and are tracked transparently in `ResourceRegistry`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceBudget {
    /// Max bytes retained in derived/scaled image caches (default: 16 MiB).
    pub image_cache_max_bytes: usize,
    /// Max bytes retained in decoded-asset LRU caches (default: 24 MiB).
    pub decoded_cache_max_bytes: usize,
    /// Max bytes retained in glyph/text caches (default: 4 MiB).
    pub glyph_cache_max_bytes: usize,
    /// Max logical entries in each cache (default: 128).
    pub max_cache_entries: usize,
    /// Bounded event queue capacity (default: 1024).
    pub event_queue_capacity: usize,
}

impl Default for ResourceBudget {
    fn default() -> Self {
        Self {
            image_cache_max_bytes: 16 * 1024 * 1024,
            decoded_cache_max_bytes: 24 * 1024 * 1024,
            glyph_cache_max_bytes: 4 * 1024 * 1024,
            max_cache_entries: 128,
            event_queue_capacity: 1024,
        }
    }
}

/// Snapshot of a single resource category's accounting counters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CategorySnapshot {
    pub current_bytes: u64,
    pub peak_bytes: u64,
    pub live_count: u64,
    pub peak_count: u64,
    pub total_allocations: u64,
    pub total_deallocations: u64,
}

/// Point-in-time snapshot of all framework-tracked memory and allocation counts.
///
/// Note on measurement boundaries:
/// - Tracks exact capacity (`capacity() * size_of::<T>()`) of framework-owned buffers
///   registered via RAII `ResourceLease`s, avoiding double counting across `Arc`-shared images.
/// - Does NOT include OS DLL mappings, thread stacks, Rust stdlib internals, or allocator
///   fragmentation/retained free-lists; compare alongside `ProcessMetrics` to observe those.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceSnapshot {
    pub categories: [CategorySnapshot; ResourceCategory::COUNT],
    pub total_current_bytes: u64,
    pub total_peak_bytes: u64,
}

impl ResourceSnapshot {
    #[inline]
    pub fn category(&self, cat: ResourceCategory) -> CategorySnapshot {
        self.categories[cat as usize]
    }
}

impl fmt::Display for ResourceSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "Framework-Owned Memory: {} (peak {})",
            format_bytes_dual(self.total_current_bytes),
            format_bytes_dual(self.total_peak_bytes)
        )?;
        for cat in ResourceCategory::ALL {
            let s = self.category(cat);
            writeln!(
                f,
                "  {:<16}: cur {:>22} | peak {:>22} | live {:>6} (allocs {}, frees {})",
                cat.label(),
                format_bytes_dual(s.current_bytes),
                format_bytes_dual(s.peak_bytes),
                s.live_count,
                s.total_allocations,
                s.total_deallocations
            )?;
        }
        Ok(())
    }
}

/// OS-reported process metrics (working set, private usage, handles, GDI/USER objects, threads).
///
/// Fields are `Option` so unsupported platforms report `None` honestly rather than fabricating zeros.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProcessMetrics {
    /// Resident physical memory pages (includes shared system DLLs and allocator free-lists).
    pub working_set_bytes: Option<u64>,
    /// Peak resident working set reported by OS.
    pub peak_working_set_bytes: Option<u64>,
    /// Private committed virtual bytes (`PrivateUsage` on Windows; excludes shared DLL code).
    pub private_usage_bytes: Option<u64>,
    /// Open kernel handles (`GetProcessHandleCount` on Windows).
    pub handle_count: Option<u32>,
    /// Open Win32 GDI handles (`GetGuiResources(GR_GDIOBJECTS)`).
    pub gdi_object_count: Option<u32>,
    /// Open Win32 USER handles (`GetGuiResources(GR_USEROBJECTS)`).
    pub user_object_count: Option<u32>,
    /// Active OS thread count for the current process.
    pub thread_count: Option<u32>,
}

struct AtomicCategoryCounters {
    current_bytes: AtomicU64,
    peak_bytes: AtomicU64,
    live_count: AtomicU64,
    peak_count: AtomicU64,
    total_allocations: AtomicU64,
    total_deallocations: AtomicU64,
}

impl AtomicCategoryCounters {
    fn new() -> Self {
        Self {
            current_bytes: AtomicU64::new(0),
            peak_bytes: AtomicU64::new(0),
            live_count: AtomicU64::new(0),
            peak_count: AtomicU64::new(0),
            total_allocations: AtomicU64::new(0),
            total_deallocations: AtomicU64::new(0),
        }
    }

    fn snapshot(&self) -> CategorySnapshot {
        CategorySnapshot {
            current_bytes: self.current_bytes.load(Ordering::Relaxed),
            peak_bytes: self.peak_bytes.load(Ordering::Relaxed),
            live_count: self.live_count.load(Ordering::Relaxed),
            peak_count: self.peak_count.load(Ordering::Relaxed),
            total_allocations: self.total_allocations.load(Ordering::Relaxed),
            total_deallocations: self.total_deallocations.load(Ordering::Relaxed),
        }
    }

    fn reset_peaks(&self) {
        let cur_b = self.current_bytes.load(Ordering::Relaxed);
        let cur_c = self.live_count.load(Ordering::Relaxed);
        self.peak_bytes.store(cur_b, Ordering::Relaxed);
        self.peak_count.store(cur_c, Ordering::Relaxed);
    }
}

#[inline]
fn atomic_saturating_add_peak(cur: &AtomicU64, peak: &AtomicU64, delta: u64) -> u64 {
    let mut prev = cur.load(Ordering::Relaxed);
    loop {
        let next = prev.saturating_add(delta);
        match cur.compare_exchange_weak(prev, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => {
                peak.fetch_max(next, Ordering::Relaxed);
                return next;
            }
            Err(observed) => prev = observed,
        }
    }
}

#[inline]
fn atomic_saturating_sub(cur: &AtomicU64, delta: u64) -> u64 {
    let mut prev = cur.load(Ordering::Relaxed);
    loop {
        let next = prev.saturating_sub(delta);
        match cur.compare_exchange_weak(prev, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return next,
            Err(observed) => prev = observed,
        }
    }
}

/// Lock-free, overflow-safe resource accounting registry.
///
/// Uses atomic counters with negligible overhead in release builds and RAII `ResourceLease`
/// handles to guarantee deterministic cleanup on drop.
pub struct ResourceRegistry {
    categories: [AtomicCategoryCounters; ResourceCategory::COUNT],
    total_current_bytes: AtomicU64,
    total_peak_bytes: AtomicU64,
}

impl Default for ResourceRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for ResourceRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResourceRegistry")
            .field("snapshot", &self.snapshot())
            .finish()
    }
}

static GLOBAL_REGISTRY: OnceLock<Arc<ResourceRegistry>> = OnceLock::new();

impl ResourceRegistry {
    /// Creates an isolated registry (ideal for deterministic tests or independent TUI/GUI apps).
    pub fn new() -> Self {
        Self {
            categories: std::array::from_fn(|_| AtomicCategoryCounters::new()),
            total_current_bytes: AtomicU64::new(0),
            total_peak_bytes: AtomicU64::new(0),
        }
    }

    /// Creates a shareable `Arc<ResourceRegistry>`.
    pub fn new_shared() -> Arc<Self> {
        Arc::new(Self::new())
    }

    /// Returns the process-wide default framework resource registry.
    pub fn global() -> &'static Arc<Self> {
        GLOBAL_REGISTRY.get_or_init(|| Arc::new(Self::new()))
    }

    /// Acquires an RAII lease crediting `bytes` to `category` until dropped or resized.
    pub fn lease(self: &Arc<Self>, category: ResourceCategory, bytes: usize) -> ResourceLease {
        let b = bytes as u64;
        let cat = &self.categories[category as usize];
        cat.total_allocations.fetch_add(1, Ordering::Relaxed);
        atomic_saturating_add_peak(&cat.live_count, &cat.peak_count, 1);
        if b > 0 {
            atomic_saturating_add_peak(&cat.current_bytes, &cat.peak_bytes, b);
            atomic_saturating_add_peak(&self.total_current_bytes, &self.total_peak_bytes, b);
        }
        ResourceLease {
            registry: Arc::clone(self),
            category,
            bytes: b,
        }
    }

    /// Convenience shortcut to acquire a lease from `ResourceRegistry::global()`.
    pub fn lease_global(category: ResourceCategory, bytes: usize) -> ResourceLease {
        Self::global().lease(category, bytes)
    }

    /// Returns a consistent point-in-time snapshot of all resource categories.
    pub fn snapshot(&self) -> ResourceSnapshot {
        let categories = std::array::from_fn(|i| self.categories[i].snapshot());
        ResourceSnapshot {
            categories,
            total_current_bytes: self.total_current_bytes.load(Ordering::Relaxed),
            total_peak_bytes: self.total_peak_bytes.load(Ordering::Relaxed),
        }
    }

    /// Resets peak high-water marks back to current live values.
    pub fn reset_peaks(&self) {
        for cat in &self.categories {
            cat.reset_peaks();
        }
        let cur = self.total_current_bytes.load(Ordering::Relaxed);
        self.total_peak_bytes.store(cur, Ordering::Relaxed);
    }

    fn update_bytes(&self, category: ResourceCategory, old_bytes: u64, new_bytes: u64) {
        let cat = &self.categories[category as usize];
        if new_bytes > old_bytes {
            let diff = new_bytes - old_bytes;
            atomic_saturating_add_peak(&cat.current_bytes, &cat.peak_bytes, diff);
            atomic_saturating_add_peak(&self.total_current_bytes, &self.total_peak_bytes, diff);
        } else if old_bytes > new_bytes {
            let diff = old_bytes - new_bytes;
            atomic_saturating_sub(&cat.current_bytes, diff);
            atomic_saturating_sub(&self.total_current_bytes, diff);
        }
    }

    fn release(&self, category: ResourceCategory, bytes: u64) {
        let cat = &self.categories[category as usize];
        cat.total_deallocations.fetch_add(1, Ordering::Relaxed);
        atomic_saturating_sub(&cat.live_count, 1);
        if bytes > 0 {
            atomic_saturating_sub(&cat.current_bytes, bytes);
            atomic_saturating_sub(&self.total_current_bytes, bytes);
        }
    }
}

/// Deterministic RAII accounting handle: automatically credits on creation, adjusts on resize,
/// and releases exact accounted bytes on `Drop`.
#[derive(Debug)]
pub struct ResourceLease {
    registry: Arc<ResourceRegistry>,
    category: ResourceCategory,
    bytes: u64,
}

impl ResourceLease {
    #[inline]
    pub const fn bytes(&self) -> u64 {
        self.bytes
    }

    #[inline]
    pub const fn category(&self) -> ResourceCategory {
        self.category
    }

    /// Updates the leased byte count (e.g. after `Vec::resize` or `Vec::shrink_to`).
    pub fn resize(&mut self, new_bytes: usize) {
        let nb = new_bytes as u64;
        if nb != self.bytes {
            self.registry.update_bytes(self.category, self.bytes, nb);
            self.bytes = nb;
        }
    }
}

impl Drop for ResourceLease {
    fn drop(&mut self) {
        self.registry.release(self.category, self.bytes);
    }
}
