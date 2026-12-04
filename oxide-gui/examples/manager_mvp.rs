//! Small consumer of the public OxideGUI API. All instances and actions are simulated.
use oxide_gui::prelude::*;

mod model {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Status {
        Running,
        Stopped,
        Unknown,
    }

    pub struct Instance {
        pub name: String,
        pub status: Status,
        pub ram_mib: Option<u16>,
    }

    impl Instance {
        pub fn toggle_demo(&mut self) {
            self.status = match self.status {
                Status::Running => Status::Stopped,
                Status::Stopped => Status::Running,
                Status::Unknown => return,
            };
            // A previous reading is no longer valid after a state transition.
            self.ram_mib = None;
        }
    }

    pub fn fixtures() -> Vec<Instance> {
        (0..20)
            .map(|index| Instance {
                name: if index == 19 {
                    "Archive server with a deliberately long instance name".into()
                } else {
                    format!("Personal {:02}", index + 1)
                },
                status: match index % 3 {
                    0 => Status::Running,
                    1 => Status::Stopped,
                    _ => Status::Unknown,
                },
                ram_mib: (index % 3 == 0).then_some(128 + index * 16),
            })
            .collect()
    }
}

use model::{Instance, Status};

const ROW: u32 = 30;
const MIN_WIDTH: u32 = 460;
const MIN_HEIGHT: u32 = 260;
const GAP: u32 = 16;

struct Manager {
    instances: Vec<Instance>,
    selected: Option<usize>,
    list: ScrollContainer,
    action: Button,
    focus: FocusManager,
    theme: Theme,
    details: Rect,
    smoke: bool,
    rendered: bool,
}

impl Manager {
    fn new(instances: Vec<Instance>, smoke: bool) -> Self {
        let list = ScrollContainer::new(Rect::ZERO, Size::new(0, 0));
        let action = Button::new("Toggle demo state").with_variant(ButtonVariant::Primary);
        let mut focus = FocusManager::new();
        focus.set_focus(Some(list.id()));
        let mut app = Self {
            selected: (!instances.is_empty()).then_some(0),
            instances,
            list,
            action,
            focus,
            theme: Theme::dark(),
            details: Rect::ZERO,
            smoke,
            rendered: false,
        };
        app.sync_action();
        app
    }

    fn sync_action(&mut self) {
        self.action.enabled = self
            .selected
            .and_then(|index| self.instances.get(index))
            .is_some_and(|instance| instance.status != Status::Unknown);
        let list_id = self.list.id();
        if self.action.enabled {
            self.focus.set_focus_order(vec![list_id, self.action.id()]);
        } else {
            self.focus.set_focus_order(vec![list_id]);
            if self.focus.is_focused(self.action.id()) {
                self.focus.set_focus(Some(list_id));
            }
        }
    }

    fn layout(&mut self, size: Size) {
        let width = size.width.saturating_sub(3 * GAP);
        let left = width / 2;
        let y = 60;
        let height = size.height.saturating_sub(y + GAP);
        let list = Rect::new(GAP as i32, y as i32, left, height);
        let rows_height = ROW * self.instances.len() as u32;
        let gutter = if rows_height > height {
            self.list.scrollbar_thickness
        } else {
            0
        };
        self.list.set_bounds(list);
        self.list
            .set_content_size(Size::new(left.saturating_sub(gutter), rows_height));
        self.details = Rect::new((2 * GAP + left) as i32, y as i32, width - left, height);
        self.action.set_bounds(Rect::new(
            self.details.x + 12,
            self.details.y + 110,
            self.details.width.saturating_sub(24).min(180),
            34,
        ));
    }

    fn reveal_selected(&mut self) {
        if let Some(index) = self.selected {
            let top = (index as u32 * ROW) as f32;
            let current = self.list.scroll_y();
            let height = self.list.viewport_rect().height as f32;
            self.list.set_scroll(
                0.0,
                current.clamp(top + ROW as f32 - height.max(ROW as f32), top),
            );
        }
    }

    fn handle_input(&mut self, event: &Event) -> EventOutcome {
        if let Event::KeyDown {
            key: KeyCode::Tab,
            modifiers,
            ..
        } = *event
        {
            if modifiers.shift {
                self.focus.focus_prev();
            } else {
                self.focus.focus_next();
            }
            return EventOutcome::CONSUMED;
        }
        let mut ctx = WidgetContext::new(&self.theme, &mut self.focus);
        let mut outcome = self.list.handle_event(event, &mut ctx);
        if outcome.consumed {
            return outcome;
        }
        outcome.merge(self.action.handle_event(event, &mut ctx));
        if self.action.take_clicked() {
            if let Some(index) = self.selected {
                self.instances[index].toggle_demo();
            }
        }
        if outcome.consumed {
            return outcome;
        }
        let selection = match *event {
            Event::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.list.viewport_rect().contains_point(pos) => {
                self.focus.set_focus(Some(self.list.id()));
                let index = ((pos.y - self.list.content_origin().y).max(0) as u32 / ROW) as usize;
                (index < self.instances.len()).then_some(index)
            }
            Event::KeyDown { key, .. } if self.focus.is_focused(self.list.id()) => {
                self.selected.and_then(|index| {
                    let last = self.instances.len() - 1;
                    match key {
                        KeyCode::Up => Some(index.saturating_sub(1)),
                        KeyCode::Down => Some((index + 1).min(last)),
                        KeyCode::Home => Some(0),
                        KeyCode::End => Some(last),
                        _ => None,
                    }
                })
            }
            _ => None,
        };
        if let Some(index) = selection {
            self.selected = Some(index);
            self.reveal_selected();
            self.sync_action();
            outcome.merge(EventOutcome::CONSUMED);
        }
        outcome
    }
}

