//! Platform abstraction layer isolating OS windowing, timers, clipboard, and blitting.
//!
//! Windows is the primary native backend (`windows.rs`). A cross-platform `HeadlessBackend`
//! is always available for deterministic framebuffer testing, input simulation, and benchmarks.
//! Linux (X11/Wayland) or custom OS backends can implement `PlatformBackend` without changing
//! any rendering, PNG, layout, or widget code.

#[cfg(not(target_os = "windows"))]
pub mod stub;
#[cfg(target_os = "windows")]
pub mod windows;

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::event::{CursorIcon, Event, LocalTime};
use crate::framebuffer::Framebuffer;
use crate::math::{validate_dimensions, DimensionError, Rect, Size};
use crate::renderer::Renderer;
use crate::resource::ProcessMetrics;

/// Errors returned by platform backends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatformError {
    WindowCreationFailed(String),
    BackendUnavailable(String),
    Dimension(DimensionError),
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlatformError::WindowCreationFailed(msg) => {
                write!(f, "failed to create native window: {}", msg)
            }
            PlatformError::BackendUnavailable(msg) => {
                write!(f, "platform backend unavailable: {}", msg)
            }
            PlatformError::Dimension(err) => write!(f, "{}", err),
        }
    }
}

impl std::error::Error for PlatformError {}

impl From<DimensionError> for PlatformError {
    fn from(value: DimensionError) -> Self {
        PlatformError::Dimension(value)
    }
}

/// Configuration for creating a native or headless application window.
#[derive(Debug, Clone)]
pub struct WindowConfig {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub min_width: u32,
    pub min_height: u32,
    pub resizable: bool,
    /// Periodic timer tick interval in milliseconds (e.g. 250 ms for clock & caret blink).
    pub tick_interval_ms: u32,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: String::from("OxideGUI Application"),
            width: 1280,
            height: 760,
            min_width: 640,
            min_height: 420,
            resizable: true,
            tick_interval_ms: 250,
        }
    }
}

/// Trait providing platform-specific services (clipboard, local clock) to `AppControl`.
pub trait PlatformServices {
    fn get_clipboard_text(&self) -> Option<String>;
    fn set_clipboard_text(&mut self, text: &str);
    fn local_time(&self) -> LocalTime;
}

/// Control handle passed to `AppHandler` callbacks to request redraws, change cursor/title,
/// access clipboard/clock, or close the window cleanly.
pub struct AppControl<'a> {
    redraw_requested: bool,
    dirty_rect: Option<Rect>,
    exit_requested: bool,
    cursor: CursorIcon,
    new_title: Option<String>,
    requested_window_size: Option<Size>,
    requested_animation_ticks: Option<bool>,
    window_size: Size,
    elapsed_ms: u64,
    window_minimized: bool,
    services: &'a mut dyn PlatformServices,
}

impl<'a> AppControl<'a> {
    pub(crate) fn new(
        window_size: Size,
        cursor: CursorIcon,
        elapsed_ms: u64,
        services: &'a mut dyn PlatformServices,
    ) -> Self {
        Self {
            redraw_requested: false,
            dirty_rect: None,
            exit_requested: false,
            cursor,
            new_title: None,
            requested_window_size: None,
            requested_animation_ticks: None,
            window_size,
            elapsed_ms,
            window_minimized: false,
            services,
        }
    }

    pub(crate) fn with_minimized(mut self, minimized: bool) -> Self {
        self.window_minimized = minimized;
        self
    }

    #[inline]
    pub fn request_redraw(&mut self) {
        self.redraw_requested = true;
        self.dirty_rect = Some(Rect::new(
            0,
            0,
            self.window_size.width,
            self.window_size.height,
        ));
    }

    /// Requests a partial redraw of `rect` (merged with any previously requested dirty region).
    /// Include both old and new bounds, including shadows and other effects, when content moves.
    /// The render callback must redraw the complete scene within the supplied renderer clip.
    #[inline]
    pub fn request_redraw_rect(&mut self, rect: Rect) {
        if rect.is_empty() {
            return;
        }
        self.redraw_requested = true;
        self.dirty_rect = Some(match self.dirty_rect {
            Some(existing) => existing.union(rect),
            None => rect,
        });
    }

    #[inline]
    pub fn is_window_minimized(&self) -> bool {
        self.window_minimized
    }

    #[inline]
    pub(crate) fn dirty_rect(&self) -> Option<Rect> {
        self.dirty_rect
    }

    #[inline]
    pub fn request_exit(&mut self) {
        self.exit_requested = true;
    }

    #[inline]
    pub fn set_cursor(&mut self, cursor: CursorIcon) {
        self.cursor = cursor;
    }

    #[inline]
    pub fn set_title(&mut self, title: impl Into<String>) {
        self.new_title = Some(title.into());
    }

