//! Native PNG Image Viewer application demonstrating local PNG decoding,
//! image dimensions, alpha transparency compositing, zoom controls, and scaling filters.

use std::fs;
use std::path::PathBuf;

use oxide_gui::prelude::*;

pub struct ImageViewerApp {
    pub path_input: TextInput,
    pub btn_load: Button,
    pub preset_dropdown: Dropdown,
    preset_paths: Vec<PathBuf>,
    pub btn_zoom_out: Button,
    pub btn_zoom_100: Button,
    pub btn_zoom_in: Button,
    pub btn_fit: Button,
    pub zoom_slider: Slider,
    pub check_checker: Checkbox,
    pub filter_radio: RadioGroup,
    pub scroll: ScrollContainer,
    pub image_view: ImageView,
    pub fit_mode: bool,
    pub zoom: f32,
    pub info_text: String,
    pub error_text: Option<String>,
}

impl ImageViewerApp {
    pub fn new(png_files: Vec<(String, PathBuf)>, default_index: usize) -> Self {
        let names: Vec<String> = png_files.iter().map(|(n, _)| n.clone()).collect();
        let paths: Vec<PathBuf> = png_files.iter().map(|(_, p)| p.clone()).collect();
        let idx = default_index.min(paths.len().saturating_sub(1));
        let initial_path = paths
            .get(idx)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();

        let app = Self {
            path_input: TextInput::new("Local .png path...")
                .with_text(initial_path.clone())
                .with_monospace(true),
            btn_load: Button::new("Load PNG")
                .with_variant(ButtonVariant::Primary)
                .with_tooltip("Decode PNG file from disk via native OxideGUI PNG decoder"),
            preset_dropdown: Dropdown::new(names, idx),
            preset_paths: paths,
            btn_zoom_out: Button::new("-").with_tooltip("Zoom out 25%"),
            btn_zoom_100: Button::new("100%").with_tooltip("Actual pixel size (1:1)"),
            btn_zoom_in: Button::new("+").with_tooltip("Zoom in 25%"),
            btn_fit: Button::new("Fit").with_tooltip("Fit image inside viewer"),
            zoom_slider: Slider::horizontal(0.25, 4.0, 1.0)
                .with_step(0.05)
                .with_tooltip("Zoom level (25% - 400%)"),
            check_checker: Checkbox::new("Transparency Grid", true),
            filter_radio: RadioGroup::new(vec!["Bilinear".into(), "Nearest".into()], 0)
                .with_direction(Direction::Horizontal),
            scroll: ScrollContainer::new(Rect::new(0, 0, 500, 320), Size::new(500, 320)),
            image_view: ImageView::new(None)
                .with_fit(ImageFit::Zoom(1.0))
                .with_checkerboard(true),
            fit_mode: false,
            zoom: 1.0,
            info_text: String::from("No PNG loaded"),
            error_text: None,
        };
        // Lazy-load: do NOT eagerly decode the initial PNG while the Image Viewer window is closed!
        // `ensure_loaded()` decodes full resolution on demand when the window opens or is shown.
        app
    }

    /// Reloads the selected PNG at full fidelity if it was deferred or released on close/pressure.
    pub fn ensure_loaded(&mut self) {
        if self.image_view.image.is_none() && self.error_text.is_none() {
            let p = self.path_input.text.clone();
            if !p.trim().is_empty() {
                self.load_from_path(&p);
            }
        }
    }

    /// Releases the decoded RGBA pixel buffer when the window is closed or hidden under pressure,
    /// preserving path/zoom/mode state so full-resolution fidelity restores cleanly on demand.
    pub fn release_decoded_image(&mut self) {
        self.image_view.image = None;
    }

