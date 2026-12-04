//! OxideOS desktop shell: lazy PNG wallpapers, bounded caches, exact occlusion culling,
//! transparent PNG shortcuts, taskbar, Start menu, live system clock, window manager,
//! Resource Monitor diagnostics app, and all 5 demonstration applications.

use oxide_gui::prelude::*;

use crate::apps::calculator::CalculatorApp;
use crate::apps::diagnostics::DiagnosticsApp;
use crate::apps::image_viewer::ImageViewerApp;
use crate::apps::settings::{DesktopSettings, SettingsApp};
use crate::apps::text_editor::TextEditorApp;
use crate::apps::widget_lab::WidgetLabApp;
use crate::assets::OxideAssets;

const TASKBAR_HEIGHT: u32 = 44;

const WIN_WIDGET_LAB: &str = "widget_lab";
const WIN_CALCULATOR: &str = "calculator";
const WIN_SETTINGS: &str = "settings";
const WIN_TEXT_EDITOR: &str = "text_editor";
const WIN_IMAGE_VIEWER: &str = "image_viewer";
const WIN_DIAGNOSTICS: &str = "diagnostics";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModalPurpose {
    None,
    About,
    ConfirmResetSettings,
    ConfirmDiscardEditor,
    WidgetLabDemo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContextPurpose {
    Desktop,
    WidgetLab,
}

struct DesktopShortcut {
    app_id: &'static str,
    label: &'static str,
    icon: Image,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ScaledWallpaperKey {
    index: usize,
    width: u32,
    height: u32,
    smooth: bool,
}

pub struct OxideOsApp {
    assets: OxideAssets,
    settings: DesktopSettings,
    theme: Theme,
    /// Bounded LRU cache for viewport-scaled wallpapers (never evicts pinned active entry).
    scaled_wp_cache: BoundedCache<ScaledWallpaperKey, Image>,
    /// Full-fidelity fallback when a 4K scaled wallpaper exceeds the evictable cache budget.
    active_oversized_scaled_wp: Option<(ScaledWallpaperKey, Image)>,
    pinned_scaled_key: Option<ScaledWallpaperKey>,

    shortcuts: Vec<DesktopShortcut>,
    selected_shortcut: Option<usize>,
    hovered_shortcut: Option<usize>,

    wm: WindowManager,
    calculator: CalculatorApp,
    settings_app: SettingsApp,
    text_editor: TextEditorApp,
    image_viewer: ImageViewerApp,
    widget_lab: WidgetLabApp,
    diagnostics_app: DiagnosticsApp,

    focus: FocusManager,
    tooltips: TooltipManager,
    context_menu: ContextMenu,
    context_purpose: ContextPurpose,
    modal: ModalDialog,
    modal_purpose: ModalPurpose,

    start_menu_open: bool,
    start_btn_hovered: bool,
    hovered_start_item: Option<usize>,
    hovered_task_btn: Option<usize>,
    theme_btn: Button,

    last_clock_text: String,
    last_date_text: String,
    last_elapsed_ms: u64,
    host_minimized: bool,
    efficiency: RenderEfficiencyStats,
    smoke_exit_ms: Option<u64>,
    rendered_frames: u64,
}

impl OxideOsApp {
    pub fn new(assets: OxideAssets, smoke_exit_ms: Option<u64>, open_diagnostics: bool) -> Self {
        let budget = ResourceBudget::default();
        let settings = DesktopSettings::default();
        let theme = settings.build_theme();

        let wp_names: Vec<String> = assets
            .wallpaper_entries
            .iter()
            .map(|e| e.name.clone())
            .collect();
        let png_files = assets.list_png_files();
        let default_png_idx = png_files
            .iter()
            .position(|(name, _)| name == "sample_alpha_showcase.png")
            .unwrap_or(0);

        let shortcuts = vec![
            DesktopShortcut {
                app_id: WIN_WIDGET_LAB,
                label: "Widget Lab",
                icon: assets.icon_widget_lab.clone(),
            },
            DesktopShortcut {
                app_id: WIN_CALCULATOR,
                label: "Calculator",
                icon: assets.icon_calculator.clone(),
            },
            DesktopShortcut {
                app_id: WIN_TEXT_EDITOR,
                label: "Text Editor",
                icon: assets.icon_editor.clone(),
            },
            DesktopShortcut {
                app_id: WIN_IMAGE_VIEWER,
                label: "Image Viewer",
                icon: assets.icon_viewer.clone(),
            },
            DesktopShortcut {
                app_id: WIN_SETTINGS,
                label: "Settings",
                icon: assets.icon_settings.clone(),
            },
            DesktopShortcut {
                app_id: WIN_DIAGNOSTICS,
                label: "Resources",
                icon: assets.icon_diagnostics.clone(),
            },
        ];

        let mut wm = WindowManager::new();

        let mut w_settings =
            InternalWindow::new(WIN_SETTINGS, "Settings", Rect::new(140, 44, 520, 560))
                .with_icon(assets.icon_settings.clone())
                .with_min_size(Size::new(430, 500));
        w_settings.open = false;

        let mut w_editor =
            InternalWindow::new(WIN_TEXT_EDITOR, "Text Editor", Rect::new(170, 54, 620, 460))
                .with_icon(assets.icon_editor.clone())
                .with_min_size(Size::new(420, 300));
        w_editor.open = false;

        let mut w_viewer = InternalWindow::new(
            WIN_IMAGE_VIEWER,
            "Image Viewer (Native PNG)",
            Rect::new(200, 48, 660, 510),
        )
        .with_icon(assets.icon_viewer.clone())
        .with_min_size(Size::new(560, 360));
        w_viewer.open = false;

        let mut w_diag = InternalWindow::new(
            WIN_DIAGNOSTICS,
            "Resource Monitor",
            Rect::new(260, 64, 560, 456),
        )
        .with_icon(assets.icon_diagnostics.clone())
        .with_min_size(Size::new(480, 420));
        w_diag.open = open_diagnostics;

        let w_calc =
            InternalWindow::new(WIN_CALCULATOR, "Calculator", Rect::new(910, 56, 326, 446))
                .with_icon(assets.icon_calculator.clone())
                .with_min_size(Size::new(270, 360));

        let w_lab = InternalWindow::new(
            WIN_WIDGET_LAB,
            "Widget Laboratory",
            Rect::new(118, 30, 770, 620),
        )
        .with_icon(assets.icon_widget_lab.clone())
        .with_min_size(Size::new(620, 500));

        wm.add_window(w_settings);
        wm.add_window(w_editor);
        wm.add_window(w_viewer);
        wm.add_window(w_calc);
        wm.add_window(w_lab);
        wm.add_window(w_diag);

        let calculator = CalculatorApp::new();
        let settings_app = SettingsApp::new(wp_names, &settings);
        let text_editor = TextEditorApp::new(assets.welcome_txt_path.clone());
        let image_viewer = ImageViewerApp::new(png_files, default_png_idx);
        let sample_alpha = assets
            .load_sample_alpha()
            .unwrap_or_else(|_| assets.icon_widget_lab.clone());
        let widget_lab = WidgetLabApp::new(
            sample_alpha,
            assets.icon_oxide.clone(),
            assets.icon_widget_lab.clone(),
        );
        let diagnostics_app = DiagnosticsApp::new();

        let theme_btn = Button::new("Light")
            .with_variant(ButtonVariant::Ghost)
            .with_tooltip("Switch between Dark and Light themes");

        Self {
            assets,
            settings,
            theme,
            scaled_wp_cache: BoundedCache::new(budget.image_cache_max_bytes, 2),
            active_oversized_scaled_wp: None,
            pinned_scaled_key: None,
            shortcuts,
            selected_shortcut: None,
            hovered_shortcut: None,
            wm,
            calculator,
            settings_app,
            text_editor,
            image_viewer,
            widget_lab,
            diagnostics_app,
            focus: FocusManager::new(),
            tooltips: TooltipManager::new(),
            context_menu: ContextMenu::new(),
            context_purpose: ContextPurpose::Desktop,
            modal: ModalDialog::new(),
            modal_purpose: ModalPurpose::None,
            start_menu_open: false,
            start_btn_hovered: false,
            hovered_start_item: None,
            hovered_task_btn: None,
            theme_btn,
            last_clock_text: String::from("00:00:00"),
            last_date_text: String::from("2026-01-01"),
            last_elapsed_ms: 0,
            host_minimized: false,
            efficiency: RenderEfficiencyStats::default(),
            smoke_exit_ms,
            rendered_frames: 0,
        }
    }

    #[cfg(test)]
    pub fn efficiency_stats(&self) -> RenderEfficiencyStats {
        self.efficiency
    }

    /// Trims evictable caches and releases unused hidden-window decoded image buffers.
    /// Never discards user state or silently downscales images; full fidelity restores on demand.
    pub fn apply_memory_pressure(&mut self, pressure: MemoryPressure) -> usize {
        let mut evicted = 0usize;
        if pressure == MemoryPressure::Critical {
            if let Some(k) = self.pinned_scaled_key.take() {
                self.scaled_wp_cache.unpin(&k);
            }
            self.active_oversized_scaled_wp = None;
        }
        evicted += self.scaled_wp_cache.handle_pressure(pressure);
        evicted += self.assets.handle_pressure(pressure);

        // Release decoded images for closed/hidden windows while preserving path/settings.
        if !self
            .wm
            .get(WIN_SETTINGS)
            .map(|w| w.is_visible())
            .unwrap_or(false)
        {
            self.settings_app.release_preview();
        }
        if !self
            .wm
            .get(WIN_IMAGE_VIEWER)
            .map(|w| w.is_visible())
            .unwrap_or(false)
        {
            self.image_viewer.release_decoded_image();
        }
        evicted
    }

    #[cfg(test)]
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    #[cfg(test)]
    pub fn window_manager(&self) -> &WindowManager {
        &self.wm
    }

    #[cfg(test)]
    pub fn rendered_frames(&self) -> u64 {
        self.rendered_frames
    }

    fn workspace_rect(viewport: Size) -> Rect {
        Rect::new(
            0,
            0,
            viewport.width,
            viewport.height.saturating_sub(TASKBAR_HEIGHT),
        )
    }

    fn taskbar_rect(viewport: Size) -> Rect {
        Rect::new(
            0,
            viewport.height.saturating_sub(TASKBAR_HEIGHT) as i32,
            viewport.width,
            TASKBAR_HEIGHT,
        )
    }

    fn clock_rects(viewport: Size) -> (Rect, Rect) {
        let tb = Self::taskbar_rect(viewport);
        (
            Rect::new(tb.right_i32() - 122, tb.y + 3, 114, 20),
            Rect::new(tb.right_i32() - 122, tb.y + 22, 114, 18),
        )
    }

    fn start_button_rect(viewport: Size) -> Rect {
        let tb = Self::taskbar_rect(viewport);
        Rect::new(tb.x + 8, tb.y + 6, 108, tb.height.saturating_sub(12))
    }

    fn start_menu_rect(&self, viewport: Size) -> Rect {
        let w = 296u32;
        let h = 56 + (self.shortcuts.len() as u32) * 44 + 54;
        let y = viewport.height.saturating_sub(TASKBAR_HEIGHT + h + 6) as i32;
        Rect::new(8, y.max(8), w, h)
    }

    fn shortcut_rects(&self, workspace: Rect) -> Vec<Rect> {
        let mut rects = Vec::with_capacity(self.shortcuts.len());
        let cell_w = 88u32;
        let cell_h = 84u32;
        let mut x = workspace.x + 14;
        let mut y = workspace.y + 14;
        for _ in &self.shortcuts {
            if y + (cell_h as i32) > workspace.bottom_i32() - 8 {
                y = workspace.y + 14;
                x += (cell_w as i32) + 10;
            }
            rects.push(Rect::new(x, y, cell_w, cell_h));
            y += (cell_h as i32) + 10;
        }
        rects
    }

    fn taskbar_window_buttons(&self, viewport: Size) -> Vec<(String, Rect)> {
        let tb = Self::taskbar_rect(viewport);
        let start_r = Self::start_button_rect(viewport);
        let mut x = start_r.right_i32() + 10;
        let max_right = tb.right_i32() - 210;
        let mut out = Vec::new();
        for w in self.wm.windows() {
            if !w.open {
                continue;
            }
            let bw = 148u32.min((max_right - x).max(0) as u32);
            if bw < 60 {
                break;
            }
            out.push((
                w.id.clone(),
                Rect::new(x, tb.y + 6, bw, tb.height.saturating_sub(12)),
            ));
            x += bw as i32 + 6;
        }
        out
    }

    fn start_menu_item_rects(&self, viewport: Size) -> Vec<Rect> {
        let menu = self.start_menu_rect(viewport);
        let mut out = Vec::with_capacity(self.shortcuts.len());
        for i in 0..self.shortcuts.len() {
            out.push(Rect::new(
                menu.x + 10,
                menu.y + 56 + (i as i32) * 44,
                menu.width.saturating_sub(20),
                40,
            ));
        }
        out
    }

    fn start_menu_footer_rects(&self, viewport: Size) -> [Rect; 3] {
        let menu = self.start_menu_rect(viewport);
        let y = menu.bottom_i32() - 40;
        let bw = (menu.width.saturating_sub(36)) / 3;
        [
            Rect::new(menu.x + 10, y, bw, 30),
            Rect::new(menu.x + 18 + bw as i32, y, bw, 30),
            Rect::new(menu.x + 26 + (bw as i32) * 2, y, bw, 30),
        ]
    }

    fn rebuild_theme(&mut self) {
        self.theme = self.settings.build_theme();
        self.theme_btn.label = match self.settings.theme_mode {
            ThemeMode::Dark => String::from("Light"),
            ThemeMode::Light => String::from("Dark"),
        };
    }

    fn invalidate_scaled_wallpaper(&mut self) {
        if let Some(k) = self.pinned_scaled_key.take() {
            self.scaled_wp_cache.unpin(&k);
        }
        self.active_oversized_scaled_wp = None;
    }

    fn toggle_theme(&mut self) {
        let wp_len = self.assets.wallpaper_entries.len();
        self.settings.theme_mode = match self.settings.theme_mode {
            ThemeMode::Dark => {
                if self.settings.wallpaper_index == 0 && wp_len > 2 {
                    self.settings.wallpaper_index = 2;
                }
                ThemeMode::Light
            }
            ThemeMode::Light => {
                if self.settings.wallpaper_index == 2 {
                    self.settings.wallpaper_index = 0;
                }
                ThemeMode::Dark
            }
        };
        let preview = if self
            .wm
            .get(WIN_SETTINGS)
            .map(|w| w.is_visible())
            .unwrap_or(false)
        {
            self.assets.get_wallpaper(self.settings.wallpaper_index)
        } else {
            None
        };
        self.settings_app
            .sync_from_settings(&self.settings, preview);
        self.rebuild_theme();
        self.invalidate_scaled_wallpaper();
    }

    fn open_app(&mut self, id: &str) {
        self.wm.focus_or_open(id);
        match id {
            WIN_SETTINGS => {
                let wp = self.assets.get_wallpaper(self.settings.wallpaper_index);
                self.settings_app.set_preview_image(wp);
            }
            WIN_IMAGE_VIEWER => {
                self.image_viewer.ensure_loaded();
            }
            WIN_DIAGNOSTICS => {
                self.diagnostics_app.refresh_os_metrics();
            }
            _ => {}
        }
    }

    fn on_window_hidden_or_closed(&mut self, id: &str) {
        match id {
            WIN_SETTINGS => self.settings_app.release_preview(),
            WIN_IMAGE_VIEWER => self.image_viewer.release_decoded_image(),
            _ => {}
        }
        self.assets.release_inactive_wallpapers();
    }

    fn open_about_modal(&mut self) {
        self.modal_purpose = ModalPurpose::About;
        self.modal.show(
            "About OxideOS",
            "OxideOS Desktop Interface\nBuilt 100% in Rust on top of the zero-dependency OxideGUI framework.\n\nFeatures: custom software 2D renderer (up to 4K), native PNG/DEFLATE decoder, RAII resource accounting, bounded LRU caches, occlusion culling, and live Resource Monitor.",
            vec![ModalButton::new("ok", "Awesome", ButtonVariant::Primary)],
        );
    }

    fn open_desktop_context_menu(&mut self, pos: Point) {
        self.context_purpose = ContextPurpose::Desktop;
        self.context_menu.show(
            pos,
            vec![
                MenuItem::action(
                    "toggle_theme",
                    if self.settings.theme_mode == ThemeMode::Dark {
                        "Switch to Light Theme"
                    } else {
                        "Switch to Dark Theme"
                    },
                ),
                MenuItem::action("cascade", "Cascade Windows"),
                MenuItem::separator(),
                MenuItem::action(WIN_WIDGET_LAB, "Open Widget Laboratory"),
                MenuItem::action(WIN_CALCULATOR, "Open Calculator"),
                MenuItem::action(WIN_TEXT_EDITOR, "Open Text Editor"),
                MenuItem::action(WIN_IMAGE_VIEWER, "Open Image Viewer"),
                MenuItem::action(WIN_SETTINGS, "Open Settings"),
                MenuItem::action(WIN_DIAGNOSTICS, "Open Resource Monitor"),
                MenuItem::separator(),
                MenuItem::action("about", "About OxideOS..."),
            ],
        );
    }

    fn request_desktop_damage(
        &self,
        control: &mut AppControl<'_>,
        old: Option<Rect>,
        new: Option<Rect>,
    ) {
        let damage = match (old, new) {
            (Some(old), Some(new)) => old.union(new),
            (Some(rect), None) | (None, Some(rect)) => rect,
            (None, None) => return,
        };
        // Its live render counters otherwise become stale on a partial frame.
        if self.is_window_actually_visible(
            WIN_DIAGNOSTICS,
            Self::workspace_rect(control.window_size()),
        ) {
            control.request_redraw();
        } else {
            control.request_redraw_rect(damage);
        }
    }

    fn set_shortcut_hover(
        &mut self,
        hit: Option<usize>,
        rects: &[Rect],
        control: &mut AppControl<'_>,
    ) {
        if self.hovered_shortcut != hit {
            let previous = self.hovered_shortcut.and_then(|i| rects.get(i)).copied();
            let next = hit.and_then(|i| rects.get(i)).copied();
            self.hovered_shortcut = hit;
            self.request_desktop_damage(control, previous, next);
        }
    }

    fn update_clock(&mut self, time: LocalTime) -> bool {
        let clock = if self.settings.clock_24h {
            format!("{:02}:{:02}:{:02}", time.hour, time.minute, time.second)
        } else {
            let ampm = if time.hour >= 12 { "PM" } else { "AM" };
            let h12 = match time.hour % 12 {
                0 => 12,
                h => h,
            };
            format!("{:02}:{:02}:{:02} {}", h12, time.minute, time.second, ampm)
        };
        let date = format!("{:04}-{:02}-{:02}", time.year, time.month, time.day);
        if clock != self.last_clock_text || date != self.last_date_text {
            self.last_clock_text = clock;
            self.last_date_text = date;
            true
        } else {
            false
        }
    }

    fn sync_focus_order(&mut self) {
        let ids = match self.wm.active_id() {
            Some(WIN_WIDGET_LAB) => self.widget_lab.focusable_ids(),
            Some(WIN_TEXT_EDITOR) => self.text_editor.focusable_ids(),
            Some(WIN_SETTINGS) => vec![
                self.settings_app.mode_radio.id(),
                self.settings_app.wallpaper_dropdown.id(),
                self.settings_app.scale_slider.id(),
                self.settings_app.toggle_shortcuts.id(),
                self.settings_app.toggle_shadows.id(),
                self.settings_app.check_24h.id(),
                self.settings_app.check_smooth_wp.id(),
                self.settings_app.reset_button.id(),
            ],
            Some(WIN_IMAGE_VIEWER) => vec![
                self.image_viewer.preset_dropdown.id(),
                self.image_viewer.path_input.id(),
                self.image_viewer.btn_load.id(),
                self.image_viewer.zoom_slider.id(),
                self.image_viewer.check_checker.id(),
                self.image_viewer.filter_radio.id(),
            ],
            Some(WIN_DIAGNOSTICS) => vec![
                self.diagnostics_app.btn_refresh.id(),
                self.diagnostics_app.btn_trim_caches.id(),
                self.diagnostics_app.btn_reset_peaks.id(),
            ],
            _ => Vec::new(),
        };
        self.focus.set_focus_order(ids);
    }

    /// Retrieves or builds the viewport-scaled wallpaper through the bounded LRU cache.
    fn get_or_build_scaled_wallpaper(&mut self, width: u32, height: u32) -> Option<Image> {
        if width == 0 || height == 0 {
            return None;
        }
        let wp_idx = self
            .settings
            .wallpaper_index
            .min(self.assets.wallpaper_entries.len().saturating_sub(1));
        let key = ScaledWallpaperKey {
            index: wp_idx,
            width,
            height,
            smooth: self.settings.smooth_wallpaper,
        };

        if let Some(prev) = self.pinned_scaled_key {
            if prev != key {
                self.scaled_wp_cache.unpin(&prev);
            }
        }
        if let Some(img) = self.scaled_wp_cache.get(&key).cloned() {
            self.scaled_wp_cache.pin(&key);
            self.pinned_scaled_key = Some(key);
            return Some(img);
        }
        if let Some((ok, ref img)) = self.active_oversized_scaled_wp {
            if ok == key {
                return Some(img.clone());
            }
        }

        // Cache miss -> lazily decode source wallpaper (if needed) and scale cleanly.
        let src = self.assets.get_wallpaper(wp_idx)?;
        let mode = if key.smooth {
            ScaleMode::Bilinear
        } else {
            ScaleMode::Nearest
        };
        let scaled = src
            .scale_with_category(width, height, mode, ResourceCategory::ImageCache)
            .ok()?;

        // If source wallpaper is not currently shown in Settings preview, we can immediately
        // keep source unpinned/evictable if cache budget gets tight while keeping scaled copy pinned.
        let bytes = scaled.memory_bytes();
        match self.scaled_wp_cache.insert(key, scaled.clone(), bytes) {
            CacheInsertOutcome::Cached { .. } => {
                self.scaled_wp_cache.pin(&key);
                self.pinned_scaled_key = Some(key);
                self.active_oversized_scaled_wp = None;
            }
            CacheInsertOutcome::BypassedOversized | CacheInsertOutcome::BypassedAllPinned => {
                self.active_oversized_scaled_wp = Some((key, scaled.clone()));
                self.pinned_scaled_key = None;
            }
        }
        Some(scaled)
    }

    fn paint_wallpaper(&mut self, renderer: &mut Renderer<'_>, viewport: Size) {
        if let Some(wallpaper) = self.get_or_build_scaled_wallpaper(viewport.width, viewport.height)
        {
            renderer.draw_image_at(&wallpaper, Point::ZERO);
        } else {
            renderer.clear(self.theme.background);
        }
    }

    fn is_window_actually_visible(&self, id: &str, workspace: Rect) -> bool {
        let vis = self
            .wm
            .compute_visibility(workspace, self.theme.border_radius);
        self.wm
            .windows()
            .iter()
            .enumerate()
            .find(|(_, w)| w.id == id)
            .map(|(i, _)| vis.surfaces[i].state.should_render())
            .unwrap_or(false)
    }

    fn handle_modal_result(&mut self, result: &str) {
        match self.modal_purpose {
            ModalPurpose::ConfirmResetSettings => {
                if result == "reset" {
                    self.settings = DesktopSettings::default();
                    let wp = if self
                        .wm
                        .get(WIN_SETTINGS)
                        .map(|w| w.is_visible())
                        .unwrap_or(false)
                    {
                        self.assets.get_wallpaper(self.settings.wallpaper_index)
                    } else {
                        None
                    };
                    self.settings_app.sync_from_settings(&self.settings, wp);
                    self.rebuild_theme();
                    self.invalidate_scaled_wallpaper();
                }
            }
            ModalPurpose::ConfirmDiscardEditor => {
                if result == "discard" {
                    self.text_editor.clear_document();
                }
            }
            ModalPurpose::WidgetLabDemo => {
                self.widget_lab
                    .log(format!("ModalDialog closed with result '{}'", result));
            }
            ModalPurpose::About | ModalPurpose::None => {}
        }
        self.modal_purpose = ModalPurpose::None;
    }

    fn handle_context_selection(&mut self, id: &str, workspace: Rect) {
        match self.context_purpose {
            ContextPurpose::Desktop => match id {
                "toggle_theme" => self.toggle_theme(),
                "cascade" => self.wm.cascade(workspace),
                "about" => self.open_about_modal(),
                WIN_WIDGET_LAB | WIN_CALCULATOR | WIN_TEXT_EDITOR | WIN_IMAGE_VIEWER
                | WIN_SETTINGS | WIN_DIAGNOSTICS => {
                    self.open_app(id);
                }
                _ => {}
            },
            ContextPurpose::WidgetLab => {
                self.widget_lab
                    .log(format!("ContextMenu action triggered: '{}'", id));
                if id == "reset_sliders" {
                    self.widget_lab.slider_radius.set_value(12.0);
                    self.widget_lab.slider_alpha.set_value(0.78);
                    self.widget_lab.slider_blur.set_value(14.0);
                    self.widget_lab.slider_stroke.set_value(4.0);
                } else if id == "toggle_theme" {
                    self.toggle_theme();
                }
            }
        }
    }
}

impl AppHandler for OxideOsApp {
    fn on_event(&mut self, event: &Event, control: &mut AppControl<'_>) {
        let viewport = control.window_size();
        let workspace = Self::workspace_rect(viewport);

        if let Event::VisibilityChanged { visible, minimized } = *event {
            self.host_minimized = minimized || !visible;
            if self.host_minimized {
                // Release evictable caches safely when host OS window is minimized/hidden.
                self.apply_memory_pressure(MemoryPressure::Critical);
            } else {
                // Restored / exposed -> force full redraw (assets restore cleanly on demand).
                control.request_redraw();
            }
            return;
        }

        if let Event::Tick { elapsed_ms } = *event {
            self.last_elapsed_ms = elapsed_ms;
            if let Some(limit) = self.smoke_exit_ms {
                if elapsed_ms >= limit && self.rendered_frames >= 1 {
                    control.request_exit();
                    return;
                }
            }
            let clock_changed = self.update_clock(control.local_time());
            if self.host_minimized || control.is_window_minimized() {
                // Keep application clock/logic alive, but never request redraws while minimized!
                self.efficiency.frames_skipped_minimized += 1;
                return;
            }
            // Tooltip transitions can expose pixels anywhere, so keep them full-frame.
            let mut needs_full_redraw = self.tooltips.tick(elapsed_ms);
            let mut damage = clock_changed.then(|| {
                let (clock, date) = Self::clock_rects(viewport);
                clock.union(date)
            });

            // Tick this animation exactly once and only when its tab can be seen.
            if self.widget_lab.tabs.active == 0
                && self.is_window_actually_visible(WIN_WIDGET_LAB, workspace)
            {
                let progress = &mut self.widget_lab.progress_indet;
                let old_phase = progress.phase;
                progress.advance_animation(elapsed_ms);
                if progress.phase != old_phase {
                    if progress.bounds.is_empty() {
                        needs_full_redraw = true;
                    } else if let Some(bounds) = progress.bounds.intersect(workspace) {
                        damage = Some(damage.map_or(bounds, |rect| rect.union(bounds)));
                    }
                }
            }

            // Diagnostics displays live render counters, even between metric refreshes.
            let diagnostics_visible = self.is_window_actually_visible(WIN_DIAGNOSTICS, workspace);
            if diagnostics_visible && self.diagnostics_app.maybe_periodic_refresh(elapsed_ms) {
                needs_full_redraw = true;
            }

            let mut ctx = WidgetContext::new(&self.theme, &mut self.focus)
                .with_clipboard(control)
                .with_elapsed_ms(elapsed_ms);
            if let Some(w) = self.wm.get(WIN_TEXT_EDITOR) {
                if w.is_visible() && ctx.focus.is_focused(self.text_editor.editor.id()) {
                    let r = self
                        .text_editor
                        .handle_event(event, w.client_rect(), &mut ctx, true);
                    needs_full_redraw |= r.redraw;
                }
            }
            if let Some(w) = self.wm.get(WIN_WIDGET_LAB) {
                if w.is_visible() && self.wm.active_id() == Some(WIN_WIDGET_LAB) {
                    let r = self
                        .widget_lab
                        .handle_event(event, w.client_rect(), &mut ctx);
                    needs_full_redraw |= r.redraw;
                }
            }
            if needs_full_redraw || (diagnostics_visible && damage.is_some()) {
                control.request_redraw();
            } else if let Some(rect) = damage {
                control.request_redraw_rect(rect);
            } else {
                self.efficiency.frames_skipped_unchanged += 1;
            }
            return;
        }

        if let Event::Resize { size } = *event {
            let ws = Self::workspace_rect(size);
            self.wm.clamp_all(ws);
            self.invalidate_scaled_wallpaper();
            control.request_redraw();
            return;
        }

        // Update taskbar theme toggle button bounds
        let tb = Self::taskbar_rect(viewport);
        self.theme_btn
            .set_bounds(Rect::new(tb.right_i32() - 186, tb.y + 8, 56, 28));

        // 1. Modal dialog has highest priority and traps all input.
        if self.modal.open {
            let mut ctx = WidgetContext::new(&self.theme, &mut self.focus)
                .with_clipboard(control)
                .with_elapsed_ms(self.last_elapsed_ms);
            let res = self.modal.handle_event(event, &mut ctx, viewport);
            if let Some(cursor) = res.cursor {
                control.set_cursor(cursor);
            }
            if let Some(result) = self.modal.take_result() {
                self.handle_modal_result(&result);
            }
            if res.redraw || res.consumed {
                control.request_redraw();
            }
            return;
        }

        // 2. Context Menu overlay
        if self.context_menu.open {
            let res = self.context_menu.handle_event(event, &self.theme, viewport);
            if let Some(cursor) = res.cursor {
                control.set_cursor(cursor);
            }
            if let Some(selected) = self.context_menu.take_selected() {
                self.handle_context_selection(&selected, workspace);
                control.request_redraw();
                return;
            }
            if res.consumed {
                control.request_redraw();
                return;
            }
            if res.redraw {
                control.request_redraw();
            }
        }

        // 3. Dropdown popups inside apps (overlay layer above windows)
        if self.settings_app.wallpaper_dropdown.open {
            let (res, changed) = {
                let mut ctx = WidgetContext::new(&self.theme, &mut self.focus)
                    .with_clipboard(control)
                    .with_elapsed_ms(self.last_elapsed_ms);
                self.settings_app.handle_overlay_event(
                    event,
                    &mut ctx,
                    viewport,
                    &mut self.settings,
                )
            };
            if changed {
                let wp = self.assets.get_wallpaper(self.settings.wallpaper_index);
                self.settings_app.set_preview_image(wp);
                self.rebuild_theme();
                self.invalidate_scaled_wallpaper();
            }
            if res.consumed {
                control.request_redraw();
                return;
            }
            if res.redraw {
                control.request_redraw();
            }
        }
        if self.image_viewer.preset_dropdown.open {
            let res = {
                let mut ctx = WidgetContext::new(&self.theme, &mut self.focus)
                    .with_clipboard(control)
                    .with_elapsed_ms(self.last_elapsed_ms);
                self.image_viewer
                    .handle_overlay_event(event, &mut ctx, viewport)
            };
            if res.consumed {
                control.request_redraw();
                return;
            }
            if res.redraw {
                control.request_redraw();
            }
        }
        if self.widget_lab.dropdown.open {
            let res = {
                let mut ctx = WidgetContext::new(&self.theme, &mut self.focus)
                    .with_clipboard(control)
                    .with_elapsed_ms(self.last_elapsed_ms);
                self.widget_lab
                    .handle_overlay_event(event, &mut ctx, viewport)
            };
            if res.consumed {
                control.request_redraw();
                return;
            }
            if res.redraw {
                control.request_redraw();
            }
        }

        // 4. Start Menu overlay
        if self.start_menu_open {
            let menu_r = self.start_menu_rect(viewport);
            let item_rects = self.start_menu_item_rects(viewport);
            let footer_rects = self.start_menu_footer_rects(viewport);
            match *event {
                Event::MouseMove { pos, .. } => {
                    if menu_r.contains_point(pos) {
                        let hit = item_rects.iter().position(|r| r.contains_point(pos));
                        if hit != self.hovered_start_item {
                            self.hovered_start_item = hit;
                            control.request_redraw();
                        }
                        control.set_cursor(
                            if hit.is_some() || footer_rects.iter().any(|r| r.contains_point(pos)) {
                                CursorIcon::Pointer
                            } else {
                                CursorIcon::Default
                            },
                        );
                        return;
                    }
                }
                Event::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    ..
                } => {
                    if menu_r.contains_point(pos) {
                        if let Some(idx) = item_rects.iter().position(|r| r.contains_point(pos)) {
                            let app_id = self.shortcuts[idx].app_id;
                            self.open_app(app_id);
                            self.start_menu_open = false;
                            control.request_redraw();
                            return;
                        }
                        if footer_rects[0].contains_point(pos) {
                            self.wm.cascade(workspace);
                            self.start_menu_open = false;
                            control.request_redraw();
                            return;
                        }
                        if footer_rects[1].contains_point(pos) {
                            self.start_menu_open = false;
                            self.open_about_modal();
                            control.request_redraw();
                            return;
                        }
                        if footer_rects[2].contains_point(pos) {
                            control.request_exit();
                            return;
                        }
                        return;
                    } else if !Self::start_button_rect(viewport).contains_point(pos) {
                        self.start_menu_open = false;
                        control.request_redraw();
                    }
                }
                Event::KeyDown {
                    key: KeyCode::Escape,
                    ..
                } => {
                    self.start_menu_open = false;
                    control.request_redraw();
                    return;
                }
                _ => {}
            }
        }

        // 5. Taskbar interactions
        let start_btn = Self::start_button_rect(viewport);
        let task_btns = self.taskbar_window_buttons(viewport);
        let mut hovered_tip: Option<TooltipRequest> = None;
        let mut cursor_hint = CursorIcon::Default;
        let mut redraw = false;

        {
            let mut ctx = WidgetContext::new(&self.theme, &mut self.focus)
                .with_clipboard(control)
                .with_elapsed_ms(self.last_elapsed_ms);
            let res = self.theme_btn.handle_event(event, &mut ctx);
            if let Some(c) = res.cursor {
                cursor_hint = c;
            }
            if ctx.hovered_tooltip.is_some() {
                hovered_tip = ctx.hovered_tooltip;
            }
            redraw |= res.redraw;
            if self.theme_btn.take_clicked() {
                self.toggle_theme();
                control.request_redraw();
                return;
            }
        }

        match *event {
            Event::MouseMove { pos, .. } => {
                let s_hov = start_btn.contains_point(pos);
                if s_hov != self.start_btn_hovered {
                    self.start_btn_hovered = s_hov;
                    self.request_desktop_damage(control, Some(start_btn), None);
                }
                if s_hov {
                    cursor_hint = CursorIcon::Pointer;
                    hovered_tip = Some(TooltipRequest {
                        widget_id: WidgetId::from_raw(900_001),
                        anchor: pos,
                        text: String::from("Open OxideOS Start Menu"),
                    });
                }
                let t_hov = task_btns.iter().position(|(_, r)| r.contains_point(pos));
                if t_hov != self.hovered_task_btn {
                    let previous = self
                        .hovered_task_btn
                        .and_then(|i| task_btns.get(i))
                        .map(|(_, r)| *r);
                    let next = t_hov.and_then(|i| task_btns.get(i)).map(|(_, r)| *r);
                    self.hovered_task_btn = t_hov;
                    self.request_desktop_damage(control, previous, next);
                }
                if t_hov.is_some() {
                    cursor_hint = CursorIcon::Pointer;
                }
            }
            Event::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } if tb.contains_point(pos) => {
                if start_btn.contains_point(pos) {
                    self.start_menu_open = !self.start_menu_open;
                    self.hovered_start_item = None;
                    control.request_redraw();
                    return;
                }
                for (win_id, r) in &task_btns {
                    if r.contains_point(pos) {
                        self.wm.toggle_from_taskbar(win_id);
                        let now_vis = self.wm.get(win_id).map(|w| w.is_visible()).unwrap_or(false);
                        if now_vis {
                            self.open_app(win_id);
                        } else {
                            self.on_window_hidden_or_closed(win_id);
                        }
                        self.start_menu_open = false;
                        control.request_redraw();
                        return;
                    }
                }
                return;
            }
            _ => {}
        }

        // 6. Global Tab focus navigation inside active window (skip if TextArea consumes Tab)
        let text_area_focused = self.focus.is_focused(self.text_editor.editor.id())
            && self.wm.active_id() == Some(WIN_TEXT_EDITOR);
        if !text_area_focused {
            self.sync_focus_order();
            if self.focus.handle_tab_event(event) {
                if self.wm.active_id() == Some(WIN_WIDGET_LAB) {
                    self.widget_lab.log(format!(
                        "Tab navigation -> focused widget {:?}",
                        self.focus.focused()
                    ));
                }
                control.request_redraw();
                return;
            }
        }

        // 7. Internal Windows (active drag/resize first, then hit-test front-to-back)
        if let Some(interacting_id) = self.wm.interacting_id() {
            let can_clip_geometry = matches!(event, Event::MouseMove { .. })
                && !self.start_menu_open
                && !self.context_menu.open
                && !self.tooltips.is_visible()
                && !self.settings_app.wallpaper_dropdown.open
                && !self.image_viewer.preset_dropdown.open
                && !self.widget_lab.dropdown.open;
            let before = can_clip_geometry.then(|| {
                self.wm
                    .compute_visibility(workspace, self.theme.border_radius)
            });
            let active = self.wm.active_id() == Some(interacting_id.as_str());
            if let Some(w) = self.wm.get_mut(&interacting_id) {
                let old_rect = w.rect;
                let old_paint = w.paint_bounds(&self.theme, active);
                let (res, action) = w.handle_chrome_event(event, workspace);
                let new_paint = w.paint_bounds(&self.theme, active);
                let geometry_changed = w.rect != old_rect;
                if let Some(c) = res.cursor {
                    control.set_cursor(c);
                }
                if let (WindowAction::Moved | WindowAction::Resized, Some(before)) =
                    (action, before)
                {
                    if !geometry_changed {
                        return;
                    }
                    let after = self
                        .wm
                        .compute_visibility(workspace, self.theme.border_radius);
                    // A change in the clipping of another window may also change its shadow.
                    let other_clip_changed = self
                        .wm
                        .windows()
                        .iter()
                        .zip(before.surfaces.iter().zip(&after.surfaces))
                        .any(|(window, (old, new))| {
                            window.id != interacting_id && old.state != new.state
                        });
                    if before.background_occluded != after.background_occluded || other_clip_changed
                    {
                        control.request_redraw();
                    } else if let Some(damage) = old_paint.union(new_paint).intersect(workspace) {
                        self.request_desktop_damage(control, Some(damage), None);
                    }
                } else if res.redraw || res.consumed {
                    control.request_redraw();
                }
                return;
            }
        }

        let target_window: Option<String> = match *event {
            Event::MouseDown { pos, .. }
            | Event::MouseWheel { pos, .. }
            | Event::MouseMove { pos, .. } => {
                if workspace.contains_point(pos) {
                    self.wm.hit_test(pos)
                } else {
                    None
                }
            }
            _ => self.wm.active_id().map(String::from),
        };

        if let Some(win_id) = target_window {
            if matches!(event, Event::MouseMove { .. }) && self.hovered_shortcut.is_some() {
                let rects = self.shortcut_rects(workspace);
                self.set_shortcut_hover(None, &rects, control);
            }
            let is_mouse_down = matches!(event, Event::MouseDown { .. });
            if is_mouse_down {
                self.selected_shortcut = None;
                self.wm.focus_or_open(&win_id);
                redraw = true;
            }

            let mut chrome_consumed = false;
            let mut chrome_action = WindowAction::None;
            let mut client_rect = Rect::ZERO;
            if let Some(w) = self.wm.get_mut(&win_id) {
                let (res, act) = w.handle_chrome_event(event, workspace);
                if let Some(c) = res.cursor {
                    cursor_hint = c;
                }
                redraw |= res.redraw || act != WindowAction::None;
                chrome_consumed = res.consumed;
                chrome_action = act;
                client_rect = w.client_rect();
            }

            if matches!(
                chrome_action,
                WindowAction::Closed | WindowAction::Minimized
            ) {
                self.on_window_hidden_or_closed(&win_id);
            }

            if !chrome_consumed && !client_rect.is_empty() {
                let is_active = self.wm.active_id() == Some(win_id.as_str());
                let wp_count = self.assets.wallpaper_entries.len();
                let mut settings_changed = false;
                let mut app_res = EventOutcome::IGNORED;
                {
                    let mut ctx = WidgetContext::new(&self.theme, &mut self.focus)
                        .with_clipboard(control)
                        .with_elapsed_ms(self.last_elapsed_ms);

                    match win_id.as_str() {
                        WIN_CALCULATOR => {
                            app_res = self.calculator.handle_event(
                                event,
                                client_rect,
                                &mut ctx,
                                is_active,
                            );
                        }
                        WIN_SETTINGS => {
                            let (res, ch) = self.settings_app.handle_event(
                                event,
                                client_rect,
                                &mut ctx,
                                &mut self.settings,
                                wp_count,
                            );
                            app_res = res;
                            settings_changed = ch;
                        }
                        WIN_TEXT_EDITOR => {
                            app_res = self.text_editor.handle_event(
                                event,
                                client_rect,
                                &mut ctx,
                                is_active,
                            );
                        }
                        WIN_IMAGE_VIEWER => {
                            app_res = self.image_viewer.handle_event(event, client_rect, &mut ctx);
                        }
                        WIN_WIDGET_LAB => {
                            app_res = self.widget_lab.handle_event(event, client_rect, &mut ctx);
                        }
                        WIN_DIAGNOSTICS => {
                            app_res =
                                self.diagnostics_app
                                    .handle_event(event, client_rect, &mut ctx);
                        }
                        _ => {}
                    }
                    if ctx.hovered_tooltip.is_some() {
                        hovered_tip = ctx.hovered_tooltip;
                    }
                }
                if let Some(c) = app_res.cursor {
                    cursor_hint = c;
                }
                redraw |= app_res.redraw || app_res.consumed;

                if settings_changed {
                    let wp = self.assets.get_wallpaper(self.settings.wallpaper_index);
                    self.settings_app.set_preview_image(wp);
                    self.rebuild_theme();
                    self.invalidate_scaled_wallpaper();
                    redraw = true;
                }
                if self.diagnostics_app.request_trim {
                    self.diagnostics_app.request_trim = false;
                    let n = self.apply_memory_pressure(MemoryPressure::High);
                    self.diagnostics_app.refresh_os_metrics();
                    self.diagnostics_app.last_status = format!(
                        "Memory pressure High applied: evicted {} cache item(s), full fidelity preserved.",
                        n
                    );
                    redraw = true;
                }
                if self.diagnostics_app.request_reset_peaks {
                    self.diagnostics_app.request_reset_peaks = false;
                    ResourceRegistry::global().reset_peaks();
                    self.assets.reset_cache_peaks();
                    self.scaled_wp_cache.reset_peaks();
                    self.diagnostics_app.refresh_os_metrics();
                    self.diagnostics_app.last_status =
                        String::from("Reset framework & cache peak watermarks.");
                    redraw = true;
                }
                if self.settings_app.request_reset_modal {
                    self.settings_app.request_reset_modal = false;
                    self.modal_purpose = ModalPurpose::ConfirmResetSettings;
                    self.modal.show(
                        "Reset Settings?",
                        "Restore theme polarity, accent color, wallpaper, scaling, and appearance options back to OxideOS defaults?",
                        vec![
                            ModalButton::new("cancel", "Cancel", ButtonVariant::Secondary),
                            ModalButton::new("reset", "Reset", ButtonVariant::Danger),
                        ],
                    );
                    redraw = true;
                }
                if self.text_editor.request_discard_modal {
                    self.text_editor.request_discard_modal = false;
                    self.modal_purpose = ModalPurpose::ConfirmDiscardEditor;
                    self.modal.show(
                        "Discard Unsaved Changes?",
                        "The current document has unsaved edits. Creating a new document will clear the buffer.",
                        vec![
                            ModalButton::new("cancel", "Keep Editing", ButtonVariant::Secondary),
                            ModalButton::new("discard", "Discard", ButtonVariant::Danger),
                        ],
                    );
                    redraw = true;
                }
                if self.widget_lab.request_demo_modal {
                    self.widget_lab.request_demo_modal = false;
                    self.modal_purpose = ModalPurpose::WidgetLabDemo;
                    self.modal.show(
                        "Widget Lab Modal Dialog",
                        "This modal blocks input to all underlying windows and widgets until dismissed. Press Escape, Enter, or click a button below.",
                        vec![
                            ModalButton::new("cancel", "Cancel", ButtonVariant::Secondary),
                            ModalButton::new("confirm", "Confirm", ButtonVariant::Primary),
                        ],
                    );
                    redraw = true;
                }
                if let Some(ctx_pos) = self.widget_lab.request_demo_context.take() {
                    self.context_purpose = ContextPurpose::WidgetLab;
                    self.context_menu.show(
                        ctx_pos,
                        vec![
                            MenuItem::action("inspect", "Inspect Widget Tree")
                                .with_shortcut("F12")
                                .with_checked(true),
                            MenuItem::action("reset_sliders", "Reset Lab Sliders"),
                            MenuItem::separator(),
                            MenuItem::action("toggle_theme", "Toggle Light / Dark Theme"),
                            MenuItem::action("disabled_item", "Disabled Action")
                                .with_enabled(false),
                        ],
                    );
                    redraw = true;
                }
            }

            if matches!(event, Event::MouseMove { .. }) {
                if self
                    .tooltips
                    .update_hover(hovered_tip, self.last_elapsed_ms)
                {
                    redraw = true;
                }
            } else if matches!(event, Event::MouseDown { .. }) {
                self.tooltips.hide();
            }
            control.set_cursor(cursor_hint);
            if redraw {
                control.request_redraw();
            }
            return;
        }

        // 8. Desktop background & shortcuts interactions
        let shortcut_rects = self.shortcut_rects(workspace);
        match *event {
            Event::MouseMove { pos, .. } => {
                if self.settings.show_desktop_icons {
                    let hit = shortcut_rects.iter().position(|r| r.contains_point(pos));
                    self.set_shortcut_hover(hit, &shortcut_rects, control);
                    if let Some(idx) = hit {
                        cursor_hint = CursorIcon::Pointer;
                        hovered_tip = Some(TooltipRequest {
                            widget_id: WidgetId::from_raw(910_000 + idx as u64),
                            anchor: pos,
                            text: format!("Double-click to open {}", self.shortcuts[idx].label),
                        });
                    }
                }
                if self
                    .tooltips
                    .update_hover(hovered_tip, self.last_elapsed_ms)
                {
                    redraw = true;
                }
            }
            Event::MouseDown {
                pos,
                button: MouseButton::Left,
                clicks,
                ..
            } if workspace.contains_point(pos) => {
                self.tooltips.hide();
                if self.settings.show_desktop_icons {
                    if let Some(idx) = shortcut_rects.iter().position(|r| r.contains_point(pos)) {
                        self.selected_shortcut = Some(idx);
                        if clicks >= 2 {
                            let app_id = self.shortcuts[idx].app_id;
                            self.open_app(app_id);
                        }
                        redraw = true;
                    } else if self.selected_shortcut.is_some() {
                        self.selected_shortcut = None;
                        redraw = true;
                    }
                }
            }
            Event::MouseDown {
                pos,
                button: MouseButton::Right,
                ..
            } if workspace.contains_point(pos) => {
                self.tooltips.hide();
                self.open_desktop_context_menu(pos);
                redraw = true;
            }
            Event::KeyDown {
                key: KeyCode::Enter,
                ..
            } => {
                if let Some(idx) = self.selected_shortcut {
                    let app_id = self.shortcuts[idx].app_id;
                    self.open_app(app_id);
                    redraw = true;
                }
            }
            _ => {}
        }

        control.set_cursor(cursor_hint);
        if redraw {
            control.request_redraw();
        }
    }

    fn on_render(&mut self, renderer: &mut Renderer<'_>, control: &mut AppControl<'_>) {
        if self.host_minimized || control.is_window_minimized() {
            self.efficiency.frames_skipped_minimized += 1;
            return;
        }
        let viewport = control.window_size();
        let workspace = Self::workspace_rect(viewport);
        // A partial frame may not cover the clock. Timer events already update its state.
        if renderer.current_clip() == renderer.framebuffer().bounds() {
            self.update_clock(control.local_time());
        }
        self.rendered_frames += 1;

        // Compute conservative visibility and occlusion culling BEFORE painting anything!
        let vis = self
            .wm
            .compute_visibility(workspace, self.theme.border_radius);
        self.efficiency.frames_rendered += 1;
        self.efficiency.surfaces_rendered_total += vis.rendered_count as u64;
        self.efficiency.surfaces_skipped_hidden_total += vis.skipped_hidden as u64;
        self.efficiency.surfaces_skipped_occluded_total += vis.skipped_occluded as u64;
        self.efficiency.surfaces_partially_clipped_total += vis.partially_clipped as u64;
        self.efficiency.occluded_pixels_saved_total = self
            .efficiency
            .occluded_pixels_saved_total
            .saturating_add(vis.occluded_pixels_saved);

        // 1 & 2. Desktop Wallpaper + Shortcuts — skipped completely when fully occluded by an opaque maximized window!
        if vis.background_occluded {
            self.efficiency.background_skips_total += 1;
            // Windows cover only the workspace. Rebuild the wallpaper behind the
            // translucent taskbar rather than blending into the previous frame.
            renderer.with_clip(Self::taskbar_rect(viewport), |r| {
                self.paint_wallpaper(r, viewport)
            });
        } else {
            self.paint_wallpaper(renderer, viewport);

            if self.settings.show_desktop_icons {
                let rects = self.shortcut_rects(workspace);
                for (i, (sc, r)) in self.shortcuts.iter().zip(rects.iter()).enumerate() {
                    let selected = self.selected_shortcut == Some(i);
                    let hovered = self.hovered_shortcut == Some(i);
                    if selected {
                        renderer.fill_rounded_rect(*r, 8.0, self.theme.accent.with_alpha(95));
                        renderer.stroke_rounded_rect(*r, 8.0, self.theme.accent, 1.4);
                    } else if hovered {
                        renderer.fill_rounded_rect(*r, 8.0, Color::rgba(255, 255, 255, 36));
                    }
                    let icon_sz = 46u32;
                    let ix = r.x + ((r.width as i32 - icon_sz as i32) / 2);
                    let iy = r.y + 8;
                    renderer.draw_image(
                        &sc.icon,
                        Rect::new(ix, iy, icon_sz, icon_sz),
                        ScaleMode::Bilinear,
                    );
                    let lbl_r = Rect::new(r.x + 2, r.y + 56, r.width.saturating_sub(4), 24);
                    let txt_col = if self.settings.theme_mode == ThemeMode::Light
                        && self.settings.wallpaper_index == 2
                    {
                        Color::from_hex(0x0F172A)
                    } else {
                        Color::WHITE
                    };
                    if txt_col == Color::WHITE {
                        renderer.draw_text_in_rect(
                            lbl_r.translate(1, 1),
                            sc.label,
                            TextAlign::Center,
                            VerticalAlign::Center,
                            self.theme.font_small().with_bold(true),
                            Color::rgba(0, 0, 0, 175),
                        );
                    }
                    renderer.draw_text_in_rect(
                        lbl_r,
                        sc.label,
                        TextAlign::Center,
                        VerticalAlign::Center,
                        self.theme.font_small().with_bold(true),
                        txt_col,
                    );
                }
            }
        }

        // 3. Internal Windows (back-to-front z-order; skip hidden & fully occluded; clip partial!)
        let active_idx = self
            .wm
            .windows()
            .iter()
            .enumerate()
            .rev()
            .find(|(_, w)| w.is_visible())
            .map(|(i, _)| i);
        let wp_src_stats = self.assets.wallpaper_cache_stats();
        let wp_scaled_stats = self.scaled_wp_cache.stats();
        let eff_snapshot = self.efficiency;

        // Ensure lazily-restored windows have their preview/image ready before borrowing windows.
        if self
            .wm
            .get(WIN_SETTINGS)
            .map(|w| w.is_visible())
            .unwrap_or(false)
            && self.settings_app.wallpaper_preview.image.is_none()
        {
            let wp = self.assets.get_wallpaper(self.settings.wallpaper_index);
            self.settings_app.set_preview_image(wp);
        }
        if self
            .wm
            .get(WIN_IMAGE_VIEWER)
            .map(|w| w.is_visible())
            .unwrap_or(false)
        {
            self.image_viewer.ensure_loaded();
        }

        let theme = &self.theme;
        let focus = &self.focus;

        renderer.with_clip(workspace, |r| {
            for (idx, win) in self.wm.windows().iter().enumerate() {
                let state = &vis.surfaces[idx].state;
                if !state.should_render() {
                    continue;
                }
                let is_active = active_idx == Some(idx);
                // Safe conservative partial clipping: expand slightly for shadows only on fully visible windows;
                // for partially occluded windows, clip strictly to their visible bounding box!
                let mut draw_win = |r_win: &mut Renderer<'_>| {
                    win.render_with(r_win, theme, is_active, |body_r, client| {
                        match win.id.as_str() {
                            WIN_CALCULATOR => self.calculator.render(body_r, client, theme, focus),
                            WIN_SETTINGS => self.settings_app.render(body_r, client, theme, focus),
                            WIN_TEXT_EDITOR => {
                                self.text_editor.render(body_r, client, theme, focus)
                            }
                            WIN_IMAGE_VIEWER => {
                                self.image_viewer.render(body_r, client, theme, focus)
                            }
                            WIN_WIDGET_LAB => self.widget_lab.render(body_r, client, theme, focus),
                            WIN_DIAGNOSTICS => self.diagnostics_app.render(
                                body_r,
                                client,
                                theme,
                                focus,
                                wp_src_stats,
                                wp_scaled_stats,
                                eff_snapshot,
                            ),
                            _ => {}
                        }
                    });
                };

                if let VisibilityState::PartiallyVisible { bounding_clip, .. } = state {
                    r.with_clip(*bounding_clip, draw_win);
                } else {
                    draw_win(r);
                }
            }
        });

        // 4. Active Dropdown overlays (above windows)
        if self
            .wm
            .get(WIN_SETTINGS)
            .map(|w| w.is_visible())
            .unwrap_or(false)
        {
            self.settings_app
                .render_overlay(renderer, &self.theme, viewport);
        }
        if self
            .wm
            .get(WIN_IMAGE_VIEWER)
            .map(|w| w.is_visible())
            .unwrap_or(false)
        {
            self.image_viewer
                .render_overlay(renderer, &self.theme, viewport);
        }
        if self
            .wm
            .get(WIN_WIDGET_LAB)
            .map(|w| w.is_visible())
            .unwrap_or(false)
        {
            self.widget_lab
                .render_overlay(renderer, &self.theme, viewport);
        }

        // 5. Taskbar
        self.render_taskbar(renderer, viewport);

        // 6. Start Menu overlay
        if self.start_menu_open {
            self.render_start_menu(renderer, viewport);
        }

        // 7. Context Menu overlay
        self.context_menu.render(renderer, &self.theme, viewport);

        // 8. Modal Dialog overlay
        self.modal.render(renderer, &self.theme, viewport);

        // 9. Tooltip overlay (topmost)
        self.tooltips.render(renderer, &self.theme, viewport);
    }
}

