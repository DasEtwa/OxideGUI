//! Settings application controlling theme mode, accent colors, desktop wallpaper,
//! interface scaling, and appearance options in real time.

use oxide_gui::prelude::*;

/// Live desktop appearance configuration modified by the Settings app.
#[derive(Debug, Clone)]
pub struct DesktopSettings {
    pub theme_mode: ThemeMode,
    pub accent_index: usize,
    pub wallpaper_index: usize,
    pub ui_scale: f32,
    pub show_desktop_icons: bool,
    pub enable_shadows: bool,
    pub clock_24h: bool,
    pub smooth_wallpaper: bool,
}

impl Default for DesktopSettings {
    fn default() -> Self {
        Self {
            theme_mode: ThemeMode::Dark,
            accent_index: 0,
            wallpaper_index: 0,
            ui_scale: 1.0,
            show_desktop_icons: true,
            enable_shadows: true,
            clock_24h: true,
            smooth_wallpaper: true,
        }
    }
}

pub const ACCENT_PRESETS: [(&str, Color); 6] = [
    ("Oxide Cyan", Color::from_hex(0x0EA5E9)),
    ("Violet", Color::from_hex(0x8B5CF6)),
    ("Emerald", Color::from_hex(0x10B981)),
    ("Amber", Color::from_hex(0xF59E0B)),
    ("Rose", Color::from_hex(0xF43F5E)),
    ("Ember", Color::from_hex(0xF97316)),
];

impl DesktopSettings {
    pub fn build_theme(&self) -> Theme {
        let (_, accent) = ACCENT_PRESETS[self.accent_index.min(ACCENT_PRESETS.len() - 1)];
        Theme::from_mode(self.theme_mode)
            .with_accent(accent)
            .with_scale(self.ui_scale)
            .with_shadows(self.enable_shadows)
    }
}

pub struct SettingsApp {
    pub mode_radio: RadioGroup,
    pub accent_buttons: Vec<Button>,
    pub wallpaper_dropdown: Dropdown,
    pub wallpaper_preview: ImageView,
    pub scale_slider: Slider,
    pub toggle_shortcuts: ToggleButton,
    pub toggle_shadows: ToggleButton,
    pub check_24h: Checkbox,
    pub check_smooth_wp: Checkbox,
    pub reset_button: Button,
    pub request_reset_modal: bool,
}

impl SettingsApp {
    pub fn new(wallpaper_names: Vec<String>, settings: &DesktopSettings) -> Self {
        let accent_buttons = ACCENT_PRESETS
            .iter()
            .enumerate()
            .map(|(i, &(name, color))| {
                Button::new(name)
                    .with_variant(ButtonVariant::Custom(
                        WidgetStyle::new()
                            .background(color)
                            .text_color(color.contrast_text())
                            .border(Color::rgba(255, 255, 255, 110)),
                    ))
                    .with_selected(i == settings.accent_index)
                    .with_tooltip(format!("Set accent color to {}", name))
            })
            .collect();

        Self {
            mode_radio: RadioGroup::new(
                vec!["Dark Mode".into(), "Light Mode".into()],
                if settings.theme_mode == ThemeMode::Dark {
                    0
                } else {
                    1
                },
            )
            .with_direction(Direction::Horizontal),
            accent_buttons,
            wallpaper_dropdown: Dropdown::new(wallpaper_names, settings.wallpaper_index),
            // Preview is populated lazily with an Arc-shared handle only when Settings is visible!
            wallpaper_preview: ImageView::new(None)
                .with_fit(ImageFit::Cover)
                .with_checkerboard(false),
            scale_slider: Slider::horizontal(0.85, 1.35, settings.ui_scale)
                .with_step(0.05)
                .with_tooltip("Adjust global UI typography and scaling"),
            toggle_shortcuts: ToggleButton::new(
                "Show Desktop Shortcuts",
                settings.show_desktop_icons,
            ),
            toggle_shadows: ToggleButton::new(
                "Enable Window Drop Shadows",
                settings.enable_shadows,
            ),
            check_24h: Checkbox::new("Use 24-Hour Taskbar Clock", settings.clock_24h),
            check_smooth_wp: Checkbox::new(
                "Bilinear Wallpaper Filtering (uncheck for Nearest)",
                settings.smooth_wallpaper,
            ),
            reset_button: Button::new("Reset to Defaults")
                .with_variant(ButtonVariant::Danger)
                .with_tooltip("Restore all OxideOS appearance settings to defaults"),
            request_reset_modal: false,
        }
    }

    /// Releases the preview handle when Settings is closed or under memory pressure.
    pub fn release_preview(&mut self) {
        self.wallpaper_preview.image = None;
    }

