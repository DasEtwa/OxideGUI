//! Interactive Widget Laboratory showcasing every OxideGUI widget, state,
//! 2D rendering primitive, layout mode, and a live interaction event log.

use oxide_gui::prelude::*;

pub struct WidgetLabApp {
    pub tabs: TabBar,

    // Tab 0: Controls, Inputs & Overlays
    pub btn_primary: Button,
    pub btn_secondary: Button,
    pub btn_ghost: Button,
    pub btn_danger: Button,
    pub btn_success: Button,
    pub btn_custom: Button,
    pub btn_disabled: Button,
    pub icon_btn_1: IconButton,
    pub icon_btn_2: IconButton,
    pub toggle_switch: ToggleButton,
    pub toggle_button: ToggleButton,
    pub toggle_disabled: ToggleButton,
    pub check_a: Checkbox,
    pub check_b: Checkbox,
    pub check_disabled: Checkbox,
    pub radio_group: RadioGroup,
    pub text_input: TextInput,
    pub text_disabled: TextInput,
    pub password_input: PasswordInput,
    pub dropdown: Dropdown,
    pub progress_det: ProgressBar,
    pub progress_indet: ProgressBar,
    pub btn_open_modal: Button,
    pub context_zone: Rect,
    pub request_demo_modal: bool,
    pub request_demo_context: Option<Point>,

    // Tab 1: Sliders & Scrolling
    pub slider_radius: Slider,
    pub slider_alpha: Slider,
    pub slider_blur: Slider,
    pub slider_stroke: Slider,
    pub slider_vert_progress: Slider,
    pub slider_vert_hue: Slider,
    pub standalone_hbar: Scrollbar,
    pub standalone_vbar: Scrollbar,
    pub scroll_container: ScrollContainer,

    // Tab 2: 2D Graphics showcase assets
    pub sample_image: Image,
    pub small_icon: Image,

    // Tab 3: Layouts & States
    pub slider_layout_pad: Slider,
    pub slider_layout_gap: Slider,
    pub radio_layout_align: RadioGroup,
    pub btn_state_normal: Button,
    pub btn_state_selected: Button,
    pub btn_state_disabled: Button,

    // Shared Live Event Log
    pub event_log: Vec<String>,
    pub log_scroll: ScrollContainer,
    pub btn_clear_log: Button,
    event_counter: u64,
}

impl WidgetLabApp {
    pub fn new(sample_image: Image, icon_a: Image, icon_b: Image) -> Self {
        let mut app = Self {
            tabs: TabBar::new(vec![
                TabItem::new("Controls & Inputs"),
                TabItem::new("Sliders & Scroll"),
                TabItem::new("2D Graphics"),
                TabItem::new("Layouts & States"),
                TabItem::disabled("Disabled Tab"),
            ]),
            btn_primary: Button::new("Primary")
                .with_variant(ButtonVariant::Primary)
                .with_tooltip("Primary action button (Tab focusable)"),
            btn_secondary: Button::new("Secondary")
                .with_variant(ButtonVariant::Secondary)
                .with_tooltip("Standard secondary button"),
            btn_ghost: Button::new("Ghost")
                .with_variant(ButtonVariant::Ghost)
                .with_tooltip("Subtle ghost button"),
            btn_danger: Button::new("Danger")
                .with_variant(ButtonVariant::Danger)
                .with_tooltip("Destructive danger button"),
            btn_success: Button::new("Success")
                .with_variant(ButtonVariant::Success)
                .with_tooltip("Positive confirmation button"),
            btn_custom: Button::new("Custom Pill")
                .with_variant(ButtonVariant::Custom(
                    WidgetStyle::new()
                        .background(Color::from_hex(0x7C3AED))
                        .background_hover(Color::from_hex(0x8B5CF6))
                        .background_pressed(Color::from_hex(0x6D28D9))
                        .border(Color::from_hex(0xC4B5FD))
                        .text_color(Color::WHITE)
                        .border_radius(16.0),
                ))
                .with_tooltip("Custom-styled pill button via WidgetStyle"),
            btn_disabled: Button::new("Disabled")
                .with_variant(ButtonVariant::Secondary)
                .with_enabled(false),
            icon_btn_1: IconButton::new(icon_a.clone())
                .with_label("Icon + Label")
                .with_variant(ButtonVariant::Secondary)
                .with_icon_size(20)
                .with_tooltip("IconButton rendering a transparent PNG icon"),
            icon_btn_2: IconButton::new(icon_b)
                .with_variant(ButtonVariant::Primary)
                .with_icon_size(22)
                .with_tooltip("Icon-only button with transparent PNG"),
            toggle_switch: ToggleButton::new("Switch Toggle", true)
                .with_style(ToggleStyle::Switch)
                .with_tooltip("Sliding switch toggle"),
            toggle_button: ToggleButton::new("Toggle Pill", false)
                .with_style(ToggleStyle::Button)
                .with_tooltip("Push-button style toggle"),
            toggle_disabled: ToggleButton::new("Disabled Switch", true)
                .with_style(ToggleStyle::Switch)
                .with_enabled(false),
            check_a: Checkbox::new("Enable Feature A", true)
                .with_tooltip("Interactive checkbox with vector checkmark"),
            check_b: Checkbox::new("Enable Feature B", false),
            check_disabled: Checkbox::new("Disabled Checkbox", true).with_enabled(false),
            radio_group: RadioGroup::new(
                vec![
                    "Option Alpha".into(),
                    "Option Beta".into(),
                    "Option Gamma".into(),
                ],
                0,
            ),
            text_input: TextInput::new("Type here & press Enter...").with_text("OxideGUI"),
            text_disabled: TextInput::new("Disabled field")
                .with_text("Read-only disabled")
                .with_enabled(false),
            password_input: PasswordInput::new("Enter secret...").with_text("rust-zero-deps"),
            dropdown: Dropdown::new(
                vec![
                    "Software 2D Engine".into(),
                    "Native PNG Decoder".into(),
                    "Flex Layout Solver".into(),
                    "Win32 Platform Layer".into(),
                ],
                0,
            ),
            progress_det: ProgressBar::new(0.65),
            progress_indet: ProgressBar::new(0.0).with_indeterminate(true),
            btn_open_modal: Button::new("Launch Modal Dialog")
                .with_variant(ButtonVariant::Primary)
                .with_tooltip("Opens a real input-blocking ModalDialog"),
            context_zone: Rect::ZERO,
            request_demo_modal: false,
            request_demo_context: None,

            slider_radius: Slider::horizontal(0.0, 28.0, 12.0)
                .with_tooltip("Modifies corner radius live across previews"),
            slider_alpha: Slider::horizontal(0.1, 1.0, 0.78)
                .with_accent(Color::from_hex(0xA855F7))
                .with_tooltip("Modifies transparency alpha live"),
            slider_blur: Slider::horizontal(2.0, 28.0, 14.0)
                .with_accent(Color::from_hex(0xF59E0B))
                .with_tooltip("Modifies shadow blur radius live"),
            slider_stroke: Slider::horizontal(1.0, 10.0, 4.0)
                .with_accent(Color::from_hex(0x10B981))
                .with_tooltip("Modifies line stroke width live"),
            slider_vert_progress: Slider::vertical(0.0, 100.0, 65.0)
                .with_tooltip("Vertical slider linked to progress bar"),
            slider_vert_hue: Slider::vertical(0.0, 360.0, 200.0)
                .with_accent(Color::from_hex(0xEC4899))
                .with_tooltip("Vertical hue slider for live preview color"),
            standalone_hbar: {
                let mut sb = Scrollbar::horizontal();
                sb.set_metrics(1000.0, 250.0);
                sb
            },
            standalone_vbar: {
                let mut sb = Scrollbar::vertical();
                sb.set_metrics(800.0, 200.0);
                sb
            },
            scroll_container: ScrollContainer::new(Rect::new(0, 0, 420, 170), Size::new(920, 560)),

            sample_image,
            small_icon: icon_a,

            slider_layout_pad: Slider::horizontal(4.0, 28.0, 12.0).with_step(2.0),
            slider_layout_gap: Slider::horizontal(2.0, 24.0, 8.0).with_step(2.0),
            radio_layout_align: RadioGroup::new(
                vec![
                    "Start".into(),
                    "Center".into(),
                    "End".into(),
                    "Stretch".into(),
                ],
                3,
            )
            .with_direction(Direction::Horizontal),
            btn_state_normal: Button::new("Normal State").with_variant(ButtonVariant::Secondary),
            btn_state_selected: Button::new("Selected State")
                .with_variant(ButtonVariant::Secondary)
                .with_selected(true),
            btn_state_disabled: Button::new("Disabled State")
                .with_variant(ButtonVariant::Secondary)
                .with_enabled(false),

            event_log: Vec::new(),
            log_scroll: ScrollContainer::new(Rect::new(0, 0, 500, 100), Size::new(500, 100)),
            btn_clear_log: Button::new("Clear Log").with_variant(ButtonVariant::Ghost),
            event_counter: 0,
        };
        app.log("Widget Laboratory ready. Interact with any widget or press Tab to navigate.");
        app
    }