impl OxideOsApp {
    fn render_taskbar(&mut self, renderer: &mut Renderer<'_>, viewport: Size) {
        let tb = Self::taskbar_rect(viewport);
        renderer.fill_rect(tb, self.theme.taskbar_bg);
        renderer.fill_rect(Rect::new(tb.x, tb.y, tb.width, 1), self.theme.border_strong);

        let start_r = Self::start_button_rect(viewport);
        let start_bg = if self.start_menu_open {
            self.theme.accent
        } else if self.start_btn_hovered {
            self.theme.surface_hover
        } else {
            self.theme.surface_elevated
        };
        renderer.fill_rounded_rect(start_r, 6.0, start_bg);
        renderer.draw_image(
            &self.assets.icon_oxide,
            Rect::new(start_r.x + 6, start_r.y + 4, 24, 24),
            ScaleMode::Bilinear,
        );
        let start_txt_col = if self.start_menu_open {
            self.theme.text_on_accent
        } else {
            self.theme.text_primary
        };
        renderer.draw_text_in_rect(
            Rect::new(
                start_r.x + 34,
                start_r.y,
                start_r.width.saturating_sub(38),
                start_r.height,
            ),
            "OxideOS",
            TextAlign::Left,
            VerticalAlign::Center,
            self.theme.font_bold(),
            start_txt_col,
        );

        let active_id = self.wm.active_id().map(String::from);
        let task_btns = self.taskbar_window_buttons(viewport);
        for (i, (win_id, r)) in task_btns.iter().enumerate() {
            let Some(win) = self.wm.get(win_id) else {
                continue;
            };
            let is_active = active_id.as_deref() == Some(win_id.as_str()) && !win.minimized;
            let is_hov = self.hovered_task_btn == Some(i);
            let bg = if is_active {
                self.theme.surface_elevated
            } else if is_hov {
                self.theme.surface_hover.with_alpha(180)
            } else {
                self.theme.surface.with_alpha(120)
            };
            renderer.fill_rounded_rect(*r, 6.0, bg);
            if is_active {
                renderer.fill_rect(
                    Rect::new(r.x + 12, r.bottom_i32() - 3, r.width.saturating_sub(24), 3),
                    self.theme.accent,
                );
            }
            let mut tx = r.x + 8;
            if let Some(ref ic) = win.icon {
                renderer.draw_image(ic, Rect::new(tx, r.y + 6, 20, 20), ScaleMode::Bilinear);
                tx += 26;
            }
            let lbl_col = if win.minimized {
                self.theme.text_secondary
            } else {
                self.theme.text_primary
            };
            renderer.draw_text_in_rect(
                Rect::new(tx, r.y, (r.right_i32() - tx - 6).max(0) as u32, r.height),
                &win.title,
                TextAlign::Left,
                VerticalAlign::Center,
                self.theme.font_small(),
                lbl_col,
            );
        }

        self.theme_btn
            .set_bounds(Rect::new(tb.right_i32() - 186, tb.y + 8, 56, 28));
        self.theme_btn.render(renderer, &self.theme, false);

        let (clock_r, date_r) = Self::clock_rects(viewport);
        renderer.draw_text_in_rect(
            clock_r,
            &self.last_clock_text,
            TextAlign::Right,
            VerticalAlign::Center,
            self.theme.font_small().with_bold(true).with_monospace(true),
            self.theme.text_primary,
        );
        renderer.draw_text_in_rect(
            date_r,
            &self.last_date_text,
            TextAlign::Right,
            VerticalAlign::Center,
            FontStyle::mono().with_scale(0.75),
            self.theme.text_secondary,
        );
    }

