//! Read-only animated meters for sampled values such as CPU or memory use.

use super::{Widget, WidgetContext, WidgetId};
use crate::color::Color;
use crate::event::{Event, EventOutcome};
use crate::font::{TextAlign, VerticalAlign};
use crate::math::Rect;
use crate::renderer::Renderer;
use crate::theme::Theme;

/// Geometry of a meter. Rings start at twelve o'clock and fill clockwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeterShape {
    Bar,
    Ring,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeterEasing {
    Linear,
    EaseOutCubic,
}

/// Application-supplied motion policy; use `Instant` for reduced motion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeterMotion {
    Instant,
    Animated {
        duration_ms: u64,
        easing: MeterEasing,
    },
}

impl Default for MeterMotion {
    fn default() -> Self {
        Self::Animated {
            duration_ms: 240,
            easing: MeterEasing::EaseOutCubic,
        }
    }
}

/// A resource reading with a truthful numeric label and a separately animated fill.
///
/// Feed values in `0.0..=1.0` and timestamps from the same clock as `Event::Tick`.
/// The widget does not collect metrics, start timers or allocate an image buffer.
#[derive(Debug, Clone)]
pub struct Meter {
    id: WidgetId,
    bounds: Rect,
    shape: MeterShape,
    motion: MeterMotion,
    value: f32,
    displayed: f32,
    start_value: f32,
    start_ms: u64,
    last_ms: u64,
    pub show_label: bool,
    pub fill_color: Option<Color>,
    pub track_color: Option<Color>,
}

impl Meter {
    /// Non-finite initial values are treated as zero.
    pub fn new(shape: MeterShape, value: f32) -> Self {
        let value = if value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            0.0
        };
        Self {
            id: WidgetId::next(),
            bounds: match shape {
                MeterShape::Bar => Rect::new(0, 0, 200, 36),
                MeterShape::Ring => Rect::new(0, 0, 80, 80),
            },
            shape,
            motion: MeterMotion::default(),
            value,
            displayed: value,
            start_value: value,
            start_ms: 0,
            last_ms: 0,
            show_label: true,
            fill_color: None,
            track_color: None,
        }
    }

    /// Latest reading, also used to render the label immediately.
    pub fn value(&self) -> f32 {
        self.value
    }

    /// Animated fill, independent of the latest numeric reading.
    pub fn displayed_value(&self) -> f32 {
        self.displayed
    }

    /// Sets a new reading. Finite values are clamped; invalid samples are ignored.
    /// Returns true if the reading or fill changed and the meter needs repainting.
    pub fn set_value(&mut self, value: f32, elapsed_ms: u64) -> bool {
        if !value.is_finite() {
            return false;
        }
        let changed = self.advance_animation(elapsed_ms);
        let value = value.clamp(0.0, 1.0);
        if self.value == value {
            return changed;
        }
        self.value = value;
        self.restart();
        true
    }

    /// Updates the motion setting. Disabling motion snaps immediately to the reading.
    /// Changing curves mid-flight starts from the current fill rather than jumping.
    pub fn set_motion(&mut self, motion: MeterMotion, elapsed_ms: u64) -> bool {
        let old_fill = self.displayed;
        self.advance_animation(elapsed_ms);
        if self.motion != motion {
            self.motion = motion;
            self.restart();
        }
        self.displayed != old_fill
    }

    fn restart(&mut self) {
        if matches!(
            self.motion,
            MeterMotion::Instant | MeterMotion::Animated { duration_ms: 0, .. }
        ) {
            self.displayed = self.value;
        }
        self.start_value = self.displayed;
        self.start_ms = self.last_ms;
    }

    /// Advances a frame. Old timestamps cannot rewind an animation.
    /// Returns false once the fill is stationary.
    pub fn advance_animation(&mut self, elapsed_ms: u64) -> bool {
        self.last_ms = self.last_ms.max(elapsed_ms);
        let before = self.displayed;
        self.displayed = match self.motion {
            MeterMotion::Instant | MeterMotion::Animated { duration_ms: 0, .. } => self.value,
            MeterMotion::Animated {
                duration_ms,
                easing,
            } => {
                let elapsed = self.last_ms - self.start_ms;
                if elapsed >= duration_ms {
                    self.value
                } else {
                    let t = (elapsed as f64 / duration_ms as f64) as f32;
                    let fraction = match easing {
                        MeterEasing::Linear => t,
                        MeterEasing::EaseOutCubic => 1.0 - (1.0 - t).powi(3),
                    };
                    (self.start_value + (self.value - self.start_value) * fraction).clamp(
                        self.value.min(self.start_value),
                        self.value.max(self.start_value),
                    )
                }
            }
        };
        self.displayed != before
    }

    fn render_bar(&self, renderer: &mut Renderer<'_>, theme: &Theme, track: Color, fill: Color) {
        let label_height = if self.show_label && self.bounds.height >= 28 {
            18
        } else {
            0
        };
        let bar = Rect::new(
            self.bounds.x,
            self.bounds.y.saturating_add(label_height as i32),
            self.bounds.width,
            self.bounds.height - label_height,
        );
        let radius = theme.border_radius.min(bar.height as f32 * 0.5);
        renderer.fill_rounded_rect(bar, radius, track);
        let width = (bar.width as f64 * f64::from(self.displayed)).round() as u32;
        if width > 0 {
            renderer.fill_rounded_rect(Rect::new(bar.x, bar.y, width, bar.height), radius, fill);
        }
        if label_height > 0 {
            let label = Rect::new(
                self.bounds.x,
                self.bounds.y,
                self.bounds.width,
                label_height,
            );
            self.render_label(renderer, theme, label);
        }
    }

    fn render_label(&self, renderer: &mut Renderer<'_>, theme: &Theme, rect: Rect) {
        renderer.draw_text_in_rect(
            rect,
            &format!("{}%", (self.value * 100.0).round() as u32),
            TextAlign::Center,
            VerticalAlign::Center,
            theme.font_small().with_bold(true),
            theme.text_primary,
        );
    }
}

impl Widget for Meter {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn bounds(&self) -> Rect {
        self.bounds
    }

    fn set_bounds(&mut self, rect: Rect) {
        self.bounds = rect;
    }

    fn handle_event(&mut self, event: &Event, _ctx: &mut WidgetContext<'_>) -> EventOutcome {
        if let Event::Tick { elapsed_ms } = *event {
            if self.advance_animation(elapsed_ms) {
                return EventOutcome::REDRAW;
            }
        }
        EventOutcome::IGNORED
    }

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, _focused: bool) {
        if self.bounds.is_empty() {
            return;
        }
        let track = self.track_color.unwrap_or(theme.scrollbar_track);
        let fill = self.fill_color.unwrap_or(theme.accent);
        renderer.with_clip(self.bounds, |renderer| match self.shape {
            MeterShape::Bar => self.render_bar(renderer, theme, track, fill),
            MeterShape::Ring => {
                renderer.draw_meter_ring(self.bounds, self.displayed, track, fill);
                if self.show_label && self.bounds.width.min(self.bounds.height) >= 48 {
                    self.render_label(renderer, theme, self.bounds);
                }
            }
        });
    }
}