    pub fn load_from_path(&mut self, path_str: &str) {
        let trimmed = path_str.trim();
        if trimmed.is_empty() {
            self.error_text = Some(String::from("Enter a PNG file path."));
            return;
        }
        let file_bytes = fs::metadata(trimmed).map(|m| m.len()).unwrap_or(0);
        match decode_png_file(trimmed) {
            Ok(img) => {
                let w = img.width();
                let h = img.height();
                let has_alpha = img
                    .pixels_rgba()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[3] < 255);
                let name = PathBuf::from(trimmed)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| trimmed.to_string());
                self.info_text = format!(
                    "{}  |  {} x {} px  |  {:.1} KB  |  Alpha: {}",
                    name,
                    w,
                    h,
                    file_bytes as f64 / 1024.0,
                    if has_alpha { "Transparent" } else { "Opaque" }
                );
                self.error_text = None;
                self.image_view.image = Some(img);
                // Auto-fit large wallpapers; show 100% for smaller transparent icons/badges.
                if w > 520 || h > 360 {
                    self.fit_mode = true;
                    self.image_view.fit = ImageFit::Contain;
                } else {
                    self.fit_mode = false;
                    self.zoom = 1.0;
                    self.zoom_slider.value = 1.0;
                    self.image_view.fit = ImageFit::Zoom(1.0);
                }
                self.scroll.set_scroll(0.0, 0.0);
            }
            Err(err) => {
                self.error_text = Some(format!("PNG error: {}", err));
            }
        }
    }

    fn set_zoom(&mut self, z: f32) {
        self.fit_mode = false;
        self.zoom = z.clamp(0.25, 4.0);
        self.zoom_slider.value = self.zoom;
        self.image_view.fit = ImageFit::Zoom(self.zoom);
    }

    fn layout(&mut self, client: Rect) {
        let pad = 8i32;
        let w = client.width.saturating_sub((pad * 2) as u32);
        let top1 = Rect::new(client.x + pad, client.y + pad, w, 30);
        let row1 = FlexLayout::horizontal().spacing(6).compute(
            top1,
            &[
                SizeConstraint::fixed(195, 30),
                SizeConstraint::flex(1.0).height(30),
                SizeConstraint::fixed(88, 30),
            ],
        );
        self.preset_dropdown.set_bounds(row1[0]);
        self.path_input.set_bounds(row1[1]);
        self.btn_load.set_bounds(row1[2]);

        let top2 = Rect::new(client.x + pad, client.y + pad + 38, w, 28);
        let row2 = FlexLayout::horizontal().spacing(6).compute(
            top2,
            &[
                SizeConstraint::fixed(30, 28),
                SizeConstraint::fixed(52, 28),
                SizeConstraint::fixed(30, 28),
                SizeConstraint::fixed(44, 28),
                SizeConstraint::flex(1.0).height(24).min_size(80, 24),
                SizeConstraint::fixed(142, 26),
                SizeConstraint::fixed(156, 26),
            ],
        );
        self.btn_zoom_out.set_bounds(row2[0]);
        self.btn_zoom_100.set_bounds(row2[1]);
        self.btn_zoom_in.set_bounds(row2[2]);
        self.btn_fit.set_bounds(row2[3]);
        self.zoom_slider.set_bounds(row2[4]);
        self.check_checker.set_bounds(row2[5]);
        self.filter_radio.set_bounds(row2[6]);

        let canvas_y = client.y + pad + 74;
        let status_h = 26u32;
        let canvas_h = client
            .height
            .saturating_sub((pad as u32) + 74 + status_h + 6);
        let canvas_rect = Rect::new(client.x + pad, canvas_y, w, canvas_h);
        self.scroll.set_bounds(canvas_rect);

        let content_sz = if self.fit_mode {
            Size::new(
                canvas_rect.width.saturating_sub(2),
                canvas_rect.height.saturating_sub(2),
            )
        } else if let Some(ref img) = self.image_view.image {
            let sw = ((img.width() as f32) * self.zoom).round().max(1.0) as u32 + 24;
            let sh = ((img.height() as f32) * self.zoom).round().max(1.0) as u32 + 24;
            Size::new(
                sw.max(canvas_rect.width.saturating_sub(2)),
                sh.max(canvas_rect.height.saturating_sub(2)),
            )
        } else {
            Size::new(canvas_rect.width, canvas_rect.height)
        };
        self.scroll.set_content_size(content_sz);
    }

    pub fn handle_overlay_event(
        &mut self,
        event: &Event,
        ctx: &mut WidgetContext<'_>,
        viewport: Size,
    ) -> EventOutcome {
        let res = self
            .preset_dropdown
            .handle_popup_event(event, ctx, viewport);
        if let Some(idx) = self.preset_dropdown.take_changed() {
            if let Some(path) = self.preset_paths.get(idx).cloned() {
                let ps = path.to_string_lossy().to_string();
                self.path_input.set_text(ps.clone());
                self.load_from_path(&ps);
            }
            return EventOutcome::CONSUMED;
        }
        res
    }

    pub fn handle_event(
        &mut self,
        event: &Event,
        client: Rect,
        ctx: &mut WidgetContext<'_>,
    ) -> EventOutcome {
        self.layout(client);
        let mut out = EventOutcome::IGNORED;

        out.merge(self.preset_dropdown.handle_event(event, ctx));
        out.merge(self.path_input.handle_event(event, ctx));
        if self.path_input.take_submitted() {
            let p = self.path_input.text.clone();
            self.load_from_path(&p);
            out.consumed = true;
            out.redraw = true;
        }
        out.merge(self.btn_load.handle_event(event, ctx));
        if self.btn_load.take_clicked() {
            let p = self.path_input.text.clone();
            self.load_from_path(&p);
            out.consumed = true;
            out.redraw = true;
        }

        out.merge(self.btn_zoom_out.handle_event(event, ctx));
        if self.btn_zoom_out.take_clicked() {
            self.set_zoom(self.zoom - 0.25);
            out.consumed = true;
            out.redraw = true;
        }
        out.merge(self.btn_zoom_100.handle_event(event, ctx));
        if self.btn_zoom_100.take_clicked() {
            self.set_zoom(1.0);
            out.consumed = true;
            out.redraw = true;
        }
        out.merge(self.btn_zoom_in.handle_event(event, ctx));
        if self.btn_zoom_in.take_clicked() {
            self.set_zoom(self.zoom + 0.25);
            out.consumed = true;
            out.redraw = true;
        }
        out.merge(self.btn_fit.handle_event(event, ctx));
        if self.btn_fit.take_clicked() {
            self.fit_mode = true;
            self.image_view.fit = ImageFit::Contain;
            self.scroll.set_scroll(0.0, 0.0);
            out.consumed = true;
            out.redraw = true;
        }

        out.merge(self.zoom_slider.handle_event(event, ctx));
        if let Some(z) = self.zoom_slider.take_changed() {
            self.set_zoom(z);
            out.consumed = true;
            out.redraw = true;
        }

        out.merge(self.check_checker.handle_event(event, ctx));
        if let Some(checked) = self.check_checker.take_changed() {
            self.image_view.show_checkerboard = checked;
            out.redraw = true;
        }

        out.merge(self.filter_radio.handle_event(event, ctx));
        if let Some(sel) = self.filter_radio.take_changed() {
            self.image_view.scale_mode = if sel == 0 {
                ScaleMode::Bilinear
            } else {
                ScaleMode::Nearest
            };
            out.redraw = true;
        }

        if !out.consumed {
            out.merge(self.scroll.handle_event(event, ctx));
        }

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
        self.preset_dropdown
            .render(renderer, theme, focus.is_focused(self.preset_dropdown.id()));
        self.path_input
            .render(renderer, theme, focus.is_focused(self.path_input.id()));
        self.btn_load
            .render(renderer, theme, focus.is_focused(self.btn_load.id()));
        self.btn_zoom_out
            .render(renderer, theme, focus.is_focused(self.btn_zoom_out.id()));
        self.btn_zoom_100
            .render(renderer, theme, focus.is_focused(self.btn_zoom_100.id()));
        self.btn_zoom_in
            .render(renderer, theme, focus.is_focused(self.btn_zoom_in.id()));
        self.btn_fit
            .render(renderer, theme, focus.is_focused(self.btn_fit.id()));
        self.zoom_slider
            .render(renderer, theme, focus.is_focused(self.zoom_slider.id()));
        self.check_checker
            .render(renderer, theme, focus.is_focused(self.check_checker.id()));
        self.filter_radio
            .render(renderer, theme, focus.is_focused(self.filter_radio.id()));

        let content_sz = self.scroll.content_size;
        let show_checker = self.image_view.show_checkerboard;
        let mode = self.image_view.scale_mode;
        let fit = self.image_view.fit;
        let img_opt = self.image_view.image.clone();

        self.scroll.render_with(renderer, theme, |r, origin, vp| {
            let draw_bounds = if matches!(fit, ImageFit::Contain) {
                vp
            } else {
                Rect::new(origin.x, origin.y, content_sz.width, content_sz.height)
            };
            let mut iv = ImageView::new(img_opt)
                .with_fit(fit)
                .with_scale_mode(mode)
                .with_checkerboard(show_checker);
            iv.show_border = false;
            iv.set_bounds(draw_bounds);
            iv.render(r, theme, false);
        });

        // Bottom info bar
        let status_h = 26u32;
        let status_r = Rect::new(
            client.x,
            client.bottom_i32() - status_h as i32,
            client.width,
            status_h,
        );
        renderer.fill_rect(status_r, theme.surface_alt);
        renderer.fill_rect(
            Rect::new(status_r.x, status_r.y, status_r.width, 1),
            theme.border,
        );

        let left = self.error_text.as_deref().unwrap_or(&self.info_text);
        let left_col = if self.error_text.is_some() {
            theme.danger
        } else {
            theme.text_secondary
        };
        let zoom_lbl = if self.fit_mode {
            String::from("Zoom: Fit")
        } else {
            format!("Zoom: {}%", (self.zoom * 100.0).round() as u32)
        };
        renderer.draw_text_in_rect(
            Rect::new(
                status_r.x + 10,
                status_r.y,
                status_r.width.saturating_sub(110),
                status_r.height,
            ),
            left,
            TextAlign::Left,
            VerticalAlign::Center,
            theme.font_small(),
            left_col,
        );
        renderer.draw_text_in_rect(
            Rect::new(status_r.right_i32() - 100, status_r.y, 90, status_r.height),
            &zoom_lbl,
            TextAlign::Right,
            VerticalAlign::Center,
            theme.font_small().with_bold(true),
            theme.accent,
        );
    }

    pub fn render_overlay(&self, renderer: &mut Renderer<'_>, theme: &Theme, viewport: Size) {
        self.preset_dropdown.render_popup(renderer, theme, viewport);
    }
}