    pub fn log(&mut self, msg: impl Into<String>) {
        self.event_counter += 1;
        self.event_log
            .push(format!("#{:03}  {}", self.event_counter, msg.into()));
        if self.event_log.len() > 200 {
            self.event_log.remove(0);
        }
        // Auto-scroll to newest entry.
        let content_h = (self.event_log.len() as u32) * 20 + 12;
        self.log_scroll.set_content_size(Size::new(
            self.log_scroll.bounds.width.saturating_sub(18),
            content_h,
        ));
        let max_y = self.log_scroll.v_bar.max_offset();
        self.log_scroll.v_bar.set_offset(max_y);
    }

    fn body_and_log_rects(&self, client: Rect) -> (Rect, Rect, Rect) {
        let tab_h = 34u32;
        let log_h = 122u32.min(client.height / 3);
        let tab_rect = Rect::new(client.x, client.y, client.width, tab_h);
        let body_h = client.height.saturating_sub(tab_h + log_h + 6);
        let body_rect = Rect::new(client.x, client.y + tab_h as i32, client.width, body_h);
        let log_panel = Rect::new(
            client.x,
            client.bottom_i32() - log_h as i32,
            client.width,
            log_h,
        );
        (tab_rect, body_rect, log_panel)
    }

    fn layout(&mut self, client: Rect) {
        let (tab_rect, body, log_panel) = self.body_and_log_rects(client);
        self.tabs.set_bounds(tab_rect);

        // Event log header + scrollable box
        self.btn_clear_log.set_bounds(Rect::new(
            log_panel.right_i32() - 88,
            log_panel.y + 3,
            80,
            22,
        ));
        let log_list = Rect::new(
            log_panel.x + 8,
            log_panel.y + 28,
            log_panel.width.saturating_sub(16),
            log_panel.height.saturating_sub(34),
        );
        self.log_scroll.set_bounds(log_list);
        let content_h = (self.event_log.len() as u32) * 20 + 12;
        self.log_scroll
            .set_content_size(Size::new(log_list.width.saturating_sub(16), content_h));

        let pad = 12i32;
        let bx = body.x + pad;
        let bw = body.width.saturating_sub((pad * 2) as u32);
        let by = body.y + pad;

        match self.tabs.active {
            0 => {
                // Row 1: Standard buttons
                let r1 = FlexLayout::horizontal().spacing(6).compute(
                    Rect::new(bx, by + 20, bw, 32),
                    &[
                        SizeConstraint::flex(1.0).height(32),
                        SizeConstraint::flex(1.0).height(32),
                        SizeConstraint::flex(1.0).height(32),
                        SizeConstraint::flex(1.0).height(32),
                        SizeConstraint::flex(1.0).height(32),
                        SizeConstraint::flex(1.1).height(32),
                        SizeConstraint::flex(1.0).height(32),
                    ],
                );
                self.btn_primary.set_bounds(r1[0]);
                self.btn_secondary.set_bounds(r1[1]);
                self.btn_ghost.set_bounds(r1[2]);
                self.btn_danger.set_bounds(r1[3]);
                self.btn_success.set_bounds(r1[4]);
                self.btn_custom.set_bounds(r1[5]);
                self.btn_disabled.set_bounds(r1[6]);

                // Row 2: Icon buttons + Toggle buttons
                let r2 = FlexLayout::horizontal().spacing(10).compute(
                    Rect::new(bx, by + 62, bw, 34),
                    &[
                        SizeConstraint::fixed(135, 34),
                        SizeConstraint::fixed(42, 34),
                        SizeConstraint::fixed(155, 30),
                        SizeConstraint::fixed(110, 32),
                        SizeConstraint::fixed(165, 30),
                    ],
                );
                self.icon_btn_1.set_bounds(r2[0]);
                self.icon_btn_2.set_bounds(r2[1]);
                self.toggle_switch.set_bounds(r2[2]);
                self.toggle_button.set_bounds(r2[3]);
                self.toggle_disabled.set_bounds(r2[4]);

                // Middle two columns: Left = Checkboxes + Radio; Right = Inputs + Dropdown + Progress
                let col_w = (bw.saturating_sub(14)) / 2;
                let left_x = bx;
                let right_x = bx + col_w as i32 + 14;
                let mid_y = by + 108;

                self.check_a.set_bounds(Rect::new(left_x, mid_y, col_w, 26));
                self.check_b
                    .set_bounds(Rect::new(left_x, mid_y + 28, col_w, 26));
                self.check_disabled
                    .set_bounds(Rect::new(left_x, mid_y + 56, col_w, 26));
                self.radio_group
                    .set_bounds(Rect::new(left_x, mid_y + 92, col_w, 78));

                // Right column: TextInput, PasswordInput, Disabled TextInput, Dropdown, ProgressBars
                self.text_input
                    .set_bounds(Rect::new(right_x, mid_y, col_w, 30));
                self.password_input
                    .set_bounds(Rect::new(right_x, mid_y + 38, col_w, 30));
                self.text_disabled
                    .set_bounds(Rect::new(right_x, mid_y + 76, col_w, 30));
                self.dropdown
                    .set_bounds(Rect::new(right_x, mid_y + 114, col_w, 30));
                self.progress_det
                    .set_bounds(Rect::new(right_x, mid_y + 154, col_w, 20));
                self.progress_indet
                    .set_bounds(Rect::new(right_x, mid_y + 180, col_w, 14));

                // Bottom overlays row: Modal trigger + Context Menu target zone
                let bot_y = mid_y + 204;
                self.btn_open_modal
                    .set_bounds(Rect::new(left_x, bot_y, 178, 34));
                self.context_zone =
                    Rect::new(left_x + 190, bot_y, bw.saturating_sub(190).max(160), 34);
            }
            1 => {
                // Top area: Horizontal sliders on left + Vertical sliders & live preview on right
                let left_w = (bw * 55 / 100).max(200);
                let right_x = bx + left_w as i32 + 14;
                let right_w = bw.saturating_sub(left_w + 14);

                self.slider_radius
                    .set_bounds(Rect::new(bx, by + 20, left_w, 22));
                self.slider_alpha
                    .set_bounds(Rect::new(bx, by + 62, left_w, 22));
                self.slider_blur
                    .set_bounds(Rect::new(bx, by + 104, left_w, 22));
                self.slider_stroke
                    .set_bounds(Rect::new(bx, by + 146, left_w, 22));

                self.slider_vert_progress
                    .set_bounds(Rect::new(right_x, by + 20, 26, 145));
                self.slider_vert_hue
                    .set_bounds(Rect::new(right_x + 38, by + 20, 26, 145));

                // Standalone scrollbars demonstration
                let sb_y = by + 182;
                self.standalone_hbar
                    .set_bounds(Rect::new(bx, sb_y + 18, left_w, 16));
                self.standalone_vbar.set_bounds(Rect::new(
                    right_x + right_w as i32 - 20,
                    by + 20,
                    16,
                    145,
                ));

                // Scrollable container below
                let sc_y = sb_y + 48;
                let sc_h = body.bottom_i32() - sc_y - 8;
                self.scroll_container
                    .set_bounds(Rect::new(bx, sc_y, bw, sc_h.max(90) as u32));
                self.scroll_container.set_content_size(Size::new(920, 520));
            }
            2 => {
                // Graphics tab uses direct body rect + current slider values.
            }
            3 => {
                // Layout controls at top of Tab 3
                let half = (bw.saturating_sub(14)) / 2;
                self.slider_layout_pad
                    .set_bounds(Rect::new(bx, by + 20, half, 22));
                self.slider_layout_gap.set_bounds(Rect::new(
                    bx + half as i32 + 14,
                    by + 20,
                    half,
                    22,
                ));
                self.radio_layout_align
                    .set_bounds(Rect::new(bx, by + 66, bw.min(420), 26));

                // State showcase buttons at bottom of Tab 3
                let state_y = body.bottom_i32() - 50;
                let state_rects = FlexLayout::horizontal().spacing(10).compute(
                    Rect::new(bx, state_y, bw.min(460), 34),
                    &[
                        SizeConstraint::flex(1.0).height(34),
                        SizeConstraint::flex(1.0).height(34),
                        SizeConstraint::flex(1.0).height(34),
                    ],
                );
                self.btn_state_normal.set_bounds(state_rects[0]);
                self.btn_state_selected.set_bounds(state_rects[1]);
                self.btn_state_disabled.set_bounds(state_rects[2]);
            }
            _ => {}
        }
    }

