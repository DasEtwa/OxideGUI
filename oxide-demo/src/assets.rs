//! Asset management for OxideOS with lazy wallpaper loading, pin-aware bounded caching,
//! and O(1) `Arc`-shared transparent PNG icons to avoid redundant decoded pixel copies.

use std::fs;
use std::path::{Path, PathBuf};

use oxide_gui::prelude::*;

/// Lightweight wallpaper catalog entry (keeps only name + path in RAM until decoded on demand).
#[derive(Debug, Clone)]
pub struct WallpaperEntry {
    pub name: String,
    pub path: PathBuf,
}

/// OxideOS asset manager: decodes only lightweight UI icons eagerly and lazy-loads desktop
/// wallpapers through a bounded, pin-aware LRU cache without ever downscaling full-res PNGs.
pub struct OxideAssets {
    pub assets_dir: PathBuf,
    pub wallpaper_entries: Vec<WallpaperEntry>,
    wallpaper_cache: BoundedCache<usize, Image>,
    /// Active full-fidelity wallpaper held directly if its size exceeds the evictable cache budget
    /// (e.g., a 4K 31.64 MiB wallpaper when cache budget is 16 MiB — never silently downsampled!).
    active_oversized_wallpaper: Option<(usize, Image)>,
    pinned_wallpaper: Option<usize>,
    pub icon_oxide: Image,
    pub icon_calculator: Image,
    pub icon_settings: Image,
    pub icon_editor: Image,
    pub icon_viewer: Image,
    pub icon_widget_lab: Image,
    pub icon_diagnostics: Image,
    pub sample_alpha_path: PathBuf,
    pub welcome_txt_path: PathBuf,
}

impl OxideAssets {
    /// Ensures assets exist on disk in `oxide-demo/assets/` and loads icons eagerly while
    /// keeping wallpapers lazy-loaded on demand.
    pub fn load_or_create() -> Result<Self, String> {
        Self::load_or_create_with_budget(ResourceBudget::default())
    }

    pub fn load_or_create_with_budget(budget: ResourceBudget) -> Result<Self, String> {
        let dir = resolve_assets_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("failed to create assets dir: {}", e))?;

        let wp_aurora_p = dir.join("wallpaper_aurora.png");
        let wp_sunset_p = dir.join("wallpaper_sunset.png");
        let wp_daylight_p = dir.join("wallpaper_daylight.png");
        let ic_oxide_p = dir.join("icon_oxide.png");
        let ic_calc_p = dir.join("icon_calculator.png");
        let ic_set_p = dir.join("icon_settings.png");
        let ic_edit_p = dir.join("icon_editor.png");
        let ic_view_p = dir.join("icon_viewer.png");
        let ic_lab_p = dir.join("icon_widget_lab.png");
        let ic_diag_p = dir.join("icon_diagnostics.png");
        let alpha_p = dir.join("sample_alpha_showcase.png");
        let welcome_p = dir.join("welcome.txt");

        ensure_png(&wp_aurora_p, generate_wallpaper_aurora)?;
        ensure_png(&wp_sunset_p, generate_wallpaper_sunset)?;
        ensure_png(&wp_daylight_p, generate_wallpaper_daylight)?;
        ensure_png(&ic_oxide_p, generate_icon_oxide)?;
        ensure_png(&ic_calc_p, generate_icon_calculator)?;
        ensure_png(&ic_set_p, generate_icon_settings)?;
        ensure_png(&ic_edit_p, generate_icon_editor)?;
        ensure_png(&ic_view_p, generate_icon_viewer)?;
        ensure_png(&ic_lab_p, generate_icon_widget_lab)?;
        ensure_png(&ic_diag_p, generate_icon_diagnostics)?;
        ensure_png(&alpha_p, generate_sample_alpha_showcase)?;

