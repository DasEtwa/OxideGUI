//! Native preview of a bounded history for sampled CPU readings.
use oxide_gui::prelude::*;

struct Preview {
    history: Sparkline,
    theme: Theme,
    previous_tick: u64,
    smoke: bool,
}

impl AppHandler for Preview {
    fn on_event(&mut self, event: &Event, control: &mut AppControl<'_>) {
        match *event {
            Event::Tick { elapsed_ms } => {
                let tick = elapsed_ms / 500;
                if tick > self.previous_tick {
                    for _ in 1..(tick - self.previous_tick).min(60) {
                        self.history.push(None);
                    }
                    let samples = [Some(0.70), Some(0.40), Some(0.84), None, Some(0.25)];
                    self.history.push(samples[(tick % 5) as usize]);
                    self.previous_tick = tick;
                    control.request_redraw_rect(self.history.bounds());
                }
                if self.smoke && elapsed_ms >= 1800 {
                    control.request_exit();
                }
            }
            Event::CloseRequested => control.request_exit(),
            _ => {}
        }
    }

    fn on_render(&mut self, renderer: &mut Renderer<'_>, _: &mut AppControl<'_>) {
        renderer.clear(self.theme.background);
        renderer.draw_text(
            Point::new(20, 16),
            "CPU history / simulated readings",
            self.theme.font_bold(),
            self.theme.text_primary,
        );
        let plot = self.history.bounds();
        renderer.fill_rounded_rect(plot, 6.0, self.theme.scrollbar_track);
        self.history.render(renderer, &self.theme, false);
        renderer.draw_text(
            Point::new(20, 136),
            "30 seconds     |     Gaps = no reading",
            self.theme.font_small(),
            self.theme.text_primary,
        );
    }
}

fn main() -> Result<(), PlatformError> {
    let mut history = Sparkline::new(60);
    history.set_bounds(Rect::new(20, 42, 320, 86));
    for n in 0..60 {
        history.push((n % 11 != 7).then_some((n * 17 % 31) as f32 / 50.0 + 0.15));
    }
    run_app(
        WindowConfig {
            title: "OxideGUI / resource history preview".into(),
            width: 360,
            height: 164,
            min_width: 360,
            min_height: 164,
            resizable: false,
            tick_interval_ms: 100,
        },
        Preview {
            history,
            theme: Theme::dark(),
            previous_tick: 0,
            smoke: std::env::args().any(|arg| arg == "--smoke"),
        },
    )
}