fn line(renderer: &mut Renderer<'_>, bounds: Rect, text: &str, style: FontStyle, color: Color) {
    // Keep potentially long names inside their column rather than overlapping status.
    renderer.draw_text_in_rect(
        bounds,
        text,
        TextAlign::Left,
        VerticalAlign::Center,
        style,
        color,
    );
}

fn status_text(status: Status) -> &'static str {
    match status {
        Status::Running => "Running",
        Status::Stopped => "Stopped",
        Status::Unknown => "Unknown",
    }
}

impl AppHandler for Manager {
    fn on_event(&mut self, event: &Event, control: &mut AppControl<'_>) {
        match *event {
            Event::CloseRequested => control.request_exit(),
            Event::Tick { elapsed_ms } if self.smoke && self.rendered && elapsed_ms >= 500 => {
                control.request_exit();
            }
            Event::Resize { size } => {
                self.layout(size);
                self.reveal_selected();
                control.request_redraw();
            }
            _ => {
                let out = self.handle_input(event);
                if let Some(cursor) = out.cursor {
                    control.set_cursor(cursor);
                } else if matches!(event, Event::MouseMove { .. }) {
                    control.set_cursor(CursorIcon::Default);
                }
                if out.redraw {
                    control.request_redraw();
                }
            }
        }
    }

    fn on_render(&mut self, renderer: &mut Renderer<'_>, control: &mut AppControl<'_>) {
        self.layout(control.window_size());
        let theme = &self.theme;
        renderer.clear(theme.background);
        renderer.draw_text(
            Point::new(16, 10),
            "Instance Manager",
            theme.font_heading(),
            theme.text_primary,
        );
        renderer.draw_text(
            Point::new(16, 34),
            "Demo only | Up/Down: select | Tab: switch focus",
            theme.font_small(),
            theme.text_secondary,
        );

        self.list
            .render_with(renderer, theme, |r, origin, viewport| {
                if self.instances.is_empty() {
                    line(
                        r,
                        Rect::new(
                            origin.x + 10,
                            origin.y,
                            viewport.width.saturating_sub(20),
                            ROW,
                        ),
                        "No instances",
                        theme.font_regular(),
                        theme.text_secondary,
                    );
                }
                let first = ((viewport.y - origin.y).max(0) as u32 / ROW) as usize;
                let visible = viewport.height.div_ceil(ROW) as usize + 1;
                for (index, instance) in self.instances.iter().enumerate().skip(first).take(visible)
                {
                    let y = origin.y + index as i32 * ROW as i32;
                    let row = Rect::new(
                        origin.x + 2,
                        y + 1,
                        viewport.width.saturating_sub(4),
                        ROW - 2,
                    );
                    if self.selected == Some(index) {
                        r.fill_rounded_rect(row, 4.0, theme.surface_pressed);
                        r.fill_rect(Rect::new(row.x, row.y, 3, row.height), theme.accent);
                    }
                    line(
                        r,
                        Rect::new(row.x + 9, row.y, row.width.saturating_sub(14), row.height),
                        &instance.name,
                        theme.font_regular(),
                        theme.text_primary,
                    );
                }
            });
        if self.focus.is_focused(self.list.id()) {
            renderer.stroke_rect(self.list.bounds(), theme.border_focused, 1);
        }

        renderer.fill_rounded_rect(self.details, 6.0, theme.surface_alt);
        let info = |offset| {
            Rect::new(
                self.details.x + 12,
                self.details.y + offset,
                self.details.width.saturating_sub(24),
                24,
            )
        };
        if let Some(instance) = self.selected.and_then(|index| self.instances.get(index)) {
            line(
                renderer,
                info(8),
                &instance.name,
                theme.font_bold(),
                theme.text_primary,
            );
            let status = format!("Status: {}", status_text(instance.status));
            line(
                renderer,
                info(36),
                &status,
                theme.font_regular(),
                theme.text_primary,
            );
            let ram = instance.ram_mib.map_or_else(
                || "RAM: unavailable".into(),
                |mib| format!("RAM: {mib} MiB"),
            );
            line(
                renderer,
                info(62),
                &ram,
                theme.font_regular(),
                theme.text_secondary,
            );
        } else {
            line(
                renderer,
                info(8),
                "No instance selected",
                theme.font_regular(),
                theme.text_secondary,
            );
        }
        self.action
            .render(renderer, theme, self.focus.is_focused(self.action.id()));
        self.rendered = true;
    }
}