        if !welcome_p.exists() {
            let sample_text = concat!(
                "Welcome to OxideOS!\n",
                "===================\n\n",
                "This desktop environment is built 100% in Rust on top of the\n",
                "zero-dependency OxideGUI software rendering framework.\n\n",
                "Try out:\n",
                "  - Typing, selecting text (Shift+Arrows or mouse drag)\n",
                "  - Copy / Cut / Paste (Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+A)\n",
                "  - Saving changes directly to disk and reopening files\n",
                "  - Opening Settings to switch Light/Dark themes & wallpapers\n",
                "  - Opening Resource Monitor to inspect live OS & framework memory!\n"
            );
            fs::write(&welcome_p, sample_text)
                .map_err(|e| format!("failed to write welcome.txt: {}", e))?;
        }

        let load = |p: &Path| -> Result<Image, String> {
            decode_png_file(p).map_err(|e| format!("PNG decode failed for {:?}: {}", p, e))
        };

        // Notice: wallpapers are NOT decoded here; only their paths are recorded!
        // Icons are small 64x64 RGBA images (~16 KiB each, ~112 KiB total) shared via Arc.
        Ok(Self {
            assets_dir: dir,
            wallpaper_entries: vec![
                WallpaperEntry {
                    name: "Aurora Night".into(),
                    path: wp_aurora_p,
                },
                WallpaperEntry {
                    name: "Ember Horizon".into(),
                    path: wp_sunset_p,
                },
                WallpaperEntry {
                    name: "Arctic Daylight".into(),
                    path: wp_daylight_p,
                },
            ],
            // Images carry their own RAII ResourceLease in ImageStorage -> no double accounting.
            wallpaper_cache: BoundedCache::new(budget.decoded_cache_max_bytes, 2),
            active_oversized_wallpaper: None,
            pinned_wallpaper: None,
            icon_oxide: load(&ic_oxide_p)?,
            icon_calculator: load(&ic_calc_p)?,
            icon_settings: load(&ic_set_p)?,
            icon_editor: load(&ic_edit_p)?,
            icon_viewer: load(&ic_view_p)?,
            icon_widget_lab: load(&ic_lab_p)?,
            icon_diagnostics: load(&ic_diag_p)?,
            sample_alpha_path: alpha_p,
            welcome_txt_path: welcome_p,
        })
    }

    /// Lazily decodes or retrieves the requested full-resolution wallpaper (`Arc`-shared).
    /// Pins the active wallpaper index and unpins the previously active one.
    pub fn get_wallpaper(&mut self, index: usize) -> Option<Image> {
        let idx = index.min(self.wallpaper_entries.len().saturating_sub(1));
        if self.wallpaper_entries.is_empty() {
            return None;
        }

        // Unpin previous active wallpaper so LRU/pressure can reclaim inactive wallpapers.
        if let Some(prev) = self.pinned_wallpaper {
            if prev != idx {
                self.wallpaper_cache.unpin(&prev);
                if let Some((oidx, _)) = self.active_oversized_wallpaper {
                    if oidx != idx {
                        self.active_oversized_wallpaper = None;
                    }
                }
            }
        }

        if let Some(img) = self.wallpaper_cache.get(&idx).cloned() {
            self.wallpaper_cache.pin(&idx);
            self.pinned_wallpaper = Some(idx);
            return Some(img);
        }

        if let Some((oidx, ref img)) = self.active_oversized_wallpaper {
            if oidx == idx {
                self.pinned_wallpaper = Some(idx);
                return Some(img.clone());
            }
        }

        // Cache miss -> decode full-resolution PNG from disk on demand.
        let path = &self.wallpaper_entries[idx].path;
        let img = decode_png_file(path).ok()?;
        let bytes = img.memory_bytes();
        match self.wallpaper_cache.insert(idx, img.clone(), bytes) {
            CacheInsertOutcome::Cached { .. } => {
                self.wallpaper_cache.pin(&idx);
                self.active_oversized_wallpaper = None;
            }
            CacheInsertOutcome::BypassedOversized | CacheInsertOutcome::BypassedAllPinned => {
                // Keep active wallpaper at full original fidelity without thrashing cache!
                self.active_oversized_wallpaper = Some((idx, img.clone()));
            }
        }
        self.pinned_wallpaper = Some(idx);
        Some(img)
    }

    /// Releases inactive decoded wallpapers under memory pressure (or all when unpinned).
    pub fn handle_pressure(&mut self, pressure: MemoryPressure) -> usize {
        if pressure == MemoryPressure::Critical {
            if let Some(prev) = self.pinned_wallpaper.take() {
                self.wallpaper_cache.unpin(&prev);
            }
            self.active_oversized_wallpaper = None;
        }
        self.wallpaper_cache.handle_pressure(pressure)
    }

    /// Releases all decoded source wallpapers (e.g., when window is minimized or wallpaper is cached).
    /// Full-resolution source is reloaded transparently from disk when next required.
    pub fn release_inactive_wallpapers(&mut self) -> usize {
        self.wallpaper_cache.clear_unpinned()
    }

    pub fn wallpaper_cache_stats(&self) -> CacheStats {
        self.wallpaper_cache.stats()
    }

    pub fn reset_cache_peaks(&mut self) {
        self.wallpaper_cache.reset_peaks();
    }

    pub fn load_sample_alpha(&self) -> Result<Image, String> {
        decode_png_file(&self.sample_alpha_path)
            .map_err(|e| format!("failed to decode sample alpha PNG: {}", e))
    }

    /// Lists all `.png` files present inside `assets_dir`.
    pub fn list_png_files(&self) -> Vec<(String, PathBuf)> {
        let mut files = Vec::new();
        if let Ok(entries) = fs::read_dir(&self.assets_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|ext| ext.eq_ignore_ascii_case("png"))
                    .unwrap_or(false)
                {
                    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                        files.push((name.to_string(), path));
                    }
                }
            }
        }
        files.sort_by(|a, b| a.0.cmp(&b.0));
        files
    }
}

