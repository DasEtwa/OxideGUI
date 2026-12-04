//! Demonstrates a single native window expanding in place, with lazy extended tools.

use std::time::Duration;

use oxide_gui::prelude::*;

const COMPACT: Size = Size::new(380, 210);
const EXPANDED: Size = Size::new(720, 520);
const TOGGLE: Rect = Rect::new(20, 18, 152, 38);
const INPUT: Rect = Rect::new(20, 72, 340, 38);

#[derive(Debug, Default)]
struct ExtendedTools {
    load_count: u32,
}

impl ExpansionLifecycle for ExtendedTools {
    fn resume(&mut self) {
        self.load_count += 1;
    }
}

struct ExpandableWindowDemo {
    expansion: Expandable<ExtendedTools>,
    theme: Theme,
    draft: String,
    draft_focused: bool,
}

impl Default for ExpandableWindowDemo {
    fn default() -> Self {
        Self {
            expansion: Expandable::new(Duration::from_millis(260), CollapseBehavior::Unload)
                .with_easing(ExpansionEasing::EaseInOut),
            theme: Theme::dark(),
            draft: String::new(),
            draft_focused: false,
        }
    }
}

impl AppHandler for ExpandableWindowDemo {
    fn on_event(&mut self, event: &Event, control: &mut AppControl<'_>) {
        match *event {
            Event::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } if TOGGLE.contains_point(pos) => {
                let expanded = !self.expansion.target_expanded();
                self.expansion
                    .set_expanded_at(expanded, control.elapsed_ms());
                control.request_animation_ticks(self.expansion.is_animating());
                control.request_redraw();
            }
            Event::MouseDown { pos, .. } => {
                self.draft_focused = INPUT.contains_point(pos);
            }
            Event::CharInput { ch, modifiers } if self.draft_focused && !modifiers.ctrl => {
                self.draft.push(ch);
                control.request_redraw();
            }
            Event::KeyDown {
                key: KeyCode::Backspace,
                ..
            } if self.draft_focused => {
                self.draft.pop();
                control.request_redraw();
            }
            Event::Tick { elapsed_ms } => {
                if self.expansion.advance_to_elapsed_ms(elapsed_ms) {
                    let size = self.expansion.interpolate_size(COMPACT, EXPANDED);
                    let _ = control.request_window_resize(size);
                    control.request_redraw();
                }
                control.request_animation_ticks(self.expansion.is_animating());
            }
            Event::Resize { .. } => control.request_redraw(),
            _ => {}
        }
    }

    fn on_render(&mut self, renderer: &mut Renderer<'_>, control: &mut AppControl<'_>) {
        let size = control.window_size();
        renderer.fill_rect(
            Rect::new(0, 0, size.width, size.height),
            self.theme.background,
        );

        let toggle_color = if self.expansion.target_expanded() {
            self.theme.accent_pressed
        } else {
            self.theme.accent
        };
        renderer.fill_rounded_rect(TOGGLE, 8.0, toggle_color);
        renderer.draw_text_in_rect(
            TOGGLE,
            if self.expansion.target_expanded() {
                "Collapse"
            } else {
                "Expand"
            },
            TextAlign::Center,
            VerticalAlign::Center,
            FontStyle::bold(),
            self.theme.text_on_accent,
        );

        let input = Rect::new(20, 72, size.width.saturating_sub(40), 38);
        renderer.fill_rounded_rect(input, 6.0, self.theme.input_bg);
        renderer.stroke_rounded_rect(
            input,
            6.0,
            if self.draft_focused {
                self.theme.border_focused
            } else {
                self.theme.border
            },
            1.0,
        );
        renderer.draw_text_in_rect(
            input.inset(Edges::all(8)),
            if self.draft.is_empty() {
                "Type here; this draft stays in the same window"
            } else {
                &self.draft
            },
            TextAlign::Left,
            VerticalAlign::Center,
            FontStyle::regular(),
            self.theme.text_primary,
        );

        if self.expansion.state() != ExpansionState::Collapsed {
            let extra = self
                .expansion
                .content_mut()
                .get_or_init(ExtendedTools::default);
            let panel = Rect::new(20, 132, size.width.saturating_sub(40), 340);
            renderer.fill_rounded_rect(panel, 10.0, self.theme.surface);
            renderer.draw_text_in_rect(
                Rect::new(panel.x + 16, panel.y + 14, panel.width - 32, 32),
                "Extended workspace",
                TextAlign::Left,
                VerticalAlign::Center,
                FontStyle::bold(),
                self.theme.text_primary,
            );
            renderer.draw_text_in_rect(
                Rect::new(panel.x + 16, panel.y + 52, panel.width - 32, 28),
                &format!("Lazy tools loaded {} time(s)", extra.load_count),
                TextAlign::Left,
                VerticalAlign::Center,
                FontStyle::regular(),
                self.theme.text_secondary,
            );
        }
    }
}

fn main() -> Result<(), PlatformError> {
    run_app(
        WindowConfig {
            title: "OxideGUI Expandable Window".into(),
            width: COMPACT.width,
            height: COMPACT.height,
            min_width: COMPACT.width,
            min_height: COMPACT.height,
            resizable: true,
            tick_interval_ms: 250,
        },
        ExpandableWindowDemo::default(),
    )
}
