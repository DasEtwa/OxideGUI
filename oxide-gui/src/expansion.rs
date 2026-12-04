//! Platform-independent expand/collapse animation and optional lazy content storage.
//!
//! An [`ExpansionController`] keeps the host window and compact content alive while an
//! application interpolates its layout between two rectangles. Additional content can be
//! stored in [`LazyContent`] and created only when the expanded view first needs it. Native
//! windows can request the controller's interpolated size through the platform control API.

use std::time::Duration;

use crate::math::{Rect, Size};

/// Easing applied to an expand/collapse transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExpansionEasing {
    /// Constant speed throughout the transition.
    Linear,
    /// Smooth acceleration and deceleration.
    #[default]
    EaseInOut,
    /// Quick start and a gentle finish.
    EaseOut,
}

/// Retention behavior for expanded-only content after collapse completes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CollapseBehavior {
    /// Keep the content allocated and do not pause it.
    KeepActive,
    /// Keep the content allocated, but let it release transient resources while collapsed.
    #[default]
    Pause,
    /// Pause and drop the content. The next expansion will create it again on demand.
    Unload,
}

/// Optional lifecycle hooks for content managed by [`LazyContent`].
pub trait ExpansionLifecycle {
    /// Called when content becomes active. This may happen after a pause or first load.
    fn resume(&mut self) {}

    /// Called when a completed collapse makes the content inactive.
    fn pause(&mut self) {}
}

/// Current state of an expand/collapse transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpansionState {
    Collapsed,
    Expanding,
    Expanded,
    Collapsing,
}

/// Reversible, time-based progress between a compact and expanded layout.
///
/// The controller owns no UI or platform resources. Applications keep their existing window,
/// focus manager, editor buffers, and scroll containers, then use [`Self::interpolate_rect`]
/// to animate the region those widgets occupy. For native window resizing, request the
/// interpolated size through [`crate::platform::AppControl::request_window_resize`]. Advance from
/// `Event::Tick::elapsed_ms`, and request high-frequency ticks only while animation is active.
#[derive(Debug, Clone)]
pub struct ExpansionController {
    progress: f32,
    from: f32,
    target: f32,
    elapsed: Duration,
    segment_duration: Duration,
    duration: Duration,
    easing: ExpansionEasing,
    last_tick_ms: Option<u64>,
}

impl Default for ExpansionController {
    fn default() -> Self {
        Self::new(Duration::from_millis(240))
    }
}

impl ExpansionController {
    pub fn new(duration: Duration) -> Self {
        Self {
            progress: 0.0,
            from: 0.0,
            target: 0.0,
            elapsed: Duration::ZERO,
            segment_duration: Duration::ZERO,
            duration,
            easing: ExpansionEasing::default(),
            last_tick_ms: None,
        }
    }

    pub fn with_easing(mut self, easing: ExpansionEasing) -> Self {
        self.easing = easing;
        self
    }

    /// Requests an endpoint. Calling this during animation reverses from the current
    /// interpolated progress, without resetting the window or its widget state.
    /// Returns `true` when the request changed the target.
    pub fn set_expanded(&mut self, expanded: bool) -> bool {
        let target = if expanded { 1.0 } else { 0.0 };
        if self.target == target {
            return false;
        }

        self.from = self.progress;
        self.target = target;
        self.elapsed = Duration::ZERO;
        self.segment_duration = scale_duration(self.duration, (target - self.progress).abs());

        if self.segment_duration.is_zero() {
            self.progress = target;
        }
        true
    }

    /// Requests an endpoint using the current platform timestamp as the animation origin.
    pub fn set_expanded_at(&mut self, expanded: bool, elapsed_ms: u64) -> bool {
        self.last_tick_ms = Some(elapsed_ms);
        self.set_expanded(expanded)
    }

    /// Advances the transition by elapsed wall time. Returns `true` if progress changed.
    pub fn advance(&mut self, elapsed: Duration) -> bool {
        if !self.is_animating() {
            return false;
        }

        let previous = self.progress;
        self.elapsed = self.elapsed.saturating_add(elapsed);
        if self.elapsed >= self.segment_duration {
            self.progress = self.target;
            self.elapsed = self.segment_duration;
        } else {
            let t = self.elapsed.as_secs_f64() / self.segment_duration.as_secs_f64();
            let eased = apply_easing(t, self.easing) as f32;
            self.progress = self.from + (self.target - self.from) * eased;
        }
        self.progress != previous
    }