fn resolve_assets_dir() -> PathBuf {
    let manifest_assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
    if manifest_assets
        .parent()
        .map(|p| p.exists())
        .unwrap_or(false)
    {
        return manifest_assets;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let sibling = parent.join("assets");
            if sibling.exists() {
                return sibling;
            }
        }
    }
    PathBuf::from("oxide-demo").join("assets")
}

fn ensure_png<F>(path: &Path, generator: F) -> Result<(), String>
where
    F: FnOnce() -> Image,
{
    if path.exists() {
        return Ok(());
    }
    let img = generator();
    let bytes = encode_png(&img);
    fs::write(path, bytes).map_err(|e| format!("failed to write {:?}: {}", path, e))
}

fn render_to_image<F>(width: u32, height: u32, draw: F) -> Image
where
    F: FnOnce(&mut Renderer<'_>),
{
    let mut fb = Framebuffer::new(width, height).expect("valid asset dimensions");
    {
        let mut r = Renderer::new(&mut fb);
        draw(&mut r);
    }
    Image::from_rgba(width, height, fb.to_rgba_bytes()).expect("valid rgba buffer")
}

// ---- Procedural Desktop Wallpapers (encoded & stored as genuine PNG files) ----

fn generate_wallpaper_aurora() -> Image {
    let w = 1280u32;
    let h = 720u32;
    Image::from_fn(w, h, |x, y| {
        let u = x as f32 / w as f32;
        let v = y as f32 / h as f32;

        let top = Color::rgb(8, 13, 30);
        let mid = Color::rgb(14, 34, 62);
        let bot = Color::rgb(11, 20, 38);
        let mut col = if v < 0.65 {
            top.lerp(mid, v / 0.65)
        } else {
            mid.lerp(bot, (v - 0.65) / 0.35)
        };

        let wave1 = 0.28 + 0.08 * (u * 5.2 + 0.4).sin() + 0.04 * (u * 11.0).cos();
        let dist1 = (v - wave1).abs();
        if dist1 < 0.22 {
            let glow = (1.0 - dist1 / 0.22).powi(2)
                * (0.55 + 0.45 * (u * std::f32::consts::PI).sin().max(0.0));
            let ribbon = Color::rgb(20, 220, 185).lerp(Color::rgb(56, 152, 248), u);
            col = ribbon.mul_alpha(glow * 0.58).blend_over(col);
        }
        let wave2 = 0.40 + 0.07 * (u * 4.0 + 2.1).cos() - 0.03 * (u * 9.0).sin();
        let dist2 = (v - wave2).abs();
        if dist2 < 0.18 {
            let glow = (1.0 - dist2 / 0.18).powi(2) * 0.42;
            let ribbon2 = Color::rgb(139, 92, 246).lerp(Color::rgb(14, 165, 233), u);
            col = ribbon2.mul_alpha(glow).blend_over(col);
        }

        if v < 0.58 {
            let hash = (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263))
                .wrapping_mul(1_274_126_177);
            if hash & 0x3FF == 0 {
                let bright = (120 + ((hash >> 10) & 0x7F)) as u8;
                col = Color::rgba(235, 245, 255, bright).blend_over(col);
            }
        }

        let m1 = 0.72 - 0.11 * (u * 4.7).sin().abs() - 0.05 * (u * 12.3 + 1.0).cos();
        let m2 = 0.81 - 0.08 * (u * 6.5 + 1.7).sin().abs() - 0.03 * (u * 17.0).sin();
        if v > m1 {
            col = Color::rgb(13, 24, 42).lerp(Color::rgb(18, 36, 60), ((v - m1) * 3.0).min(1.0));
        }
        if v > m2 {
            col = Color::rgb(8, 15, 28);
        }
        col
    })
    .expect("valid wallpaper")
}

