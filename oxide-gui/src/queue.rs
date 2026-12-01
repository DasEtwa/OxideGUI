//! Bounded event queue with high-rate event coalescing, explicit backpressure for
//! reliable input events, and a fair round-robin multi-instance update scheduler.
//!
//! 100% platform-independent and reusable by both GUI and future TUI runtimes.

use std::collections::VecDeque;
use std::fmt;
use std::sync::Arc;

use crate::event::Event;
use crate::resource::{ResourceCategory, ResourceLease, ResourceRegistry};

/// Error returned when a reliable event cannot be enqueued because the bounded queue is full
/// of reliable events (explicit backpressure — never silently dropped!).
#[derive(Debug, Clone, PartialEq)]
pub struct QueueBackpressureError {
    pub capacity: usize,
    pub event: Event,
}

impl fmt::Display for QueueBackpressureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "event queue backpressure: capacity {} exhausted by reliable events",
            self.capacity
        )
    }
}

impl std::error::Error for QueueBackpressureError {}

/// Observable metrics for `BoundedEventQueue`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QueueStats {
    pub len: usize,
    pub capacity: usize,
    pub peak_len: usize,
    pub total_pushed: u64,
    pub total_popped: u64,
    pub coalesced_mouse_moves: u64,
    pub coalesced_resizes: u64,
    pub coalesced_ticks: u64,
    pub coalesced_wheels: u64,
    pub backpressure_events: u64,
    pub allocated_bytes: usize,
}

/// Returns `true` for high-rate replaceable events that may safely coalesce.
/// Reliable events (`MouseDown`, `MouseUp`, `KeyDown`, `KeyUp`, `CharInput`,
/// `FocusChanged`, `VisibilityChanged`, `CloseRequested`) always return `false`.
#[inline]
pub fn is_coalesceable_event(event: &Event) -> bool {
    matches!(
        event,
        Event::MouseMove { .. }
            | Event::Resize { .. }
            | Event::Tick { .. }
            | Event::MouseWheel { .. }
    )
}

/// Returns `true` for ephemeral high-rate events that may be shed to make room for a reliable
/// event when the queue is at capacity. `Event::Resize` is intentionally excluded because
/// dropping the only pending resize without a newer replacement desynchronizes window state.
#[inline]
fn is_sheddable_event(event: &Event) -> bool {
    matches!(
        event,
        Event::MouseMove { .. } | Event::Tick { .. } | Event::MouseWheel { .. }
    )
}

/// Bounded event queue preventing unbounded memory growth under input floods.
///
/// - Coalesces replaceable high-rate events (`MouseMove`, `Resize`, `Tick`, `MouseWheel`)
///   in-place without dropping state.
/// - Preserves strict ordering and delivery of all reliable events (`MouseDown/Up`,
///   `KeyDown/Up`, `CharInput`, `CloseRequested`, `FocusChanged`).
/// - Applies explicit backpressure (`Err(QueueBackpressureError)`) rather than growing
///   unboundedly or silently dropping reliable inputs.
pub struct BoundedEventQueue {
    buf: VecDeque<Event>,
    capacity: usize,
    peak_len: usize,
    total_pushed: u64,
    total_popped: u64,
    coalesced_mouse_moves: u64,
    coalesced_resizes: u64,
    coalesced_ticks: u64,
    coalesced_wheels: u64,
    backpressure_events: u64,
    lease: ResourceLease,
}

impl BoundedEventQueue {
    pub fn new(capacity: usize) -> Self {
        Self::with_registry(capacity, Arc::clone(ResourceRegistry::global()))
    }