    /// Requests a new native client-area size for the existing application window.
    ///
    /// The platform applies this after the current event callback returns and reports the
    /// resulting dimensions through `Event::Resize`. Requests are validated against the
    /// framebuffer limits first. Configure `WindowConfig` minimum dimensions low enough to
    /// allow the compact state.
    pub fn request_window_resize(&mut self, size: Size) -> Result<(), DimensionError> {
        validate_dimensions(size.width, size.height)?;
        self.requested_window_size = Some(size);
        Ok(())
    }

    /// Requests high-frequency platform ticks while an animation is active.
    ///
    /// Native backends temporarily use their animation cadence while enabled, then restore
    /// `WindowConfig::tick_interval_ms` when disabled. This avoids keeping an idle application
    /// on a busy animation timer.
    pub fn request_animation_ticks(&mut self, active: bool) {
        self.requested_animation_ticks = Some(active);
    }

    #[inline]
    pub fn window_size(&self) -> Size {
        self.window_size
    }

    /// Monotonic milliseconds since this platform window started.
    #[inline]
    pub fn elapsed_ms(&self) -> u64 {
        self.elapsed_ms
    }

    #[inline]
    pub fn get_clipboard_text(&self) -> Option<String> {
        self.services.get_clipboard_text()
    }

    #[inline]
    pub fn set_clipboard_text(&mut self, text: &str) {
        self.services.set_clipboard_text(text);
    }

    #[inline]
    pub fn local_time(&self) -> LocalTime {
        self.services.local_time()
    }

    #[inline]
    pub(crate) fn redraw_requested(&self) -> bool {
        self.redraw_requested
    }

    #[inline]
    pub(crate) fn exit_requested(&self) -> bool {
        self.exit_requested
    }

    #[inline]
    pub(crate) fn cursor(&self) -> CursorIcon {
        self.cursor
    }

    #[inline]
    pub(crate) fn take_new_title(&mut self) -> Option<String> {
        self.new_title.take()
    }

    #[inline]
    pub(crate) fn take_requested_window_size(&mut self) -> Option<Size> {
        self.requested_window_size.take()
    }

    #[inline]
    pub(crate) fn take_requested_animation_ticks(&mut self) -> Option<bool> {
        self.requested_animation_ticks.take()
    }
}

/// Application callback interface driven by any `PlatformBackend`.
pub trait AppHandler {
    /// Handles a window, mouse, keyboard, or timer event.
    fn on_event(&mut self, event: &Event, control: &mut AppControl<'_>);

    /// Renders the application's UI into the framebuffer.
    ///
    /// The renderer may be clipped to a requested damage region. Redraw all layers
    /// intersecting that clip in order and preserve the backend's clip stack.
    fn on_render(&mut self, renderer: &mut Renderer<'_>, control: &mut AppControl<'_>);
}

/// Abstraction implemented by OS-specific backends (Windows, future Linux/custom OS).
pub trait PlatformBackend {
    fn run(
        &mut self,
        config: WindowConfig,
        handler: &mut dyn AppHandler,
    ) -> Result<(), PlatformError>;
}

/// Launches an application using the current OS's native platform backend.
pub fn run_app<H: AppHandler>(config: WindowConfig, mut handler: H) -> Result<(), PlatformError> {
    #[cfg(target_os = "windows")]
    {
        let mut backend = windows::WindowsBackend::new();
        backend.run(config, &mut handler)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut backend = stub::StubBackend;
        backend.run(config, &mut handler)
    }
}

/// Queries live OS process metrics (working set, private memory, handles, GDI/USER objects, threads).
///
/// Unsupported metrics on a given OS are honestly reported as `None`.
pub fn query_process_metrics() -> ProcessMetrics {
    #[cfg(target_os = "windows")]
    {
        windows::query_windows_process_metrics()
    }
    #[cfg(not(target_os = "windows"))]
    {
        stub::query_stub_process_metrics()
    }
}

/// Fallback UTC wall-clock helper built strictly on `std::time::SystemTime`.
pub fn utc_time_now() -> LocalTime {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = (rem / 3600) as u8;
    let minute = ((rem % 3600) / 60) as u8;
    let second = (rem % 60) as u8;
    // Civil date from days since 1970-01-01 (Howard Hinnant algorithm).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as u16;
    LocalTime {
        year,
        month: m as u8,
        day: d as u8,
        hour,
        minute,
        second,
    }
}

/// In-memory platform services used by `HeadlessBackend`.
#[derive(Debug, Default)]
pub struct HeadlessServices {
    pub clipboard: Option<String>,
    pub fixed_time: Option<LocalTime>,
}

impl PlatformServices for HeadlessServices {
    fn get_clipboard_text(&self) -> Option<String> {
        self.clipboard.clone()
    }

    fn set_clipboard_text(&mut self, text: &str) {
        self.clipboard = Some(text.to_string());
    }