    /// Attaches an `Arc`-shared wallpaper preview handle (0 extra pixel bytes).
    pub fn set_preview_image(&mut self, img: Option<Image>) {
        self.wallpaper_preview.image = img;
    }

    /// Synchronizes widget states if settings were changed externally (e.g., taskbar theme button).
    pub fn sync_from_settings(&mut self, settings: &DesktopSettings, wallpaper_img: Option<Image>) {
        self.mode_radio.selected = if settings.theme_mode == ThemeMode::Dark {
            0
        } else {
            1
        };
        for (i, b) in self.accent_buttons.iter_mut().enumerate() {
            b.selected = i == settings.accent_index;
        }
        self.wallpaper_dropdown.selected = settings.wallpaper_index;
        if let Some(img) = wallpaper_img {
            self.wallpaper_preview.image = Some(img);
        }
        self.wallpaper_preview.scale_mode = if settings.smooth_wallpaper {
            ScaleMode::Bilinear
        } else {
            ScaleMode::Nearest
        };
        self.scale_slider.value = settings.ui_scale;
        self.toggle_shortcuts.active = settings.show_desktop_icons;
        self.toggle_shadows.active = settings.enable_shadows;
        self.check_24h.checked = settings.clock_24h;
        self.check_smooth_wp.checked = settings.smooth_wallpaper;
    }

    fn layout(&mut self, client: Rect) {
        let pad = 14i32;
        let x = client.x + pad;
        let w = client.width.saturating_sub((pad * 2) as u32);
        let mut y = client.y + pad + 20;

        // Theme mode row
        self.mode_radio.set_bounds(Rect::new(x, y, w.min(280), 28));
        y += 46;

        // Accent color swatches (3x2 grid)
        let swatch_area = Rect::new(x, y + 18, w, 68);
        let swatch_rects = GridLayout::new(3)
            .gap(8, 8)
            .compute(swatch_area, self.accent_buttons.len());
        for (btn, r) in self.accent_buttons.iter_mut().zip(swatch_rects) {
            btn.set_bounds(r);
        }
        y += 98;

        // Wallpaper selector + preview side-by-side
        let left_w = w.saturating_sub(176).max(160);
        self.wallpaper_dropdown
            .set_bounds(Rect::new(x, y + 20, left_w, 32));
        self.wallpaper_preview
            .set_bounds(Rect::new(x + left_w as i32 + 12, y + 4, 160, 92));
        y += 108;

        // Interface scale slider
        self.scale_slider
            .set_bounds(Rect::new(x, y + 20, w.saturating_sub(70), 24));
        y += 56;

        // Toggles & checkboxes
        self.toggle_shortcuts.set_bounds(Rect::new(x, y, w, 28));
        y += 32;
        self.toggle_shadows.set_bounds(Rect::new(x, y, w, 28));
        y += 34;
        self.check_24h.set_bounds(Rect::new(x, y, w, 26));
        y += 30;
        self.check_smooth_wp.set_bounds(Rect::new(x, y, w, 26));
        y += 38;

        self.reset_button.set_bounds(Rect::new(x, y, 160, 34));
    }

    pub fn handle_overlay_event(
        &mut self,
        event: &Event,
        ctx: &mut WidgetContext<'_>,
        viewport: Size,
        settings: &mut DesktopSettings,
    ) -> (EventOutcome, bool) {
        let res = self
            .wallpaper_dropdown
            .handle_popup_event(event, ctx, viewport);
        let mut settings_changed = false;
        if let Some(idx) = self.wallpaper_dropdown.take_changed() {
            settings.wallpaper_index = idx;
            settings_changed = true;
        }
        (res, settings_changed)
    }