    fn render_start_menu(&self, renderer: &mut Renderer<'_>, viewport: Size) {
        let menu = self.start_menu_rect(viewport);
        if self.theme.enable_shadows {
            renderer.draw_shadow(
                menu,
                10.0,
                ShadowStyle {
                    offset_x: 0,
                    offset_y: 8,
                    blur: 24.0,
                    spread: 0.0,
                    color: Color::rgba(0, 0, 0, 150),
                    cutout_interior: true,
                },
            );
        }
        renderer.fill_rounded_rect(menu, 10.0, self.theme.surface);
        renderer.stroke_rounded_rect(menu, 10.0, self.theme.border_strong, 1.2);

        let hdr = Rect::new(menu.x, menu.y, menu.width, 48);
        renderer.with_clip(hdr, |r| {
            r.fill_rounded_rect(
                menu,
                10.0,
                LinearGradient::horizontal(self.theme.accent, self.theme.accent.darken(0.28)),
            );
        });
        renderer.draw_image(
            &self.assets.icon_oxide,
            Rect::new(hdr.x + 12, hdr.y + 8, 32, 32),
            ScaleMode::Bilinear,
        );
        renderer.draw_text(
            Point::new(hdr.x + 52, hdr.y + 7),
            "OxideOS Desktop",
            self.theme.font_bold(),
            self.theme.text_on_accent,
        );
        renderer.draw_text(
            Point::new(hdr.x + 52, hdr.y + 25),
            "Pure Rust Zero-Dependency GUI",
            FontStyle::regular().with_scale(0.78),
            self.theme.text_on_accent.with_alpha(220),
        );

        let descs = [
            "All 20+ widgets, 2D graphics & log",
            "Interactive & keyboard arithmetic",
            "Edit, select & save plain text files",
            "Decode local PNGs with alpha & zoom",
            "Themes, accents, wallpapers & scale",
            "Live OS memory, caches & occlusion",
        ];
        let rects = self.start_menu_item_rects(viewport);
        for (i, ((sc, r), desc)) in self
            .shortcuts
            .iter()
            .zip(rects.iter())
            .zip(descs.iter())
            .enumerate()
        {
            let hov = self.hovered_start_item == Some(i);
            if hov {
                renderer.fill_rounded_rect(*r, 6.0, self.theme.accent);
            }
            renderer.draw_image(
                &sc.icon,
                Rect::new(r.x + 6, r.y + 4, 32, 32),
                ScaleMode::Bilinear,
            );
            let title_col = if hov {
                self.theme.text_on_accent
            } else {
                self.theme.text_primary
            };
            let sub_col = if hov {
                self.theme.text_on_accent.with_alpha(220)
            } else {
                self.theme.text_secondary
            };
            renderer.draw_text(
                Point::new(r.x + 46, r.y + 3),
                sc.label,
                self.theme.font_bold(),
                title_col,
            );
            renderer.draw_text(
                Point::new(r.x + 46, r.y + 21),
                desc,
                FontStyle::regular().with_scale(0.78),
                sub_col,
            );
        }

        renderer.fill_rect(
            Rect::new(
                menu.x + 10,
                menu.bottom_i32() - 48,
                menu.width.saturating_sub(20),
                1,
            ),
            self.theme.border,
        );
        let foot = self.start_menu_footer_rects(viewport);
        let labels = ["Cascade", "About", "Exit"];
        for (i, (&fr, &lbl)) in foot.iter().zip(labels.iter()).enumerate() {
            let bg = if i == 2 {
                self.theme.danger.with_alpha(210)
            } else {
                self.theme.surface_elevated
            };
            let tc = if i == 2 {
                Color::WHITE
            } else {
                self.theme.text_primary
            };
            renderer.fill_rounded_rect(fr, 5.0, bg);
            renderer.draw_text_in_rect(
                fr,
                lbl,
                TextAlign::Center,
                VerticalAlign::Center,
                self.theme.font_small().with_bold(true),
                tc,
            );
        }
    }
}

