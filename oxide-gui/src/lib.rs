//! # OxideGUI
//!
//! A standalone, zero-dependency software 2D GUI framework written entirely in Rust,
//! with platform-independent resource management primitives designed for reuse across
//! graphical desktop applications and future terminal UIs (TUIs).
//!
//! ## Highlights
//! - **Zero external Cargo dependencies**: built purely on the Rust standard library and direct
//!   platform FFI isolated inside `oxide_gui::platform`.
//! - **Resource Management & Reliability**: RAII capacity-based memory accounting
//!   (`ResourceRegistry`, `ResourceLease`), bounded pin-aware LRU caches (`BoundedCache`),
//!   coalescing bounded event queues with reliable backpressure (`BoundedEventQueue`),
//!   fair multi-instance scheduling (`FairScheduler`), exact visibility/occlusion culling
//!   (`visibility`), and platform-neutral OS diagnostics (`query_process_metrics`).
//! - **Software 2D Rendering Engine**: RGBA alpha blending, clipping stacks, dirty-region tracking,
//!   layered z-ordered compositing, anti-aliased shapes (rectangles, rounded rectangles, circles,
//!   ellipses), solid/dashed/dotted/outlined/gradient lines, analytic shadows, built-in font engine,
//!   and image scaling up to 4K (`3840x2160` landscape or `2160x3840` portrait).
//! - **Native PNG Support**: complete from-scratch PNG + zlib + DEFLATE (stored, fixed, and dynamic
//!   Huffman) decoder supporting all color types, standard bit depths, all five scanline filters,
//!   transparency (`tRNS` & alpha channels), Adam7 interlacing, and nearest/bilinear scaling.
//! - **Reusable Widget Suite & Layout System**: 20+ interactive widgets, flex/grid/absolute/nested
//!   layouts, light/dark themes, custom accents, and interface scaling.

pub mod cache;
pub mod color;
pub mod event;
pub mod expansion;
pub mod font;
pub mod framebuffer;
pub mod layout;
pub mod math;
pub mod platform;
pub mod png;
pub mod queue;
pub mod renderer;
pub mod resource;
pub mod theme;
pub mod visibility;
pub mod widget;

/// Convenient re-exports for applications consuming OxideGUI.
pub mod prelude {
    pub use crate::cache::{BoundedCache, CacheInsertOutcome, CacheStats};
    pub use crate::color::{Color, Fill, GradientStop, LinearGradient, RadialGradient};
    pub use crate::event::{
        CursorIcon, Event, EventOutcome, KeyCode, LocalTime, Modifiers, MouseButton,
    };
    pub use crate::expansion::{
        CollapseBehavior, Expandable, ExpansionController, ExpansionEasing, ExpansionLifecycle,
        ExpansionState, LazyContent,
    };
    pub use crate::font::{measure_text, FontStyle, TextAlign, VerticalAlign};
    pub use crate::framebuffer::{DirtyRegion, Framebuffer};
    pub use crate::layout::{
        AbsoluteSpec, Align, Direction, FlexLayout, GridLayout, Justify, LayoutNode, SizeConstraint,
    };
    pub use crate::math::{
        validate_dimensions, DimensionError, Edges, Point, PointF, Rect, Size, MAX_LONG_EDGE,
        MAX_SHORT_EDGE,
    };
    pub use crate::platform::{
        query_process_metrics, run_app, AppControl, AppHandler, HeadlessBackend, PlatformBackend,
        PlatformError, WindowConfig,
    };
    pub use crate::png::{
        decode_png, decode_png_file, encode_png, inspect_png_dimensions, inspect_png_header, Image,
        InflateError, PngError, ScaleMode, WeakImage,
    };
    pub use crate::queue::{
        is_coalesceable_event, BoundedEventQueue, FairScheduler, QueueBackpressureError,
        QueueStats, ScheduledInstance, SchedulerStats,
    };
    pub use crate::renderer::{
        LayerCompositor, LineBrush, LineStyle, RenderLayer, Renderer, ShadowStyle, StrokePattern,
    };
    pub use crate::resource::{
        bytes_to_decimal_mb, bytes_to_mib, format_bytes_dual, CategorySnapshot, MemoryPressure,
        ProcessMetrics, ResourceBudget, ResourceCategory, ResourceLease, ResourceRegistry,
        ResourceSnapshot, DECIMAL_MB, KIB, MIB,
    };
    pub use crate::theme::{Theme, ThemeMode, WidgetStyle};
    pub use crate::visibility::{
        compute_visibility, rect_subtract, OcclusionTracker, RenderEfficiencyStats,
        SurfaceDescriptor, VisibilityReport, VisibilityResult, VisibilityState,
    };
    pub use crate::widget::{
        Button, ButtonVariant, Checkbox, ClipboardProvider, Container, ContextMenu, Dropdown,
        FocusManager, IconButton, ImageFit, ImageView, InternalWindow, Label, MemoryClipboard,
        MenuItem, ModalButton, ModalDialog, Orientation, Panel, PasswordInput, ProgressBar,
        RadioGroup, ScrollContainer, Scrollbar, Slider, TabBar, TabItem, TextArea, TextInput,
        ToggleButton, ToggleStyle, TooltipManager, TooltipRequest, Widget, WidgetContext, WidgetId,
        WidgetState, WindowAction, WindowManager,
    };
}