    pub fn focusable_ids(&self) -> Vec<WidgetId> {
        let mut ids = vec![self.tabs.id()];
        match self.tabs.active {
            0 => {
                ids.extend([
                    self.btn_primary.id(),
                    self.btn_secondary.id(),
                    self.btn_ghost.id(),
                    self.btn_danger.id(),
                    self.btn_success.id(),
                    self.btn_custom.id(),
                    self.icon_btn_1.id(),
                    self.icon_btn_2.id(),
                    self.toggle_switch.id(),
                    self.toggle_button.id(),
                    self.check_a.id(),
                    self.check_b.id(),
                    self.radio_group.id(),
                    self.text_input.id(),
                    self.password_input.id(),
                    self.dropdown.id(),
                    self.btn_open_modal.id(),
                ]);
            }
            1 => {
                ids.extend([
                    self.slider_radius.id(),
                    self.slider_alpha.id(),
                    self.slider_blur.id(),
                    self.slider_stroke.id(),
                    self.slider_vert_progress.id(),
                    self.slider_vert_hue.id(),
                ]);
            }
            3 => {
                ids.extend([
                    self.slider_layout_pad.id(),
                    self.slider_layout_gap.id(),
                    self.radio_layout_align.id(),
                    self.btn_state_normal.id(),
                    self.btn_state_selected.id(),
                ]);
            }
            _ => {}
        }
        ids
    }