#[cfg(test)]
mod damage_tests {
    use super::*;
    use std::time::{Duration, Instant};

    struct TrackedDesktop {
        app: OxideOsApp,
        last_clip: Rect,
    }

    impl AppHandler for TrackedDesktop {
        fn on_event(&mut self, event: &Event, control: &mut AppControl<'_>) {
            self.app.on_event(event, control);
        }

        fn on_render(&mut self, renderer: &mut Renderer<'_>, control: &mut AppControl<'_>) {
            self.last_clip = renderer.current_clip();
            self.app.on_render(renderer, control);
        }
    }

    fn desktop(size: Size, show_progress: bool) -> (HeadlessBackend, TrackedDesktop) {
        let assets = OxideAssets::load_or_create().expect("load demo assets");
        let mut app = OxideOsApp::new(assets, None, false);
        app.wm.get_mut(WIN_WIDGET_LAB).unwrap().open = show_progress;
        let mut app = TrackedDesktop {
            app,
            last_clip: Rect::ZERO,
        };
        let mut backend = HeadlessBackend::new(size.width, size.height).unwrap();
        backend.services.fixed_time = Some(LocalTime {
            year: 2026,
            month: 12,
            day: 2,
            hour: 23,
            minute: 59,
            second: 59,
        });
        assert!(backend.render_if_dirty(&mut app));
        (backend, app)
    }

