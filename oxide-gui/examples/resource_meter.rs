//! Native preview of read-only animated resource meters.
use oxide_gui::prelude::*;

struct Preview {
    meters: [Meter; 2],
    theme: Theme,
    reduced: bool,
    sample: usize,
    elapsed_ms: u64,
    smoke: bool,
}

impl AppHandler for Preview {
    fn on_event(&mut self, event: &Event, control: &mut AppControl<'_>) {
        match *event {
            Event::Tick { elapsed_ms } => {
                self.elapsed_ms = elapsed_ms;
                if self.smoke && elapsed_ms >= 1800 {
                    control.request_exit();
                }
                let sample = ((elapsed_ms / 1000) % 4) as usize;
                for meter in &mut self.meters {
                    let dirty = if self.sample != sample {
                        meter.set_value([0.70, 0.40, 0.84, 0.25][sample], elapsed_ms)
                    } else {
                        meter.advance_animation(elapsed_ms)
                    };
                    if dirty {
                        control.request_redraw_rect(meter.bounds());
                    }
                }
                self.sample = sample;
            }
            Event::KeyDown {
                key: KeyCode::Space,
                repeat: false,
                ..
            } => {
                self.reduced = !self.reduced;
                let motion = if self.reduced {
                    MeterMotion::Instant
                } else {
                    MeterMotion::default()
                };
                for meter in &mut self.meters {
                    meter.set_motion(motion, self.elapsed_ms);
                }
                control.request_redraw();
            }
            Event::CloseRequested => control.request_exit(),
            _ => {}
        }
    }

    fn on_render(&mut self, renderer: &mut Renderer<'_>, _: &mut AppControl<'_>) {
        renderer.clear(self.theme.background);
        renderer.draw_text(
            Point::new(22, 18),
            "CPU meter / simulated readings",
            self.theme.font_bold(),
            self.theme.text_primary,
        );
        let label = if self.reduced {
            "Space: enable animation (currently off)"
        } else {
            "Space: reduce motion (currently animated)"
        };
        renderer.draw_text(
            Point::new(22, 158),
            label,
            self.theme.font_small(),
            self.theme.text_primary,
        );
        for meter in &self.meters {
            meter.render(renderer, &self.theme, false);
        }
    }
}

fn main() -> Result<(), PlatformError> {
    let mut bar = Meter::new(MeterShape::Bar, 0.70);
    bar.set_bounds(Rect::new(22, 74, 240, 36));
    let mut ring = Meter::new(MeterShape::Ring, 0.70);
    ring.set_bounds(Rect::new(286, 45, 98, 98));
    run_app(
        WindowConfig {
            title: "OxideGUI / resource meter preview".into(),
            width: 410,
            height: 190,
            min_width: 410,
            min_height: 190,
            resizable: false,
            tick_interval_ms: 16,
        },
        Preview {
            meters: [bar, ring],
            theme: Theme::dark(),
            reduced: false,
            sample: 0,
            elapsed_ms: 0,
            smoke: std::env::args().any(|arg| arg == "--smoke"),
        },
    )
}