    /// Advances from the monotonic timestamp used by `Event::Tick` and the platform control.
    /// Use [`Self::set_expanded_at`] when changing direction from an input event so the elapsed
    /// interval starts at that input, rather than at the previous idle timer tick.
    pub fn advance_to_elapsed_ms(&mut self, elapsed_ms: u64) -> bool {
        let previous = self.last_tick_ms.replace(elapsed_ms);
        previous
            .map(|last| self.advance(Duration::from_millis(elapsed_ms.saturating_sub(last))))
            .unwrap_or(false)
    }

    #[inline]
    pub fn progress(&self) -> f32 {
        self.progress
    }

    #[inline]
    pub fn target_expanded(&self) -> bool {
        self.target >= 1.0
    }

    #[inline]
    pub fn is_animating(&self) -> bool {
        self.progress != self.target
    }

    pub fn state(&self) -> ExpansionState {
        if self.progress == self.target {
            if self.target == 0.0 {
                ExpansionState::Collapsed
            } else {
                ExpansionState::Expanded
            }
        } else if self.target > self.progress {
            ExpansionState::Expanding
        } else {
            ExpansionState::Collapsing
        }
    }

    /// Interpolates a window or widget region between its compact and expanded bounds.
    pub fn interpolate_rect(&self, collapsed: Rect, expanded: Rect) -> Rect {
        let t = self.progress as f64;
        Rect::new(
            lerp_i32(collapsed.x, expanded.x, t),
            lerp_i32(collapsed.y, expanded.y, t),
            lerp_u32(collapsed.width, expanded.width, t),
            lerp_u32(collapsed.height, expanded.height, t),
        )
    }

    /// Interpolates the client-area size of an existing native application window.
    pub fn interpolate_size(&self, collapsed: Size, expanded: Size) -> Size {
        let t = self.progress as f64;
        Size::new(
            lerp_u32(collapsed.width, expanded.width, t),
            lerp_u32(collapsed.height, expanded.height, t),
        )
    }
}

/// Optional expanded-only view/resources with lazy construction and collapse lifecycle handling.
///
/// Keep document state, focus, and scroll positions outside this type. Store only additional
/// expanded view/resources here, so `Unload` can free those resources without losing the user's
/// current work.
#[derive(Debug)]
pub struct LazyContent<T> {
    value: Option<T>,
    behavior: CollapseBehavior,
    active: bool,
}

impl<T: ExpansionLifecycle> LazyContent<T> {
    pub fn new(behavior: CollapseBehavior) -> Self {
        Self {
            value: None,
            behavior,
            active: false,
        }
    }

    /// Constructs the content on first use and returns its stable mutable state thereafter.
    pub fn get_or_init(&mut self, create: impl FnOnce() -> T) -> &mut T {
        if self.value.is_none() {
            self.value = Some(create());
            if self.active {
                self.value
                    .as_mut()
                    .expect("content was just initialized")
                    .resume();
            }
        }
        self.value.as_mut().expect("content was just initialized")
    }

    pub fn get(&self) -> Option<&T> {
        self.value.as_ref()
    }

    pub fn get_mut(&mut self) -> Option<&mut T> {
        self.value.as_mut()
    }

    /// Marks expanded content active. Existing content is resumed; uninitialized content
    /// remains unloaded until [`Self::get_or_init`] is called by the expanded view.
    pub fn activate(&mut self) {
        if !self.active {
            self.active = true;
            if let Some(value) = self.value.as_mut() {
                value.resume();
            }
        }
    }

    /// Applies the configured policy after the animation reaches the collapsed endpoint.
    pub fn collapse_complete(&mut self) {
        if self.active {
            self.active = false;
            if self.behavior != CollapseBehavior::KeepActive {
                if let Some(value) = self.value.as_mut() {
                    value.pause();
                }
            }
        }
        if self.behavior == CollapseBehavior::Unload {
            self.value = None;
        }
    }

    pub fn is_loaded(&self) -> bool {
        self.value.is_some()
    }
}