    pub fn handle_overlay_event(
        &mut self,
        event: &Event,
        ctx: &mut WidgetContext<'_>,
        viewport: Size,
    ) -> EventOutcome {
        if self.tabs.active == 0 && self.dropdown.open {
            let res = self.dropdown.handle_popup_event(event, ctx, viewport);
            if let Some(idx) = self.dropdown.take_changed() {
                let lbl = self.dropdown.selected_label().to_string();
                self.log(format!("Dropdown selected [{}]: {}", idx, lbl));
            }
            return res;
        }
        EventOutcome::IGNORED
    }

    pub fn handle_event(
        &mut self,
        event: &Event,
        client: Rect,
        ctx: &mut WidgetContext<'_>,
    ) -> EventOutcome {
        self.layout(client);
        let mut out = EventOutcome::IGNORED;

        // Indeterminate progress animation ticks.
        out.merge(self.progress_indet.handle_event(event, ctx));

        // Tab bar
        out.merge(self.tabs.handle_event(event, ctx));
        if let Some(idx) = self.tabs.take_changed() {
            let name = self.tabs.tabs[idx].label.clone();
            self.log(format!("Switched tab -> {}", name));
            out.redraw = true;
        }

        // Event log controls
        out.merge(self.btn_clear_log.handle_event(event, ctx));
        if self.btn_clear_log.take_clicked() {
            self.event_log.clear();
            self.log("Event log cleared.");
            out.consumed = true;
            out.redraw = true;
        }
        out.merge(self.log_scroll.handle_event(event, ctx));

        match self.tabs.active {
            0 => {
                for (name, btn) in [
                    ("Primary", &mut self.btn_primary),
                    ("Secondary", &mut self.btn_secondary),
                    ("Ghost", &mut self.btn_ghost),
                    ("Danger", &mut self.btn_danger),
                    ("Success", &mut self.btn_success),
                    ("Custom Pill", &mut self.btn_custom),
                    ("Disabled", &mut self.btn_disabled),
                ] {
                    out.merge(btn.handle_event(event, ctx));
                    if btn.take_clicked() {
                        self.event_counter += 1;
                        self.event_log.push(format!(
                            "#{:03}  Button '{}' clicked",
                            self.event_counter, name
                        ));
                        out.consumed = true;
                        out.redraw = true;
                    }
                }
                out.merge(self.icon_btn_1.handle_event(event, ctx));
                if self.icon_btn_1.take_clicked() {
                    self.log("IconButton (Icon + Label) clicked");
                }
                out.merge(self.icon_btn_2.handle_event(event, ctx));
                if self.icon_btn_2.take_clicked() {
                    self.log("IconButton (Icon Only) clicked");
                }

                out.merge(self.toggle_switch.handle_event(event, ctx));
                if let Some(v) = self.toggle_switch.take_changed() {
                    self.log(format!("Switch Toggle -> {}", if v { "ON" } else { "OFF" }));
                }
                out.merge(self.toggle_button.handle_event(event, ctx));
                if let Some(v) = self.toggle_button.take_changed() {
                    self.log(format!(
                        "Toggle Pill -> {}",
                        if v { "ACTIVE" } else { "INACTIVE" }
                    ));
                }
                out.merge(self.toggle_disabled.handle_event(event, ctx));

                out.merge(self.check_a.handle_event(event, ctx));
                if let Some(v) = self.check_a.take_changed() {
                    self.log(format!("Checkbox A -> {}", v));
                }
                out.merge(self.check_b.handle_event(event, ctx));
                if let Some(v) = self.check_b.take_changed() {
                    self.log(format!("Checkbox B -> {}", v));
                }
                out.merge(self.check_disabled.handle_event(event, ctx));

                out.merge(self.radio_group.handle_event(event, ctx));
                if let Some(idx) = self.radio_group.take_changed() {
                    let opt = self.radio_group.options[idx].clone();
                    self.log(format!("RadioGroup selected '{}'", opt));
                }

                out.merge(self.text_input.handle_event(event, ctx));
                if self.text_input.take_changed() {
                    let t = self.text_input.text.clone();
                    self.log(format!("TextInput changed: \"{}\"", t));
                }
                if self.text_input.take_submitted() {
                    let t = self.text_input.text.clone();
                    self.log(format!("TextInput submitted (Enter): \"{}\"", t));
                }
                out.merge(self.text_disabled.handle_event(event, ctx));

                out.merge(self.password_input.handle_event(event, ctx));
                if self.password_input.take_changed() {
                    let len = self.password_input.text().chars().count();
                    self.log(format!("PasswordInput edited ({} chars)", len));
                }

                out.merge(self.dropdown.handle_event(event, ctx));

                out.merge(self.btn_open_modal.handle_event(event, ctx));
                if self.btn_open_modal.take_clicked() {
                    self.request_demo_modal = true;
                    self.log("Opened demonstration ModalDialog");
                    out.consumed = true;
                    out.redraw = true;
                }

                if let Event::MouseDown {
                    pos,
                    button: MouseButton::Right,
                    ..
                } = *event
                {
                    if self.context_zone.contains_point(pos) {
                        self.request_demo_context = Some(pos);
                        self.log(format!("Opened ContextMenu at ({}, {})", pos.x, pos.y));
                        return EventOutcome::CONSUMED;
                    }
                }
            }
            1 => {
                out.merge(self.slider_radius.handle_event(event, ctx));
                if let Some(v) = self.slider_radius.take_changed() {
                    self.log(format!("Corner Radius slider -> {:.1}px", v));
                }
                out.merge(self.slider_alpha.handle_event(event, ctx));
                if let Some(v) = self.slider_alpha.take_changed() {
                    self.log(format!(
                        "Alpha Opacity slider -> {}%",
                        (v * 100.0).round() as u32
                    ));
                }
                out.merge(self.slider_blur.handle_event(event, ctx));
                if let Some(v) = self.slider_blur.take_changed() {
                    self.log(format!("Shadow Blur slider -> {:.1}px", v));
                }
                out.merge(self.slider_stroke.handle_event(event, ctx));
                if let Some(v) = self.slider_stroke.take_changed() {
                    self.log(format!("Line Width slider -> {:.1}px", v));
                }
                out.merge(self.slider_vert_progress.handle_event(event, ctx));
                if let Some(v) = self.slider_vert_progress.take_changed() {
                    self.progress_det.set_value(v / 100.0);
                    self.log(format!("Vertical Progress slider -> {:.0}%", v));
                }
                out.merge(self.slider_vert_hue.handle_event(event, ctx));
                if let Some(v) = self.slider_vert_hue.take_changed() {
                    self.log(format!("Vertical Hue slider -> {:.0} deg", v));
                }
                out.merge(self.standalone_hbar.handle_event(event, ctx));
                if let Some(v) = self.standalone_hbar.take_changed() {
                    self.log(format!("Horizontal Scrollbar -> {:.0}", v));
                }
                out.merge(self.standalone_vbar.handle_event(event, ctx));
                if let Some(v) = self.standalone_vbar.take_changed() {
                    self.log(format!("Vertical Scrollbar -> {:.0}", v));
                }
                out.merge(self.scroll_container.handle_event(event, ctx));
            }
            3 => {
                out.merge(self.slider_layout_pad.handle_event(event, ctx));
                if let Some(v) = self.slider_layout_pad.take_changed() {
                    self.log(format!("Layout Padding -> {:.0}px", v));
                }
                out.merge(self.slider_layout_gap.handle_event(event, ctx));
                if let Some(v) = self.slider_layout_gap.take_changed() {
                    self.log(format!("Layout Spacing -> {:.0}px", v));
                }
                out.merge(self.radio_layout_align.handle_event(event, ctx));
                if let Some(idx) = self.radio_layout_align.take_changed() {
                    let lbl = self.radio_layout_align.options[idx].clone();
                    self.log(format!("Layout Cross-Axis Alignment -> {}", lbl));
                }
                out.merge(self.btn_state_normal.handle_event(event, ctx));
                if self.btn_state_normal.take_clicked() {
                    self.log("Clicked Normal State button");
                }
                out.merge(self.btn_state_selected.handle_event(event, ctx));
                if self.btn_state_selected.take_clicked() {
                    self.btn_state_selected.selected = !self.btn_state_selected.selected;
                    self.log(format!(
                        "Toggled Selected State -> {}",
                        self.btn_state_selected.selected
                    ));
                }
                out.merge(self.btn_state_disabled.handle_event(event, ctx));
            }
            _ => {}
        }

        // Sync log scroll metrics if entries grew.
        let content_h = (self.event_log.len() as u32) * 20 + 12;
        self.log_scroll.set_content_size(Size::new(
            self.log_scroll.bounds.width.saturating_sub(18),
            content_h,
        ));
        out
    }