    fn compare_damage(size: Size, show_progress: bool) {
        let (mut partial, mut app) = desktop(size, show_progress);
        let (mut full, mut reference) = desktop(size, show_progress);
        let before = partial.framebuffer.as_argb_slice().to_vec();
        let event = Event::Tick { elapsed_ms: 400 };
        let expected = if show_progress {
            app.app.widget_lab.progress_indet.bounds
        } else {
            for backend in [&mut partial, &mut full] {
                let time = backend.services.fixed_time.as_mut().unwrap();
                (time.day, time.hour, time.minute, time.second) = (3, 0, 0, 0);
            }
            let (clock, date) = OxideOsApp::clock_rects(size);
            clock.union(date)
        };
        assert!(!expected.is_empty());
        // Push the same event through both backends, but force the reference to redraw all pixels.
        full.dirty = true;
        partial.dispatch(&mut app, &event);
        full.dispatch(&mut reference, &event);
        assert!(partial.render_if_dirty(&mut app));
        assert!(full.render_if_dirty(&mut reference));
        assert_eq!(app.last_clip, expected);
        assert_eq!(reference.last_clip, full.framebuffer.bounds());
        let after = partial.framebuffer.as_argb_slice();
        assert_ne!(before, after);
        assert!(
            after == full.framebuffer.as_argb_slice(),
            "partial frame diverged from full frame"
        );
        for (i, (&a, &b)) in before.iter().zip(after).enumerate() {
            if a != b {
                let pt = Point::new(
                    (i as u32 % size.width) as i32,
                    (i as u32 / size.width) as i32,
                );
                assert!(
                    expected.contains_point(pt),
                    "pixel changed outside the requested damage: {pt:?}"
                );
            }
        }
        partial.dispatch(&mut app, &event);
        assert!(
            !partial.render_if_dirty(&mut app),
            "unchanged timer must not repaint"
        );
    }