    pub fn with_registry(capacity: usize, registry: Arc<ResourceRegistry>) -> Self {
        let cap = capacity.max(4);
        let buf = VecDeque::with_capacity(cap);
        let bytes = buf.capacity() * std::mem::size_of::<Event>();
        let lease = registry.lease(ResourceCategory::EventQueue, bytes);
        Self {
            buf,
            capacity: cap,
            peak_len: 0,
            total_pushed: 0,
            total_popped: 0,
            coalesced_mouse_moves: 0,
            coalesced_resizes: 0,
            coalesced_ticks: 0,
            coalesced_wheels: 0,
            backpressure_events: 0,
            lease,
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    #[inline]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Pushes an event, coalescing replaceable high-rate events or returning explicit
    /// backpressure if full of reliable events.
    pub fn push(&mut self, event: Event) -> Result<(), QueueBackpressureError> {
        self.total_pushed += 1;

        // 1. Coalesce replaceable high-rate events into an existing queued slot when safe.
        match &event {
            Event::MouseMove { pos, modifiers } => {
                // Coalesce into the last queued MouseMove if no reliable click occurred after it.
                for existing in self.buf.iter_mut().rev() {
                    match existing {
                        Event::MouseMove {
                            pos: ep,
                            modifiers: em,
                        } => {
                            *ep = *pos;
                            *em = *modifiers;
                            self.coalesced_mouse_moves += 1;
                            return Ok(());
                        }
                        Event::MouseDown { .. } | Event::MouseUp { .. } => break,
                        _ => {}
                    }
                }
            }
            Event::Resize { size } => {
                for existing in self.buf.iter_mut().rev() {
                    if let Event::Resize { size: es } = existing {
                        *es = *size;
                        self.coalesced_resizes += 1;
                        return Ok(());
                    }
                }
            }
            Event::Tick { elapsed_ms } => {
                for existing in self.buf.iter_mut().rev() {
                    if let Event::Tick { elapsed_ms: et } = existing {
                        *et = (*et).max(*elapsed_ms);
                        self.coalesced_ticks += 1;
                        return Ok(());
                    }
                }
            }
            Event::MouseWheel {
                pos,
                delta_x,
                delta_y,
                modifiers,
            } => {
                if let Some(Event::MouseWheel {
                    pos: ep,
                    delta_x: ex,
                    delta_y: ey,
                    modifiers: em,
                }) = self.buf.back_mut()
                {
                    if *em == *modifiers {
                        *ep = *pos;
                        *ex += *delta_x;
                        *ey += *delta_y;
                        self.coalesced_wheels += 1;
                        return Ok(());
                    }
                }
            }
            _ => {}
        }

        // 2. If queue is at capacity, try making room ONLY by dropping an ephemeral replaceable
        //    event (`MouseMove`/`Tick`/`MouseWheel`) when the incoming event is non-ephemeral.
        if self.buf.len() >= self.capacity {
            if is_sheddable_event(&event) {
                self.backpressure_events += 1;
                return Err(QueueBackpressureError {
                    capacity: self.capacity,
                    event,
                });
            }
            if let Some(idx) = self.buf.iter().position(is_sheddable_event) {
                self.buf.remove(idx);
            } else {
                // Full of reliable / state-sync events -> surface explicit backpressure without silent drop!
                self.backpressure_events += 1;
                return Err(QueueBackpressureError {
                    capacity: self.capacity,
                    event,
                });
            }
        }

        self.buf.push_back(event);
        self.peak_len = self.peak_len.max(self.buf.len());
        self.sync_lease();
        Ok(())
    }

    /// Pops the next queued event in FIFO order.
    #[inline]
    pub fn pop(&mut self) -> Option<Event> {
        let ev = self.buf.pop_front()?;
        self.total_popped += 1;
        Some(ev)
    }

    /// Drains up to `max_events` events per frame to bound per-frame input work fairly.
    pub fn drain_bounded(&mut self, max_events: usize) -> Vec<Event> {
        let count = self.buf.len().min(max_events);
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            if let Some(ev) = self.pop() {
                out.push(ev);
            }
        }
        out
    }

    pub fn clear(&mut self) {
        self.buf.clear();
    }

    pub fn stats(&self) -> QueueStats {
        QueueStats {
            len: self.buf.len(),
            capacity: self.capacity,
            peak_len: self.peak_len,
            total_pushed: self.total_pushed,
            total_popped: self.total_popped,
            coalesced_mouse_moves: self.coalesced_mouse_moves,
            coalesced_resizes: self.coalesced_resizes,
            coalesced_ticks: self.coalesced_ticks,
            coalesced_wheels: self.coalesced_wheels,
            backpressure_events: self.backpressure_events,
            allocated_bytes: self.buf.capacity() * std::mem::size_of::<Event>(),
        }
    }

    fn sync_lease(&mut self) {
        self.lease
            .resize(self.buf.capacity() * std::mem::size_of::<Event>());
    }
}

/// Entry tracked by `FairScheduler` representing a live window, widget view, or TUI pane.
#[derive(Debug, Clone)]
pub struct ScheduledInstance {
    pub id: u64,
    pub visible: bool,
    pub occluded: bool,
    pub logic_dirty: bool,
    pub render_dirty: bool,
    pub logic_runs: u64,
    pub render_runs: u64,
    pub skipped_hidden_renders: u64,
}

/// Observable scheduling fairness and work-bounding metrics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SchedulerStats {
    pub total_instances: usize,
    pub visible_instances: usize,
    pub frames_run: u64,
    pub total_logic_dispatches: u64,
    pub total_render_dispatches: u64,
    pub total_skipped_hidden_renders: u64,
    /// Difference between maximum and minimum render runs across visible live instances.
    pub visible_render_fairness_spread: u64,
    /// Difference between maximum and minimum logic runs across all instances.
    pub logic_fairness_spread: u64,
}