fn main() -> Result<(), PlatformError> {
    let empty = std::env::args().any(|arg| arg == "--empty");
    let smoke = std::env::args().any(|arg| arg == "--smoke");
    run_app(
        WindowConfig {
            title: "OxideGUI / Instance Manager Demo".into(),
            width: 640,
            height: 360,
            min_width: MIN_WIDTH,
            min_height: MIN_HEIGHT,
            resizable: true,
            tick_interval_ms: 100,
        },
        Manager::new(if empty { Vec::new() } else { model::fixtures() }, smoke),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: KeyCode) -> Event {
        Event::KeyDown {
            key,
            modifiers: Modifiers::default(),
            repeat: false,
        }
    }

    fn setup(instances: Vec<Instance>) -> (Manager, HeadlessBackend) {
        let mut app = Manager::new(instances, false);
        let mut backend = HeadlessBackend::new(640, 360).unwrap();
        assert!(backend.render_if_dirty(&mut app));
        (app, backend)
    }

    #[test]
    fn keyboard_scrolls_to_selection_and_activates_only_the_focused_action() {
        let (mut app, mut backend) = setup(model::fixtures());
        assert!(!backend.render_if_dirty(&mut app));
        backend.dispatch(&mut app, &key(KeyCode::End));
        assert_eq!(app.selected, Some(19));
        assert_eq!(
            app.list.scroll_y().round() as u32 + app.list.viewport_rect().height,
            20 * ROW
        );
        backend.dispatch(&mut app, &key(KeyCode::Enter));
        assert_eq!(app.instances[19].status, Status::Stopped);
        backend.dispatch(&mut app, &key(KeyCode::Tab));
        backend.dispatch(&mut app, &key(KeyCode::Enter));
        assert_eq!(app.instances[19].status, Status::Running);
        assert!(backend.render_if_dirty(&mut app));
    }

    #[test]
    fn wheel_then_click_selects_the_visible_row_and_unknown_disables_action() {
        let (mut app, mut backend) = setup(model::fixtures());
        let pos = Point::new(app.list.bounds.x + 10, app.list.bounds.y + 10);
        backend.dispatch(
            &mut app,
            &Event::MouseWheel {
                pos,
                delta_x: 0.0,
                delta_y: -2.0,
                modifiers: Modifiers::default(),
            },
        );
        assert!(app.list.scroll_y() > 0.0);
        backend.dispatch(
            &mut app,
            &Event::MouseDown {
                pos,
                button: MouseButton::Left,
                clicks: 1,
                modifiers: Modifiers::default(),
            },
        );
        assert_eq!(app.selected, Some(2));
        assert_eq!(app.instances[2].ram_mib, None);
        assert!(!app.action.enabled);
        backend.dispatch(&mut app, &key(KeyCode::Tab));
        assert!(app.focus.is_focused(app.list.id()));
        backend.dispatch(&mut app, &key(KeyCode::Enter));
        assert_eq!(app.instances[2].status, Status::Unknown);
    }

    #[test]
    fn narrow_resize_keeps_the_long_selected_name_clipped_to_its_column() {
        let (mut app, mut backend) = setup(model::fixtures());
        backend.dispatch(&mut app, &key(KeyCode::End));
        backend.dispatch(
            &mut app,
            &Event::Resize {
                size: Size::new(MIN_WIDTH, MIN_HEIGHT),
            },
        );
        assert_eq!(app.selected, Some(19));
        assert!(app.list.bounds.right_i32() < app.details.x);
        assert!(app.action.bounds.bottom_i32() <= app.details.bottom_i32());
        assert_eq!(
            app.list.scroll_y().round() as u32 + app.list.viewport_rect().height,
            20 * ROW
        );
        assert!(backend.render_if_dirty(&mut app));
        // The entire gutter between list and details stays at the panel background.
        let x = app.details.x - GAP as i32 / 2;
        for y in app.details.y..app.details.bottom_i32() {
            assert_eq!(
                backend.framebuffer.get_pixel(x, y),
                Some(app.theme.background)
            );
        }
    }

    #[test]
    fn empty_list_has_no_selection_or_action_after_keyboard_input() {
        let (mut app, mut backend) = setup(Vec::new());
        for input in [KeyCode::Down, KeyCode::End, KeyCode::Tab, KeyCode::Enter] {
            backend.dispatch(&mut app, &key(input));
        }
        assert_eq!(app.selected, None);
        assert!(!app.action.enabled);
    }
}