    #[test]
    fn clock_and_progress_damage_match_full_redraws() {
        for show_progress in [false, true] {
            compare_damage(Size::new(1280, 760), show_progress);
        }
    }

    #[test]
    fn hover_damage_recomposes_old_and_new_targets_and_erases_tooltips() {
        let size = Size::new(1280, 760);
        let (mut partial, mut app) = desktop(size, true);
        let (mut full, mut reference) = desktop(size, true);
        let shortcuts = app.app.shortcut_rects(OxideOsApp::workspace_rect(size));
        let start = OxideOsApp::start_button_rect(size);
        let task = app.app.taskbar_window_buttons(size)[0].1;
        let center = |r: Rect| Point::new(r.x + (r.width / 2) as i32, r.y + (r.height / 2) as i32);
        let frame = |event: Event,
                     expected: Rect,
                     partial: &mut HeadlessBackend,
                     app: &mut TrackedDesktop,
                     full: &mut HeadlessBackend,
                     reference: &mut TrackedDesktop| {
            full.dirty = true;
            partial.dispatch(app, &event);
            full.dispatch(reference, &event);
            assert!(partial.render_if_dirty(app));
            assert!(full.render_if_dirty(reference));
            assert_eq!(app.last_clip, expected);
            assert!(
                partial.framebuffer.as_argb_slice() == full.framebuffer.as_argb_slice(),
                "partial hover diverged after {event:?}"
            );
        };
        let move_to = |r| Event::MouseMove {
            pos: center(r),
            modifiers: Modifiers::default(),
        };

        for (target, damage) in [
            (shortcuts[0], shortcuts[0]),
            (shortcuts[1], shortcuts[0].union(shortcuts[1])),
            (start, shortcuts[1].union(start)),
            (task, start.union(task)),
            (shortcuts[0], task.union(shortcuts[0])),
        ] {
            frame(
                move_to(target),
                damage,
                &mut partial,
                &mut app,
                &mut full,
                &mut reference,
            );
        }
        let bounds = partial.framebuffer.bounds();
        frame(
            Event::Tick { elapsed_ms: 1000 },
            bounds,
            &mut partial,
            &mut app,
            &mut full,
            &mut reference,
        );
        assert!(app.app.tooltips.is_visible());
        frame(
            move_to(shortcuts[1]),
            bounds,
            &mut partial,
            &mut app,
            &mut full,
            &mut reference,
        );
        assert!(!app.app.tooltips.is_visible());
    }