/// Combines an animation controller with lazy expanded-only state and collapse cleanup.
///
/// Call [`Self::set_expanded`] from the application's expand/collapse control, create
/// expanded-only data through [`Self::content_mut`] when that view is first laid out, and
/// advance from `Event::Tick`. The content is paused or unloaded only after the collapse
/// animation reaches its endpoint; reversing the transition keeps it active.
#[derive(Debug)]
pub struct Expandable<T: ExpansionLifecycle> {
    controller: ExpansionController,
    content: LazyContent<T>,
}

impl<T: ExpansionLifecycle> Expandable<T> {
    pub fn new(duration: Duration, behavior: CollapseBehavior) -> Self {
        Self {
            controller: ExpansionController::new(duration),
            content: LazyContent::new(behavior),
        }
    }

    pub fn with_easing(mut self, easing: ExpansionEasing) -> Self {
        self.controller = self.controller.with_easing(easing);
        self
    }

    /// Starts or reverses the transition and activates expanded content on demand.
    pub fn set_expanded(&mut self, expanded: bool) -> bool {
        let changed = self.controller.set_expanded(expanded);
        if changed && expanded {
            self.content.activate();
        } else if changed && !self.controller.is_animating() {
            self.content.collapse_complete();
        }
        changed
    }

    /// Starts or reverses a transition using [`crate::platform::AppControl::elapsed_ms`].
    pub fn set_expanded_at(&mut self, expanded: bool, elapsed_ms: u64) -> bool {
        let changed = self.controller.set_expanded_at(expanded, elapsed_ms);
        if changed && expanded {
            self.content.activate();
        } else if changed && !self.controller.is_animating() {
            self.content.collapse_complete();
        }
        changed
    }

    /// Advances animation and applies collapse cleanup once the compact endpoint is reached.
    pub fn advance(&mut self, elapsed: Duration) -> bool {
        let changed = self.controller.advance(elapsed);
        if self.controller.state() == ExpansionState::Collapsed && self.content.active {
            self.content.collapse_complete();
        }
        changed
    }

    /// Advances from the monotonic timestamp provided by `Event::Tick`.
    pub fn advance_to_elapsed_ms(&mut self, elapsed_ms: u64) -> bool {
        let changed = self.controller.advance_to_elapsed_ms(elapsed_ms);
        if self.controller.state() == ExpansionState::Collapsed && self.content.active {
            self.content.collapse_complete();
        }
        changed
    }

    pub fn state(&self) -> ExpansionState {
        self.controller.state()
    }

    pub fn progress(&self) -> f32 {
        self.controller.progress()
    }

    pub fn target_expanded(&self) -> bool {
        self.controller.target_expanded()
    }

    pub fn is_animating(&self) -> bool {
        self.controller.is_animating()
    }

    pub fn interpolate_rect(&self, collapsed: Rect, expanded: Rect) -> Rect {
        self.controller.interpolate_rect(collapsed, expanded)
    }

    pub fn interpolate_size(&self, collapsed: Size, expanded: Size) -> Size {
        self.controller.interpolate_size(collapsed, expanded)
    }

    pub fn content(&self) -> &LazyContent<T> {
        &self.content
    }

    pub fn content_mut(&mut self) -> &mut LazyContent<T> {
        &mut self.content
    }
}

fn scale_duration(duration: Duration, scale: f32) -> Duration {
    if scale <= 0.0 || duration.is_zero() {
        Duration::ZERO
    } else {
        duration.mul_f64(scale.clamp(0.0, 1.0) as f64)
    }
}

fn apply_easing(t: f64, easing: ExpansionEasing) -> f64 {
    let t = t.clamp(0.0, 1.0);
    match easing {
        ExpansionEasing::Linear => t,
        ExpansionEasing::EaseInOut => t * t * (3.0 - 2.0 * t),
        ExpansionEasing::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
    }
}

fn lerp_i32(from: i32, to: i32, t: f64) -> i32 {
    (from as f64 + (to as f64 - from as f64) * t)
        .round()
        .clamp(i32::MIN as f64, i32::MAX as f64) as i32
}

fn lerp_u32(from: u32, to: u32, t: f64) -> u32 {
    (from as f64 + (to as f64 - from as f64) * t)
        .round()
        .clamp(0.0, u32::MAX as f64) as u32
}