    pub fn render(
        &mut self,
        renderer: &mut Renderer<'_>,
        client: Rect,
        theme: &Theme,
        focus: &FocusManager,
    ) {
        self.layout(client);
        let (_, body, log_panel) = self.body_and_log_rects(client);
        self.tabs
            .render(renderer, theme, focus.is_focused(self.tabs.id()));

        renderer.with_clip(body, |r| match self.tabs.active {
            0 => self.render_tab_controls(r, body, theme, focus),
            1 => self.render_tab_sliders_scroll(r, body, theme, focus),
            2 => self.render_tab_graphics(r, body, theme),
            3 => self.render_tab_layouts_states(r, body, theme, focus),
            _ => {}
        });

        // Live Event Log dock
        renderer.fill_rect(log_panel, theme.surface_alt);
        renderer.fill_rect(
            Rect::new(log_panel.x, log_panel.y, log_panel.width, 1),
            theme.border_strong,
        );
        renderer.draw_text(
            Point::new(log_panel.x + 10, log_panel.y + 6),
            "Live Interaction Event Log (Tab navigates focusable widgets)",
            theme.font_small().with_bold(true),
            theme.text_secondary,
        );
        self.btn_clear_log
            .render(renderer, theme, focus.is_focused(self.btn_clear_log.id()));

        let log_entries = &self.event_log;
        self.log_scroll
            .render_with(renderer, theme, |r, origin, vp| {
                r.fill_rect(vp, theme.input_bg);
                for (i, line) in log_entries.iter().enumerate() {
                    let y = origin.y + 6 + (i as i32) * 20;
                    if y + 20 < vp.y || y > vp.bottom_i32() {
                        continue;
                    }
                    r.draw_text(
                        Point::new(origin.x + 8, y),
                        line,
                        theme.font_small().with_monospace(true),
                        theme.text_primary,
                    );
                }
            });
    }