/// Round-robin fair scheduler bounding per-frame logic and rendering work across many
/// simultaneously active instances (e.g. 20, 50, or 100 live windows) without starvation.
///
/// - Hidden or fully occluded instances NEVER consume render slots, while still receiving
///   fair logic ticks so background application state stays alive.
#[derive(Debug, Default)]
pub struct FairScheduler {
    instances: Vec<ScheduledInstance>,
    logic_cursor: usize,
    render_cursor: usize,
    frames_run: u64,
    total_logic_dispatches: u64,
    total_render_dispatches: u64,
    total_skipped_hidden_renders: u64,
}

impl FairScheduler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, id: u64, visible: bool) {
        if self.instances.iter().any(|i| i.id == id) {
            return;
        }
        self.instances.push(ScheduledInstance {
            id,
            visible,
            occluded: false,
            logic_dirty: true,
            render_dirty: visible,
            logic_runs: 0,
            render_runs: 0,
            skipped_hidden_renders: 0,
        });
    }

    pub fn unregister(&mut self, id: u64) -> bool {
        if let Some(pos) = self.instances.iter().position(|i| i.id == id) {
            self.instances.remove(pos);
            if !self.instances.is_empty() {
                if pos < self.logic_cursor {
                    self.logic_cursor -= 1;
                }
                if pos < self.render_cursor {
                    self.render_cursor -= 1;
                }
                self.logic_cursor %= self.instances.len();
                self.render_cursor %= self.instances.len();
            } else {
                self.logic_cursor = 0;
                self.render_cursor = 0;
            }
            true
        } else {
            false
        }
    }

    pub fn set_visibility(&mut self, id: u64, visible: bool, occluded: bool) {
        if let Some(inst) = self.instances.iter_mut().find(|i| i.id == id) {
            let was_drawable = inst.visible && !inst.occluded;
            let now_drawable = visible && !occluded;
            inst.visible = visible;
            inst.occluded = occluded;
            // Re-invalidate render automatically when becoming exposed!
            if !was_drawable && now_drawable {
                inst.render_dirty = true;
            }
        }
    }

    pub fn mark_dirty(&mut self, id: u64, logic: bool, render: bool) {
        if let Some(inst) = self.instances.iter_mut().find(|i| i.id == id) {
            inst.logic_dirty |= logic;
            if render {
                if inst.visible && !inst.occluded {
                    inst.render_dirty = true;
                } else {
                    inst.skipped_hidden_renders += 1;
                    self.total_skipped_hidden_renders += 1;
                }
            }
        }
    }

    pub fn mark_all_dirty(&mut self, logic: bool, render: bool) {
        for inst in &mut self.instances {
            inst.logic_dirty |= logic;
            if render {
                if inst.visible && !inst.occluded {
                    inst.render_dirty = true;
                } else {
                    inst.skipped_hidden_renders += 1;
                    self.total_skipped_hidden_renders += 1;
                }
            }
        }
    }

    /// Selects up to `max_logic_updates` dirty instances fairly (round-robin) for logic ticks.
    /// Hidden/occluded instances still participate so background application logic never stalls.
    pub fn next_logic_batch(&mut self, max_logic_updates: usize) -> Vec<u64> {
        let n = self.instances.len();
        if n == 0 || max_logic_updates == 0 {
            return Vec::new();
        }
        let mut selected = Vec::with_capacity(max_logic_updates.min(n));
        let mut checked = 0usize;
        while checked < n && selected.len() < max_logic_updates {
            let idx = self.logic_cursor % n;
            self.logic_cursor = (idx + 1) % n;
            checked += 1;
            let inst = &mut self.instances[idx];
            if inst.logic_dirty {
                inst.logic_dirty = false;
                inst.logic_runs += 1;
                self.total_logic_dispatches += 1;
                selected.push(inst.id);
            }
        }
        selected
    }

    /// Selects up to `max_renders` visible, non-occluded, render-dirty instances fairly.
    /// Hidden and fully occluded instances are strictly skipped.
    pub fn next_render_batch(&mut self, max_renders: usize) -> Vec<u64> {
        self.frames_run += 1;
        let n = self.instances.len();
        if n == 0 || max_renders == 0 {
            return Vec::new();
        }
        let mut selected = Vec::with_capacity(max_renders.min(n));
        let mut checked = 0usize;
        while checked < n && selected.len() < max_renders {
            let idx = self.render_cursor % n;
            self.render_cursor = (idx + 1) % n;
            checked += 1;
            let inst = &mut self.instances[idx];
            if !inst.visible || inst.occluded {
                if inst.render_dirty {
                    inst.render_dirty = false;
                    inst.skipped_hidden_renders += 1;
                    self.total_skipped_hidden_renders += 1;
                }
                continue;
            }
            if inst.render_dirty {
                inst.render_dirty = false;
                inst.render_runs += 1;
                self.total_render_dispatches += 1;
                selected.push(inst.id);
            }
        }
        selected
    }

    pub fn instances(&self) -> &[ScheduledInstance] {
        &self.instances
    }

    pub fn stats(&self) -> SchedulerStats {
        let visible_instances = self
            .instances
            .iter()
            .filter(|i| i.visible && !i.occluded)
            .count();

        let (mut min_r, mut max_r) = (u64::MAX, 0u64);
        let mut any_vis = false;
        let (mut min_l, mut max_l) = (u64::MAX, 0u64);
        for inst in &self.instances {
            min_l = min_l.min(inst.logic_runs);
            max_l = max_l.max(inst.logic_runs);
            if inst.visible && !inst.occluded {
                any_vis = true;
                min_r = min_r.min(inst.render_runs);
                max_r = max_r.max(inst.render_runs);
            }
        }

        SchedulerStats {
            total_instances: self.instances.len(),
            visible_instances,
            frames_run: self.frames_run,
            total_logic_dispatches: self.total_logic_dispatches,
            total_render_dispatches: self.total_render_dispatches,
            total_skipped_hidden_renders: self.total_skipped_hidden_renders,
            visible_render_fairness_spread: if any_vis { max_r - min_r } else { 0 },
            logic_fairness_spread: if self.instances.is_empty() {
                0
            } else {
                max_l - min_l
            },
        }
    }
}