    #[test]
    fn drag_damage_clears_shadows_and_falls_back_when_occlusion_changes() {
        let size = Size::new(1920, 1080);
        let workspace = OxideOsApp::workspace_rect(size);
        for overlap in [false, true] {
            let (mut partial, mut app) = desktop(size, overlap);
            let (mut full, mut reference) = desktop(size, overlap);
            let old = app.app.wm.get(WIN_CALCULATOR).unwrap().rect;
            let grip = Point::new(old.x + 65, old.y + 16);
            let down = Event::MouseDown {
                pos: grip,
                button: MouseButton::Left,
                clicks: 1,
                modifiers: Modifiers::default(),
            };
            for (backend, desktop) in [(&mut partial, &mut app), (&mut full, &mut reference)] {
                backend.dispatch(desktop, &down);
                assert!(backend.render_if_dirty(desktop));
            }
            assert_eq!(app.app.wm.interacting_id().as_deref(), Some(WIN_CALCULATOR));
            let old_paint = app
                .app
                .wm
                .get(WIN_CALCULATOR)
                .unwrap()
                .paint_bounds(&app.app.theme, true);
            assert_ne!(old, old_paint, "test must exercise shadow cleanup");
            let drag = Event::MouseMove {
                pos: Point::new(grip.x + if overlap { -175 } else { 190 }, grip.y + 36),
                modifiers: Modifiers::default(),
            };
            full.dirty = true;
            partial.dispatch(&mut app, &drag);
            full.dispatch(&mut reference, &drag);
            assert!(partial.render_if_dirty(&mut app));
            assert!(full.render_if_dirty(&mut reference));
            let new_paint = app
                .app
                .wm
                .get(WIN_CALCULATOR)
                .unwrap()
                .paint_bounds(&app.app.theme, true);
            assert_ne!(old_paint, new_paint);
            let expected = if overlap {
                partial.framebuffer.bounds()
            } else {
                old_paint.union(new_paint).intersect(workspace).unwrap()
            };
            assert_eq!(app.last_clip, expected);
            assert!(
                partial.framebuffer.as_argb_slice() == full.framebuffer.as_argb_slice(),
                "drag diverged from a full redraw (overlap={overlap})"
            );
            partial.dispatch(&mut app, &drag);
            assert!(
                !partial.render_if_dirty(&mut app),
                "stationary pointer must not repaint"
            );
        }
    }