    fn render_tab_controls(
        &self,
        r: &mut Renderer<'_>,
        body: Rect,
        theme: &Theme,
        focus: &FocusManager,
    ) {
        let bx = body.x + 12;
        let by = body.y + 12;
        r.draw_text(
            Point::new(bx, by),
            "Buttons, Icon Buttons, Toggles, Checkboxes, Radio, Inputs, Dropdown, Progress & Overlays",
            theme.font_small().with_bold(true),
            theme.text_secondary,
        );

        for btn in [
            &self.btn_primary,
            &self.btn_secondary,
            &self.btn_ghost,
            &self.btn_danger,
            &self.btn_success,
            &self.btn_custom,
            &self.btn_disabled,
        ] {
            btn.render(r, theme, focus.is_focused(btn.id()));
        }
        self.icon_btn_1
            .render(r, theme, focus.is_focused(self.icon_btn_1.id()));
        self.icon_btn_2
            .render(r, theme, focus.is_focused(self.icon_btn_2.id()));
        self.toggle_switch
            .render(r, theme, focus.is_focused(self.toggle_switch.id()));
        self.toggle_button
            .render(r, theme, focus.is_focused(self.toggle_button.id()));
        self.toggle_disabled
            .render(r, theme, focus.is_focused(self.toggle_disabled.id()));

        self.check_a
            .render(r, theme, focus.is_focused(self.check_a.id()));
        self.check_b
            .render(r, theme, focus.is_focused(self.check_b.id()));
        self.check_disabled
            .render(r, theme, focus.is_focused(self.check_disabled.id()));
        self.radio_group
            .render(r, theme, focus.is_focused(self.radio_group.id()));

        self.text_input
            .render(r, theme, focus.is_focused(self.text_input.id()));
        self.password_input
            .render(r, theme, focus.is_focused(self.password_input.id()));
        self.text_disabled
            .render(r, theme, focus.is_focused(self.text_disabled.id()));
        self.dropdown
            .render(r, theme, focus.is_focused(self.dropdown.id()));
        self.progress_det.render(r, theme, false);
        self.progress_indet.render(r, theme, false);

        self.btn_open_modal
            .render(r, theme, focus.is_focused(self.btn_open_modal.id()));

        // Interactive right-click ContextMenu area
        r.fill_rounded_rect(self.context_zone, theme.border_radius, theme.surface_alt);
        r.stroke_rounded_rect(self.context_zone, theme.border_radius, theme.accent, 1.2);
        r.draw_text_in_rect(
            self.context_zone,
            "Right-click here to open ContextMenu",
            TextAlign::Center,
            VerticalAlign::Center,
            theme.font_small().with_bold(true),
            theme.text_primary,
        );
    }

    fn render_tab_sliders_scroll(
        &self,
        r: &mut Renderer<'_>,
        body: Rect,
        theme: &Theme,
        focus: &FocusManager,
    ) {
        let bx = body.x + 12;
        let by = body.y + 12;

        r.draw_text(
            Point::new(bx, by + 2),
            &format!("Corner Radius: {:.1} px", self.slider_radius.value),
            theme.font_small(),
            theme.text_primary,
        );
        self.slider_radius
            .render(r, theme, focus.is_focused(self.slider_radius.id()));

        r.draw_text(
            Point::new(bx, by + 44),
            &format!(
                "Opacity Alpha: {}%",
                (self.slider_alpha.value * 100.0).round() as u32
            ),
            theme.font_small(),
            theme.text_primary,
        );
        self.slider_alpha
            .render(r, theme, focus.is_focused(self.slider_alpha.id()));

        r.draw_text(
            Point::new(bx, by + 86),
            &format!("Shadow Blur: {:.1} px", self.slider_blur.value),
            theme.font_small(),
            theme.text_primary,
        );
        self.slider_blur
            .render(r, theme, focus.is_focused(self.slider_blur.id()));

        r.draw_text(
            Point::new(bx, by + 128),
            &format!("Stroke Width: {:.1} px", self.slider_stroke.value),
            theme.font_small(),
            theme.text_primary,
        );
        self.slider_stroke
            .render(r, theme, focus.is_focused(self.slider_stroke.id()));

        // Vertical sliders + live reactive card preview
        self.slider_vert_progress.render(
            r,
            theme,
            focus.is_focused(self.slider_vert_progress.id()),
        );
        self.slider_vert_hue
            .render(r, theme, focus.is_focused(self.slider_vert_hue.id()));

        let preview_x = self.slider_vert_hue.bounds.right_i32() + 18;
        let preview_w = (self.standalone_vbar.bounds.x - preview_x - 16).max(60) as u32;
        let preview_card = Rect::new(preview_x, by + 28, preview_w, 124);
        let dyn_color = Color::from_hsv(
            self.slider_vert_hue.value,
            0.78,
            0.92,
            (self.slider_alpha.value * 255.0).round() as u8,
        );
        r.draw_shadow(
            preview_card,
            self.slider_radius.value,
            ShadowStyle {
                offset_x: 0,
                offset_y: 6,
                blur: self.slider_blur.value,
                spread: 0.0,
                color: Color::rgba(0, 0, 0, 145),
                cutout_interior: false,
            },
        );
        r.fill_rounded_rect(preview_card, self.slider_radius.value, dyn_color);
        r.stroke_rounded_rect(
            preview_card,
            self.slider_radius.value,
            Color::WHITE,
            self.slider_stroke.value.min(8.0),
        );
        r.draw_text_in_rect(
            preview_card,
            &format!(
                "Live Preview\nHue {:.0}  |  {:.0}%",
                self.slider_vert_hue.value, self.slider_vert_progress.value
            ),
            TextAlign::Center,
            VerticalAlign::Center,
            theme.font_bold(),
            dyn_color.with_alpha(255).contrast_text(),
        );

        // Standalone horizontal & vertical scrollbars
        r.draw_text(
            Point::new(bx, by + 180),
            &format!(
                "Standalone Scrollbars  (H: {:.0} / {:.0},  V: {:.0} / {:.0})",
                self.standalone_hbar.offset,
                self.standalone_hbar.max_offset(),
                self.standalone_vbar.offset,
                self.standalone_vbar.max_offset()
            ),
            theme.font_small(),
            theme.text_secondary,
        );
        self.standalone_hbar.render(r, theme, false);
        self.standalone_vbar.render(r, theme, false);

        // Scrollable container (both X and Y scrolling!)
        let icon = &self.small_icon;
        self.scroll_container
            .render_with(r, theme, |r2, origin, vp| {
                r2.fill_rect(vp, theme.input_bg);
                for row in 0..6 {
                    for col in 0..7 {
                        let card =
                            Rect::new(origin.x + 12 + col * 128, origin.y + 12 + row * 82, 116, 70);
                        if card.intersect(vp).is_none() {
                            continue;
                        }
                        let c = Color::from_hsv(((row * 7 + col) as f32) * 18.0, 0.58, 0.72, 230);
                        r2.fill_rounded_rect(card, 8.0, c);
                        r2.draw_image(
                            icon,
                            Rect::new(card.x + 8, card.y + 18, 28, 28),
                            ScaleMode::Bilinear,
                        );
                        r2.draw_text_in_rect(
                            Rect::new(card.x + 40, card.y, card.width - 44, card.height),
                            &format!("Tile\n{},{}", col + 1, row + 1),
                            TextAlign::Left,
                            VerticalAlign::Center,
                            theme.font_small().with_bold(true),
                            c.contrast_text(),
                        );
                    }
                }
            });
    }