    fn local_time(&self) -> LocalTime {
        self.fixed_time.unwrap_or_else(utc_time_now)
    }
}

// None means a full redraw whenever dirty is true.
pub(crate) fn merge_damage(dirty: bool, pending: Option<Rect>, next: Option<Rect>) -> Option<Rect> {
    if !dirty {
        return next;
    }
    match (pending, next) {
        (Some(a), Some(b)) => Some(a.union(b)),
        _ => None,
    }
}

/// Deterministic, zero-unsafe offscreen backend for automated GUI testing and benchmarking.
pub struct HeadlessBackend {
    pub framebuffer: Framebuffer,
    pub services: HeadlessServices,
    pub cursor: CursorIcon,
    pub title: String,
    pub dirty: bool,
    pending_damage: Option<Rect>,
    pub minimized: bool,
    pub exit_requested: bool,
    pub render_count: usize,
    pub skipped_minimized_renders: usize,
    start_instant: std::time::Instant,
}

impl HeadlessBackend {
    pub fn new(width: u32, height: u32) -> Result<Self, DimensionError> {
        Ok(Self {
            framebuffer: Framebuffer::new(width, height)?,
            services: HeadlessServices::default(),
            cursor: CursorIcon::Default,
            title: String::from("Headless"),
            dirty: true,
            pending_damage: None,
            minimized: false,
            exit_requested: false,
            render_count: 0,
            skipped_minimized_renders: 0,
            start_instant: std::time::Instant::now(),
        })
    }

    /// Dispatches a synthetic event to `handler`.
    pub fn dispatch(&mut self, handler: &mut dyn AppHandler, event: &Event) {
        if let Event::Resize { size } = *event {
            if self.framebuffer.resize(size.width, size.height).is_ok() {
                self.dirty = true;
                self.pending_damage = None;
            }
        } else if let Event::VisibilityChanged { visible, minimized } = *event {
            let was_hidden = self.minimized;
            self.minimized = minimized || !visible;
            if was_hidden && !self.minimized {
                self.dirty = true;
                self.framebuffer.mark_all_dirty();
                self.pending_damage = None;
            }
        }
        let size = Size::new(self.framebuffer.width(), self.framebuffer.height());
        let mut control = AppControl::new(
            size,
            self.cursor,
            self.start_instant.elapsed().as_millis() as u64,
            &mut self.services,
        )
        .with_minimized(self.minimized);
        handler.on_event(event, &mut control);
        let requested_size = control.take_requested_window_size();
        let _requested_animation_ticks = control.take_requested_animation_ticks();
        if control.redraw_requested() {
            self.pending_damage =
                merge_damage(self.dirty, self.pending_damage, control.dirty_rect());
            self.dirty = true;
        }
        if control.exit_requested() {
            self.exit_requested = true;
        }
        self.cursor = control.cursor();
        if let Some(title) = control.take_new_title() {
            self.title = title;
        }
        drop(control);
        if let Some(size) = requested_size {
            if self.framebuffer.resize(size.width, size.height).is_ok() {
                self.dirty = true;
                self.pending_damage = None;
                let mut resize_control = AppControl::new(
                    size,
                    self.cursor,
                    self.start_instant.elapsed().as_millis() as u64,
                    &mut self.services,
                )
                .with_minimized(self.minimized);
                handler.on_event(&Event::Resize { size }, &mut resize_control);
                if resize_control.redraw_requested() {
                    self.pending_damage =
                        merge_damage(self.dirty, self.pending_damage, resize_control.dirty_rect());
                    self.dirty = true;
                }
                if resize_control.exit_requested() {
                    self.exit_requested = true;
                }
                self.cursor = resize_control.cursor();
                if let Some(title) = resize_control.take_new_title() {
                    self.title = title;
                }
            }
        }
    }

    /// Renders a frame only if the backend is dirty and not minimized (matching native behavior).
    /// Returns `true` if rendering occurred.
    pub fn render_if_dirty(&mut self, handler: &mut dyn AppHandler) -> bool {
        if self.minimized {
            if self.dirty {
                self.skipped_minimized_renders += 1;
            }
            return false;
        }
        if !self.dirty {
            return false;
        }
        let size = Size::new(self.framebuffer.width(), self.framebuffer.height());
        let mut control = AppControl::new(
            size,
            self.cursor,
            self.start_instant.elapsed().as_millis() as u64,
            &mut self.services,
        )
        .with_minimized(self.minimized);
        {
            let mut renderer = Renderer::new(&mut self.framebuffer);
            if let Some(damage) = self.pending_damage {
                renderer.with_clip(damage, |renderer| handler.on_render(renderer, &mut control));
            } else {
                handler.on_render(&mut renderer, &mut control);
            }
        }
        self.dirty = control.redraw_requested();
        self.pending_damage = control.dirty_rect();
        if control.exit_requested() {
            self.exit_requested = true;
        }
        self.cursor = control.cursor();
        if let Some(title) = control.take_new_title() {
            self.title = title;
        }
        self.framebuffer.clear_dirty();
        self.render_count += 1;
        true
    }
}
