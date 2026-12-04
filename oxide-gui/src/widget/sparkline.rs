//! A bounded sparkline for uniformly spaced resource readings.

use std::collections::VecDeque;

use super::{Widget, WidgetContext, WidgetId};
use crate::color::Color;
use crate::event::{Event, EventOutcome};
use crate::math::{PointF, Rect};
use crate::renderer::{LineStyle, Renderer};
use crate::theme::Theme;

/// A fixed-window history, drawn on a stable 0-100% scale.
///
/// The caller supplies samples at a regular cadence and requests a redraw of
/// `bounds()` when they change. Missing samples break the line; they are not zero.
/// New readings are anchored on the right, and empty history doesn't stretch.
#[derive(Debug)]
pub struct Sparkline {
    id: WidgetId,
    bounds: Rect,
    slots: usize,
    samples: VecDeque<Option<f32>>,
    pub color: Option<Color>,
}

impl Sparkline {
    pub const MAX_SAMPLES: usize = 256;

    /// Creates an empty history with a capacity clamped to 2..=MAX_SAMPLES.
    pub fn new(samples: usize) -> Self {
        let slots = samples.clamp(2, Self::MAX_SAMPLES);
        Self {
            id: WidgetId::next(),
            bounds: Rect::new(0, 0, 140, 32),
            slots,
            samples: VecDeque::with_capacity(slots),
            color: None,
        }
    }

    /// Adds one reading in 0..=1. Non-finite values and None create a gap.
    /// Finite out-of-range values are clipped to the scale.
    pub fn push(&mut self, value: Option<f32>) {
        if self.samples.len() == self.slots {
            self.samples.pop_front();
        }
        self.samples
            .push_back(value.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0)));
    }

    /// Returns only the samples already received, oldest first (including gaps).
    pub fn samples(&self) -> impl ExactSizeIterator<Item = Option<f32>> + '_ {
        self.samples.iter().copied()
    }

    pub fn clear(&mut self) {
        self.samples.clear();
    }
}

impl Widget for Sparkline {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn bounds(&self) -> Rect {
        self.bounds
    }

    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }

    fn handle_event(&mut self, _: &Event, _: &mut WidgetContext<'_>) -> EventOutcome {
        EventOutcome::IGNORED
    }

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, _: bool) {
        if self.bounds.width < 5 || self.bounds.height < 5 || self.samples.is_empty() {
            return;
        }

        let left = self.bounds.x as f32 + 2.0;
        let bottom = self.bounds.bottom() as f32 - 2.0;
        let step = (self.bounds.width - 4) as f32 / (self.slots - 1) as f32;
        let height = (self.bounds.height - 4) as f32;
        let color = self.color.unwrap_or(theme.accent);
        let style = LineStyle::solid(color, 1.75);
        let first = self.slots - self.samples.len();

        renderer.with_clip(self.bounds, |r| {
            let mut prev = None;
            let mut connected = false;
            for (i, sample) in self.samples().chain(std::iter::once(None)).enumerate() {
                let point = sample
                    .map(|v| PointF::new(left + (first + i) as f32 * step, bottom - v * height));
                match (prev, point) {
                    (Some(a), Some(b)) => {
                        r.draw_line(a, b, style);
                        connected = true;
                    }
                    (Some(a), None) => {
                        if !connected {
                            r.fill_circle(a.x, a.y, 1.0, color);
                        }
                        connected = false;
                    }
                    _ => {}
                }
                prev = point;
            }
        });
    }
}