    fn render_tab_graphics(&self, r: &mut Renderer<'_>, body: Rect, theme: &Theme) {
        let pad = 12i32;
        let x = body.x + pad;
        let y = body.y + pad;
        let w = body.width.saturating_sub((pad * 2) as u32);
        let h = body.height.saturating_sub((pad * 2) as u32);
        let canvas = Rect::new(x, y, w, h);

        r.fill_rounded_rect(canvas, 8.0, theme.input_bg);
        r.stroke_rounded_rect(canvas, 8.0, theme.border, 1.0);

        let rad = self.slider_radius.value;
        let sw = self.slider_stroke.value;
        let alpha_u8 = (self.slider_alpha.value * 255.0).round() as u8;
        let blur = self.slider_blur.value;

        r.with_clip(canvas.inset(Edges::all(4)), |r2| {
            // 1. Shapes & Gradients column
            r2.draw_text(
                Point::new(x + 12, y + 8),
                "Shapes, Gradients & Shadows (adjust in Sliders tab!)",
                theme.font_small().with_bold(true),
                theme.text_secondary,
            );

            // Filled & outlined rect
            let rc1 = Rect::new(x + 14, y + 32, 86, 56);
            r2.fill_rect(
                rc1,
                LinearGradient::horizontal(Color::from_hex(0x0EA5E9), Color::from_hex(0x8B5CF6)),
            );
            r2.stroke_rect(rc1, Color::WHITE, 2);

            // Rounded rect with drop shadow + diagonal gradient
            let rc2 = Rect::new(x + 114, y + 32, 96, 56);
            r2.draw_shadow(
                rc2,
                rad,
                ShadowStyle {
                    offset_x: 0,
                    offset_y: 6,
                    blur,
                    spread: 0.0,
                    color: Color::rgba(0, 0, 0, 150),
                    cutout_interior: true,
                },
            );
            r2.fill_rounded_rect(
                rc2,
                rad,
                LinearGradient::diagonal(Color::from_hex(0xF97316), Color::from_hex(0xEC4899)),
            );
            r2.stroke_rounded_rect(rc2, rad, Color::rgba(255, 255, 255, 190), 2.0);

            // Radial gradient circle + outlined ellipse
            r2.fill_circle(
                (x + 256) as f32,
                (y + 60) as f32,
                28.0,
                RadialGradient::centered(Color::from_hex(0xFEF08A), Color::from_hex(0xEF4444)),
            );
            r2.stroke_circle((x + 256) as f32, (y + 60) as f32, 28.0, Color::WHITE, 2.0);

            let ell = Rect::new(x + 300, y + 34, 96, 52);
            r2.fill_ellipse(
                ell,
                LinearGradient::vertical(Color::from_hex(0x22C55E), Color::from_hex(0x0D9488)),
            );
            r2.stroke_ellipse(ell, Color::from_hex(0xA7F3D0), 2.5);

            // 2. Line Styles section
            let ly = y + 108;
            r2.draw_text(
                Point::new(x + 12, ly),
                "Line Styles: Solid, Dashed, Dotted, Outlined, Variable Width & Gradient",
                theme.font_small().with_bold(true),
                theme.text_secondary,
            );
            let lx0 = (x + 18) as f32;
            let lx1 = (x + 390) as f32;
            r2.draw_line(
                PointF::new(lx0, (ly + 28) as f32),
                PointF::new(lx1, (ly + 28) as f32),
                LineStyle::solid(Color::from_hex(0x38BDF8), sw),
            );
            r2.draw_line(
                PointF::new(lx0, (ly + 48) as f32),
                PointF::new(lx1, (ly + 48) as f32),
                LineStyle::dashed(Color::from_hex(0xF59E0B), sw, 14.0, 8.0),
            );
            r2.draw_line(
                PointF::new(lx0, (ly + 68) as f32),
                PointF::new(lx1, (ly + 68) as f32),
                LineStyle::dotted(Color::from_hex(0xEC4899), sw.max(3.0), 8.0),
            );
            r2.draw_line(
                PointF::new(lx0, (ly + 90) as f32),
                PointF::new(lx1, (ly + 90) as f32),
                LineStyle::gradient(
                    Color::from_hex(0x22C55E),
                    Color::from_hex(0x6366F1),
                    sw + 2.0,
                )
                .with_outline(Color::WHITE, 2.0),
            );

            // 3. Transparency Overlap + Nearest vs Bilinear Image Scaling on right side
            let rx = x + 416;
            r2.draw_text(
                Point::new(rx, y + 8),
                "Alpha Blending & Image Scaling",
                theme.font_small().with_bold(true),
                theme.text_secondary,
            );
            // Translucent overlapping circles
            r2.fill_circle(
                (rx + 42) as f32,
                (y + 62) as f32,
                26.0,
                Color::rgba(239, 68, 68, alpha_u8),
            );
            r2.fill_circle(
                (rx + 70) as f32,
                (y + 62) as f32,
                26.0,
                Color::rgba(34, 197, 94, alpha_u8),
            );
            r2.fill_circle(
                (rx + 56) as f32,
                (y + 84) as f32,
                26.0,
                Color::rgba(59, 130, 246, alpha_u8),
            );

            // Transparent PNG rendered over checkerboard with Nearest vs Bilinear
            let near_r = Rect::new(rx, y + 128, 78, 78);
            let bi_r = Rect::new(rx + 88, y + 128, 78, 78);
            r2.draw_checkerboard(near_r, 8, Color::rgb(65, 72, 86), Color::rgb(45, 51, 63));
            r2.draw_image(&self.sample_image, near_r, ScaleMode::Nearest);
            r2.draw_text(
                Point::new(near_r.x, near_r.bottom_i32() + 3),
                "Nearest",
                theme.font_small(),
                theme.text_secondary,
            );

            r2.draw_checkerboard(bi_r, 8, Color::rgb(65, 72, 86), Color::rgb(45, 51, 63));
            r2.draw_image(&self.sample_image, bi_r, ScaleMode::Bilinear);
            r2.draw_text(
                Point::new(bi_r.x, bi_r.bottom_i32() + 3),
                "Bilinear",
                theme.font_small(),
                theme.text_secondary,
            );
        });
    }