    #[test]
    fn resize_damage_preserves_anchors_and_falls_back_when_occlusion_changes() {
        let size = Size::new(1920, 1080);
        let workspace = OxideOsApp::workspace_rect(size);
        for (overlap, upper_left) in [(false, true), (true, true), (false, false)] {
            let (mut partial, mut app) = desktop(size, overlap);
            let (mut full, mut reference) = desktop(size, overlap);
            let window = app.app.wm.get(WIN_CALCULATOR).unwrap();
            let old = window.rect;
            let grip = if upper_left {
                Point::new(old.x + 1, old.y + 1)
            } else {
                Point::new(old.right_i32() - 1, old.bottom_i32() - 1)
            };
            let down = Event::MouseDown {
                pos: grip,
                button: MouseButton::Left,
                clicks: 1,
                modifiers: Modifiers::default(),
            };
            for (backend, desktop) in [(&mut partial, &mut app), (&mut full, &mut reference)] {
                backend.dispatch(desktop, &down);
                assert!(backend.render_if_dirty(desktop));
            }
            assert_eq!(app.app.wm.interacting_id().as_deref(), Some(WIN_CALCULATOR));

            // Shrink in isolation, grow over the Widget Lab in the overlap case,
            // then move back to the original size to expose the covered pixels.
            let offset = match (overlap, upper_left) {
                (true, _) => (-175, 16),
                (false, true) => (35, 16),
                (false, false) => (-35, -16),
            };
            for (dx, dy) in [offset, (0, 0)] {
                let active = app.app.wm.active_id() == Some(WIN_CALCULATOR);
                assert!(active, "grabbed calculator should stay active");
                let before = app
                    .app
                    .wm
                    .compute_visibility(workspace, app.app.theme.border_radius);
                let old_paint = app
                    .app
                    .wm
                    .get(WIN_CALCULATOR)
                    .unwrap()
                    .paint_bounds(&app.app.theme, active);
                let motion = Event::MouseMove {
                    pos: Point::new(grip.x + dx, grip.y + dy),
                    modifiers: Modifiers::default(),
                };
                full.dirty = true;
                partial.dispatch(&mut app, &motion);
                full.dispatch(&mut reference, &motion);
                assert!(partial.render_if_dirty(&mut app));
                assert!(full.render_if_dirty(&mut reference));

                let window = app.app.wm.get(WIN_CALCULATOR).unwrap();
                if upper_left {
                    assert_eq!(window.rect.x, old.x + dx);
                    assert_eq!(window.rect.y, old.y + dy);
                    assert_eq!(window.rect.right(), old.right());
                    assert_eq!(window.rect.bottom(), old.bottom());
                } else {
                    assert_eq!(window.rect.x, old.x);
                    assert_eq!(window.rect.y, old.y);
                    assert_eq!(window.rect.right_i32(), old.right_i32() + dx);
                    assert_eq!(window.rect.bottom_i32(), old.bottom_i32() + dy);
                }
                let after = app
                    .app
                    .wm
                    .compute_visibility(workspace, app.app.theme.border_radius);
                let lab = app
                    .app
                    .wm
                    .windows()
                    .iter()
                    .position(|w| w.id == WIN_WIDGET_LAB)
                    .unwrap();
                assert_eq!(
                    before.surfaces[lab].state != after.surfaces[lab].state,
                    overlap,
                    "test must exercise both stable and changing occlusion"
                );
                let new_paint = window.paint_bounds(&app.app.theme, active);
                let expected = if overlap {
                    partial.framebuffer.bounds()
                } else {
                    old_paint.union(new_paint).intersect(workspace).unwrap()
                };
                assert_eq!(app.last_clip, expected);
                assert!(
                    partial.framebuffer.as_argb_slice() == full.framebuffer.as_argb_slice(),
                    "resize diverged from a full redraw (overlap={overlap}, dx={dx})"
                );
                partial.dispatch(&mut app, &motion);
                assert!(
                    !partial.render_if_dirty(&mut app),
                    "unchanged bounds must not repaint"
                );
            }
        }
    }

    #[test]
    fn maximized_desktop_keeps_the_translucent_taskbar_reproducible() {
        let size = Size::new(1280, 760);
        let workspace = OxideOsApp::workspace_rect(size);
        let (mut partial, mut app) = desktop(size, false);
        let (mut full, mut reference) = desktop(size, false);
        for (backend, desktop) in [(&mut partial, &mut app), (&mut full, &mut reference)] {
            desktop
                .app
                .wm
                .get_mut(WIN_CALCULATOR)
                .unwrap()
                .toggle_maximize(workspace);
            assert!(
                desktop
                    .app
                    .wm
                    .compute_visibility(workspace, desktop.app.theme.border_radius)
                    .background_occluded
            );
            backend.dirty = true;
            assert!(backend.render_if_dirty(desktop));
            backend.services.fixed_time.as_mut().unwrap().second = 58;
        }
        let tick = Event::Tick { elapsed_ms: 200 };
        full.dirty = true;
        partial.dispatch(&mut app, &tick);
        full.dispatch(&mut reference, &tick);
        assert!(partial.render_if_dirty(&mut app));
        assert!(full.render_if_dirty(&mut reference));
        assert_ne!(app.last_clip, partial.framebuffer.bounds());
        assert!(
            partial.framebuffer.as_argb_slice() == full.framebuffer.as_argb_slice(),
            "clock damage changed the translucent taskbar underlay"
        );
    }

    #[test]
    #[ignore = "manual release-mode timing; depends on the host machine"]
    fn measure_timer_redraws_at_1080p_and_4k() {
        for size in [Size::new(1920, 1080), Size::new(3840, 2160)] {
            for show_progress in [false, true] {
                compare_damage(size, show_progress);
                let mut timing = [Duration::ZERO; 2];
                let mut drawn_area = 0;
                for (i, force_full) in [false, true].into_iter().enumerate() {
                    let (mut backend, mut app) = desktop(size, show_progress);
                    for frame in 1..=16 {
                        if !show_progress {
                            backend.services.fixed_time.as_mut().unwrap().second = frame as u8;
                        }
                        backend.dirty = force_full;
                        backend.dispatch(
                            &mut app,
                            &Event::Tick {
                                elapsed_ms: frame * 201,
                            },
                        );
                        let start = Instant::now();
                        assert!(backend.render_if_dirty(&mut app));
                        timing[i] += start.elapsed();
                        if !force_full {
                            drawn_area = app.last_clip.width * app.last_clip.height;
                        }
                    }
                }
                println!(
                    "{}x{} {}: clip {} / {} px; partial {:.3} ms vs full {:.3} ms per frame",
                    size.width,
                    size.height,
                    if show_progress { "progress" } else { "clock" },
                    drawn_area,
                    size.width * size.height,
                    timing[0].as_secs_f64() * 1000.0 / 16.0,
                    timing[1].as_secs_f64() * 1000.0 / 16.0,
                );
            }
        }
    }
}