fn generate_wallpaper_sunset() -> Image {
    let w = 1280u32;
    let h = 720u32;
    Image::from_fn(w, h, |x, y| {
        let u = x as f32 / w as f32;
        let v = y as f32 / h as f32;
        let c0 = Color::rgb(24, 14, 46);
        let c1 = Color::rgb(124, 34, 88);
        let c2 = Color::rgb(234, 108, 56);
        let mut col = if v < 0.48 {
            c0.lerp(c1, v / 0.48)
        } else {
            c1.lerp(c2, ((v - 0.48) / 0.34).min(1.0))
        };

        let sx = (u - 0.5) * (w as f32 / h as f32);
        let sy = v - 0.56;
        let dist = (sx * sx + sy * sy).sqrt();
        if dist < 0.24 {
            let sun = Color::rgb(255, 224, 118).lerp(Color::rgb(251, 113, 133), (sy + 0.24) / 0.48);
            let edge = ((0.24 - dist) * 60.0).clamp(0.0, 1.0);
            col = sun.mul_alpha(edge).blend_over(col);
        } else if dist < 0.55 {
            let halo = (1.0 - (dist - 0.24) / 0.31).powi(2) * 0.25;
            col = Color::rgb(253, 186, 116).mul_alpha(halo).blend_over(col);
        }

        let ridge1 = 0.69 - 0.08 * (u * 5.3 + 0.8).sin() - 0.04 * (u * 13.0).cos();
        let ridge2 = 0.80 - 0.06 * (u * 8.1 + 2.3).cos();
        if v > ridge1 {
            col = Color::rgb(38, 17, 48);
        }
        if v > ridge2 {
            col = Color::rgb(18, 10, 28);
        }
        col
    })
    .expect("valid wallpaper")
}

fn generate_wallpaper_daylight() -> Image {
    let w = 1280u32;
    let h = 720u32;
    Image::from_fn(w, h, |x, y| {
        let u = x as f32 / w as f32;
        let v = y as f32 / h as f32;
        let mut col = Color::rgb(214, 236, 252).lerp(Color::rgb(236, 246, 255), v);
        let w1 = 0.56 + 0.09 * (u * 3.8).sin();
        let w2 = 0.70 + 0.07 * (u * 5.1 + 1.8).cos();
        let w3 = 0.82 + 0.05 * (u * 4.4 + 3.2).sin();
        if v > w1 {
            col = Color::rgba(56, 189, 248, 85).blend_over(col);
        }
        if v > w2 {
            col = Color::rgba(14, 165, 233, 110).blend_over(col);
        }
        if v > w3 {
            col = Color::rgba(2, 132, 199, 135).blend_over(col);
        }
        col
    })
    .expect("valid wallpaper")
}