    fn render_tab_layouts_states(
        &self,
        r: &mut Renderer<'_>,
        body: Rect,
        theme: &Theme,
        focus: &FocusManager,
    ) {
        let bx = body.x + 12;
        let by = body.y + 12;
        let bw = body.width.saturating_sub(24);
        let half = (bw.saturating_sub(14)) / 2;

        r.draw_text(
            Point::new(bx, by + 2),
            &format!("Container Padding: {:.0}px", self.slider_layout_pad.value),
            theme.font_small(),
            theme.text_primary,
        );
        self.slider_layout_pad
            .render(r, theme, focus.is_focused(self.slider_layout_pad.id()));

        r.draw_text(
            Point::new(bx + half as i32 + 14, by + 2),
            &format!("Item Spacing: {:.0}px", self.slider_layout_gap.value),
            theme.font_small(),
            theme.text_primary,
        );
        self.slider_layout_gap
            .render(r, theme, focus.is_focused(self.slider_layout_gap.id()));

        r.draw_text(
            Point::new(bx, by + 48),
            "Cross-Axis Alignment:",
            theme.font_small(),
            theme.text_secondary,
        );
        self.radio_layout_align
            .render(r, theme, focus.is_focused(self.radio_layout_align.id()));

        // Nested Horizontal + Vertical FlexLayout demonstration
        let pad_i = self.slider_layout_pad.value.round() as i32;
        let gap_i = self.slider_layout_gap.value.round() as i32;
        let align = match self.radio_layout_align.selected {
            0 => Align::Start,
            1 => Align::Center,
            2 => Align::End,
            _ => Align::Stretch,
        };

        let demo_y = by + 100;
        let demo_h = (body.bottom_i32() - demo_y - 68).max(90) as u32;
        let outer_rect = Rect::new(bx, demo_y, bw, demo_h);

        let outer_panel = Panel::new(outer_rect)
            .with_fill(theme.surface_alt)
            .with_border(theme.border_strong);
        outer_panel.render(r, theme, false);

        let cols = FlexLayout::horizontal()
            .padding(Edges::all(pad_i))
            .spacing(gap_i)
            .align(align)
            .compute(
                outer_rect,
                &[
                    SizeConstraint::fixed(110, 46).max_size(140, 200),
                    SizeConstraint::flex(1.0).height(58).min_size(100, 40),
                    SizeConstraint::flex(2.0)
                        .height(demo_h.saturating_sub((pad_i * 2) as u32).max(60)),
                ],
            );

        // Card 1: Fixed/Min-Max constrained box
        r.fill_rounded_rect(cols[0], 6.0, theme.accent.with_alpha(190));
        r.draw_text_in_rect(
            cols[0],
            "Fixed\n110px",
            TextAlign::Center,
            VerticalAlign::Center,
            theme.font_small().with_bold(true),
            theme.text_on_accent,
        );

        // Card 2: Flex 1x box
        r.fill_rounded_rect(cols[1], 6.0, Color::from_hex(0x8B5CF6));
        r.draw_text_in_rect(
            cols[1],
            "Flex 1x",
            TextAlign::Center,
            VerticalAlign::Center,
            theme.font_small().with_bold(true),
            Color::WHITE,
        );

        // Card 3: Nested Vertical Flex Container!
        r.fill_rounded_rect(cols[2], 6.0, theme.input_bg);
        r.stroke_rounded_rect(cols[2], 6.0, theme.accent, 1.2);
        let nested = FlexLayout::vertical()
            .padding(Edges::all((pad_i / 2).max(4)))
            .spacing((gap_i / 2).max(3))
            .compute(
                cols[2],
                &[SizeConstraint::flex(1.0), SizeConstraint::flex(1.0)],
            );
        r.fill_rounded_rect(nested[0], 4.0, Color::from_hex(0x10B981));
        r.draw_text_in_rect(
            nested[0],
            "Nested VBox Top",
            TextAlign::Center,
            VerticalAlign::Center,
            theme.font_small().with_bold(true),
            Color::WHITE,
        );
        r.fill_rounded_rect(nested[1], 4.0, Color::from_hex(0xF59E0B));
        r.draw_text_in_rect(
            nested[1],
            "Nested VBox Bottom",
            TextAlign::Center,
            VerticalAlign::Center,
            theme.font_small().with_bold(true),
            Color::from_hex(0x0F172A),
        );

        // Widget State Matrix at bottom
        r.draw_text(
            Point::new(bx, body.bottom_i32() - 68),
            "Widget States (click or Tab to inspect Focused / Selected / Disabled):",
            theme.font_small(),
            theme.text_secondary,
        );
        self.btn_state_normal
            .render(r, theme, focus.is_focused(self.btn_state_normal.id()));
        self.btn_state_selected
            .render(r, theme, focus.is_focused(self.btn_state_selected.id()));
        self.btn_state_disabled.render(r, theme, false);
    }

    pub fn render_overlay(&self, renderer: &mut Renderer<'_>, theme: &Theme, viewport: Size) {
        if self.tabs.active == 0 {
            self.dropdown.render_popup(renderer, theme, viewport);
        }
    }
}