    pub fn handle_event(
        &mut self,
        event: &Event,
        client: Rect,
        ctx: &mut WidgetContext<'_>,
        settings: &mut DesktopSettings,
        wallpaper_count: usize,
    ) -> (EventOutcome, bool) {
        self.layout(client);
        let mut out = EventOutcome::IGNORED;
        let mut changed = false;

        out.merge(self.mode_radio.handle_event(event, ctx));
        if let Some(sel) = self.mode_radio.take_changed() {
            settings.theme_mode = if sel == 0 {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            };
            // Automatically pair daylight wallpaper when switching to light mode if on aurora.
            if settings.theme_mode == ThemeMode::Light
                && settings.wallpaper_index == 0
                && wallpaper_count > 2
            {
                settings.wallpaper_index = 2;
                self.wallpaper_dropdown.selected = 2;
            } else if settings.theme_mode == ThemeMode::Dark && settings.wallpaper_index == 2 {
                settings.wallpaper_index = 0;
                self.wallpaper_dropdown.selected = 0;
            }
            changed = true;
        }

        for (i, btn) in self.accent_buttons.iter_mut().enumerate() {
            out.merge(btn.handle_event(event, ctx));
            if btn.take_clicked() {
                settings.accent_index = i;
                changed = true;
            }
        }
        for (i, btn) in self.accent_buttons.iter_mut().enumerate() {
            btn.selected = i == settings.accent_index;
        }

        out.merge(self.wallpaper_dropdown.handle_event(event, ctx));
        out.merge(self.scale_slider.handle_event(event, ctx));
        if let Some(v) = self.scale_slider.take_changed() {
            settings.ui_scale = v;
            changed = true;
        }

        out.merge(self.toggle_shortcuts.handle_event(event, ctx));
        if let Some(v) = self.toggle_shortcuts.take_changed() {
            settings.show_desktop_icons = v;
            changed = true;
        }

        out.merge(self.toggle_shadows.handle_event(event, ctx));
        if let Some(v) = self.toggle_shadows.take_changed() {
            settings.enable_shadows = v;
            changed = true;
        }

        out.merge(self.check_24h.handle_event(event, ctx));
        if let Some(v) = self.check_24h.take_changed() {
            settings.clock_24h = v;
            changed = true;
        }

        out.merge(self.check_smooth_wp.handle_event(event, ctx));
        if let Some(v) = self.check_smooth_wp.take_changed() {
            settings.smooth_wallpaper = v;
            self.wallpaper_preview.scale_mode = if v {
                ScaleMode::Bilinear
            } else {
                ScaleMode::Nearest
            };
            changed = true;
        }

        out.merge(self.reset_button.handle_event(event, ctx));
        if self.reset_button.take_clicked() {
            self.request_reset_modal = true;
            out.consumed = true;
            out.redraw = true;
        }

        if changed {
            out.redraw = true;
        }
        (out, changed)
    }

    pub fn render(
        &mut self,
        renderer: &mut Renderer<'_>,
        client: Rect,
        theme: &Theme,
        focus: &FocusManager,
    ) {
        self.layout(client);
        let pad = 14i32;
        let x = client.x + pad;
        let w = client.width.saturating_sub((pad * 2) as u32);
        let mut y = client.y + pad;

        renderer.draw_text(
            Point::new(x, y),
            "Theme Polarity",
            theme.font_bold(),
            theme.text_primary,
        );
        self.mode_radio
            .render(renderer, theme, focus.is_focused(self.mode_radio.id()));
        y += 66;

        renderer.draw_text(
            Point::new(x, y),
            "Accent Color",
            theme.font_bold(),
            theme.text_primary,
        );
        for btn in &self.accent_buttons {
            btn.render(renderer, theme, focus.is_focused(btn.id()));
            if btn.selected {
                renderer.stroke_rounded_rect(
                    btn.bounds.inflate(2),
                    theme.border_radius + 1.0,
                    theme.text_primary,
                    2.0,
                );
            }
        }
        y += 98;

        renderer.draw_text(
            Point::new(x, y),
            "Desktop Wallpaper (PNG)",
            theme.font_bold(),
            theme.text_primary,
        );
        self.wallpaper_dropdown.render(
            renderer,
            theme,
            focus.is_focused(self.wallpaper_dropdown.id()),
        );
        self.wallpaper_preview.render(renderer, theme, false);
        y += 108;

        renderer.draw_text(
            Point::new(x, y),
            "Interface Scaling",
            theme.font_bold(),
            theme.text_primary,
        );
        self.scale_slider
            .render(renderer, theme, focus.is_focused(self.scale_slider.id()));
        let pct = format!("{}%", (self.scale_slider.value * 100.0).round() as u32);
        renderer.draw_text_in_rect(
            Rect::new(x + w as i32 - 64, y + 18, 64, 26),
            &pct,
            TextAlign::Right,
            VerticalAlign::Center,
            theme.font_bold(),
            theme.accent,
        );

        self.toggle_shortcuts.render(
            renderer,
            theme,
            focus.is_focused(self.toggle_shortcuts.id()),
        );
        self.toggle_shadows
            .render(renderer, theme, focus.is_focused(self.toggle_shadows.id()));
        self.check_24h
            .render(renderer, theme, focus.is_focused(self.check_24h.id()));
        self.check_smooth_wp
            .render(renderer, theme, focus.is_focused(self.check_smooth_wp.id()));
        self.reset_button
            .render(renderer, theme, focus.is_focused(self.reset_button.id()));
    }

    pub fn render_overlay(&self, renderer: &mut Renderer<'_>, theme: &Theme, viewport: Size) {
        self.wallpaper_dropdown
            .render_popup(renderer, theme, viewport);
    }
}