// ---- Transparent 64x64 PNG Application Icons ----

fn draw_icon_base(r: &mut Renderer<'_>, top: Color, bot: Color) {
    let card = Rect::new(4, 4, 56, 56);
    r.draw_shadow(
        card,
        14.0,
        ShadowStyle {
            offset_x: 0,
            offset_y: 2,
            blur: 4.0,
            spread: 0.0,
            color: Color::rgba(0, 0, 0, 90),
            cutout_interior: true,
        },
    );
    r.fill_rounded_rect(card, 14.0, LinearGradient::diagonal(top, bot));
    r.stroke_rounded_rect(card, 14.0, Color::rgba(255, 255, 255, 95), 1.5);
}

fn generate_icon_oxide() -> Image {
    render_to_image(64, 64, |r| {
        draw_icon_base(r, Color::from_hex(0x0EA5E9), Color::from_hex(0x1D4ED8));
        r.stroke_circle(32.0, 32.0, 16.0, Color::WHITE, 4.5);
        r.fill_circle(32.0, 32.0, 6.0, Color::from_hex(0x38BDF8));
        r.fill_circle(45.0, 21.0, 4.0, Color::from_hex(0xFACC15));
    })
}

fn generate_icon_calculator() -> Image {
    render_to_image(64, 64, |r| {
        draw_icon_base(r, Color::from_hex(0x0284C7), Color::from_hex(0x0F172A));
        r.fill_rounded_rect(Rect::new(14, 13, 36, 11), 3.0, Color::from_hex(0xBAE6FD));
        r.fill_rounded_rect(
            Rect::new(14, 28, 15, 11),
            3.0,
            Color::rgba(255, 255, 255, 220),
        );
        r.fill_rounded_rect(Rect::new(35, 28, 15, 11), 3.0, Color::from_hex(0xF59E0B));
        r.fill_rounded_rect(
            Rect::new(14, 42, 15, 11),
            3.0,
            Color::rgba(255, 255, 255, 220),
        );
        r.fill_rounded_rect(Rect::new(35, 42, 15, 11), 3.0, Color::from_hex(0x22C55E));
    })
}

fn generate_icon_settings() -> Image {
    render_to_image(64, 64, |r| {
        draw_icon_base(r, Color::from_hex(0x475569), Color::from_hex(0x1E293B));
        for i in 0..8 {
            let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
            let p0 = PointF::new(32.0 + angle.cos() * 11.0, 32.0 + angle.sin() * 11.0);
            let p1 = PointF::new(32.0 + angle.cos() * 19.0, 32.0 + angle.sin() * 19.0);
            r.draw_line(p0, p1, LineStyle::solid(Color::from_hex(0xE2E8F0), 5.5));
        }
        r.fill_circle(32.0, 32.0, 13.0, Color::from_hex(0xE2E8F0));
        r.fill_circle(32.0, 32.0, 6.2, Color::from_hex(0x0EA5E9));
    })
}

fn generate_icon_editor() -> Image {
    render_to_image(64, 64, |r| {
        draw_icon_base(r, Color::from_hex(0xF97316), Color::from_hex(0xB45309));
        r.fill_rounded_rect(Rect::new(16, 12, 32, 40), 4.0, Color::WHITE);
        r.fill_rect(Rect::new(22, 20, 20, 3), Color::from_hex(0x475569));
        r.fill_rect(Rect::new(22, 28, 20, 3), Color::from_hex(0x64748B));
        r.fill_rect(Rect::new(22, 36, 14, 3), Color::from_hex(0x0EA5E9));
        r.fill_rect(Rect::new(22, 44, 18, 3), Color::from_hex(0x94A3B8));
    })
}

