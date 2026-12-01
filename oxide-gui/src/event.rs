//! Platform-independent input events, keyboard codes, mouse buttons, and cursor icons.

use crate::math::{Point, Size};

/// Mouse button identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Active keyboard modifier flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

/// Platform-independent logical key codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCode {
    Char(char),
    Digit(u8),
    Numpad(u8),
    Enter,
    Tab,
    Backspace,
    Delete,
    Escape,
    Space,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Plus,
    Minus,
    Multiply,
    Divide,
    Period,
    Comma,
    Slash,
    Equals,
    F(u8),
    Shift,
    Control,
    Alt,
    Unknown(u32),
}

/// Standard mouse cursor shapes requested by widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum CursorIcon {
    #[default]
    Default,
    Pointer,
    Text,
    Move,
    ResizeNS,
    ResizeEW,
    ResizeNWSE,
    ResizeNESW,
    NotAllowed,
}

/// Wall-clock local time snapshot provided by the platform backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LocalTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

/// Input and window lifecycle events delivered from a `PlatformBackend` to an application.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    MouseMove {
        pos: Point,
        modifiers: Modifiers,
    },
    MouseDown {
        pos: Point,
        button: MouseButton,
        clicks: u8,
        modifiers: Modifiers,
    },
    MouseUp {
        pos: Point,
        button: MouseButton,
        modifiers: Modifiers,
    },
    MouseWheel {
        pos: Point,
        delta_x: f32,
        delta_y: f32,
        modifiers: Modifiers,
    },
    KeyDown {
        key: KeyCode,
        modifiers: Modifiers,
        repeat: bool,
    },
    KeyUp {
        key: KeyCode,
        modifiers: Modifiers,
    },
    CharInput {
        ch: char,
        modifiers: Modifiers,
    },
    Resize {
        size: Size,
    },
    FocusChanged {
        focused: bool,
    },
    /// Delivered when the host window is minimized, hidden, or restored/exposed.
    VisibilityChanged {
        visible: bool,
        minimized: bool,
    },
    Tick {
        elapsed_ms: u64,
    },
    CloseRequested,
}

/// Outcome returned by widgets and containers after processing an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EventOutcome {
    /// Whether the event was handled and should not propagate further.
    pub consumed: bool,
    /// Whether visual state changed and requires repainting.
    pub redraw: bool,
    /// Optional cursor shape hint from the hovered/active widget.
    pub cursor: Option<CursorIcon>,
}

impl EventOutcome {
    pub const IGNORED: Self = Self {
        consumed: false,
        redraw: false,
        cursor: None,
    };

    pub const CONSUMED: Self = Self {
        consumed: true,
        redraw: true,
        cursor: None,
    };

    pub const REDRAW: Self = Self {
        consumed: false,
        redraw: true,
        cursor: None,
    };

    #[inline]
    pub const fn with_cursor(mut self, cursor: CursorIcon) -> Self {
        self.cursor = Some(cursor);
        self
    }

    #[inline]
    pub fn merge(&mut self, other: EventOutcome) {
        self.consumed |= other.consumed;
        self.redraw |= other.redraw;
        if other.cursor.is_some() {
            self.cursor = other.cursor;
        }
    }
}