fn generate_icon_viewer() -> Image {
    render_to_image(64, 64, |r| {
        draw_icon_base(r, Color::from_hex(0xA855F7), Color::from_hex(0x6D28D9));
        r.fill_rounded_rect(Rect::new(13, 15, 38, 34), 4.0, Color::from_hex(0x1E1B4B));
        r.fill_circle(24.0, 25.0, 5.0, Color::from_hex(0xFDE047));
        r.draw_line(
            PointF::new(16.0, 45.0),
            PointF::new(28.0, 31.0),
            LineStyle::solid(Color::from_hex(0x38BDF8), 4.0),
        );
        r.draw_line(
            PointF::new(28.0, 31.0),
            PointF::new(38.0, 40.0),
            LineStyle::solid(Color::from_hex(0x38BDF8), 4.0),
        );
        r.draw_line(
            PointF::new(34.0, 38.0),
            PointF::new(43.0, 27.0),
            LineStyle::solid(Color::from_hex(0x22D3EE), 4.0),
        );
        r.draw_line(
            PointF::new(43.0, 27.0),
            PointF::new(49.0, 45.0),
            LineStyle::solid(Color::from_hex(0x22D3EE), 4.0),
        );
    })
}

fn generate_icon_widget_lab() -> Image {
    render_to_image(64, 64, |r| {
        draw_icon_base(r, Color::from_hex(0x10B981), Color::from_hex(0x0D9488));
        for (i, kx) in [(20, 26.0), (32, 42.0), (44, 30.0)] {
            r.fill_rounded_rect(
                Rect::new(14, i - 2, 36, 4),
                2.0,
                Color::rgba(255, 255, 255, 160),
            );
            r.fill_circle(kx, i as f32, 5.0, Color::WHITE);
            r.stroke_circle(kx, i as f32, 5.0, Color::from_hex(0x0F766E), 1.5);
        }
    })
}

fn generate_icon_diagnostics() -> Image {
    render_to_image(64, 64, |r| {
        draw_icon_base(r, Color::from_hex(0x06B6D4), Color::from_hex(0x0F172A));
        // Pulse waveform line
        let pts = [
            PointF::new(12.0, 36.0),
            PointF::new(22.0, 36.0),
            PointF::new(28.0, 18.0),
            PointF::new(35.0, 46.0),
            PointF::new(42.0, 28.0),
            PointF::new(52.0, 28.0),
        ];
        for pair in pts.windows(2) {
            r.draw_line(
                pair[0],
                pair[1],
                LineStyle::solid(Color::from_hex(0x34D399), 3.6),
            );
        }
    })
}

fn generate_sample_alpha_showcase() -> Image {
    render_to_image(256, 256, |r| {
        r.stroke_circle(128.0, 128.0, 108.0, Color::rgba(56, 189, 248, 210), 8.0);
        r.fill_circle(102.0, 108.0, 62.0, Color::rgba(239, 68, 68, 175));
        r.fill_circle(154.0, 108.0, 62.0, Color::rgba(34, 197, 94, 175));
        r.fill_circle(128.0, 152.0, 62.0, Color::rgba(59, 130, 246, 175));
        r.fill_rounded_rect(
            Rect::new(98, 108, 60, 40),
            10.0,
            Color::rgba(15, 23, 42, 215),
        );
        r.stroke_rounded_rect(Rect::new(98, 108, 60, 40), 10.0, Color::WHITE, 2.0);
        r.draw_text_in_rect(
            Rect::new(98, 108, 60, 40),
            "PNG",
            TextAlign::Center,
            VerticalAlign::Center,
            FontStyle::bold().with_scale(1.2),
            Color::WHITE,
        );
        for py in 0..4 {
            for px in 0..4 {
                let col = if (px + py) % 2 == 0 {
                    Color::from_hex(0xFACC15)
                } else {
                    Color::from_hex(0x1E293B)
                };
                r.fill_rect(Rect::new(18 + px * 8, 18 + py * 8, 8, 8), col);
            }
        }
    })
}
