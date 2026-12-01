//! OxideOS: Fictional desktop operating system demonstration application built exclusively
//! on top of the public `oxide-gui` API.
//!
//! Optional CLI flags:
//! - `--diagnostics`: starts with the Resource Monitor window open.
//! - `--smoke-exit-ms <ms>`: exits cleanly after rendering initial frame(s) and `<ms>` elapsed.

mod apps;
mod assets;
mod desktop;

use oxide_gui::prelude::*;

use crate::assets::OxideAssets;
use crate::desktop::OxideOsApp;

struct CliOptions {
    smoke_exit_ms: Option<u64>,
    open_diagnostics: bool,
}

fn parse_cli_options() -> CliOptions {
    let mut opts = CliOptions {
        smoke_exit_ms: None,
        open_diagnostics: false,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--smoke-exit-ms" {
            if let Some(val) = args.next() {
                if let Ok(ms) = val.parse::<u64>() {
                    opts.smoke_exit_ms = Some(ms);
                }
            }
        } else if arg == "--diagnostics" {
            opts.open_diagnostics = true;
        }
    }
    opts
}

fn main() {
    let opts = parse_cli_options();
    let assets = match OxideAssets::load_or_create() {
        Ok(a) => a,
        Err(err) => {
            eprintln!("OxideOS asset initialization error: {}", err);
            std::process::exit(1);
        }
    };

    let app = OxideOsApp::new(assets, opts.smoke_exit_ms, opts.open_diagnostics);
    let config = WindowConfig {
        title: String::from("OxideOS — OxideGUI Desktop Environment"),
        width: 1280,
        height: 760,
        min_width: 800,
        min_height: 540,
        resizable: true,
        tick_interval_ms: 200,
    };

    if let Err(err) = run_app(config, app) {
        eprintln!("OxideOS runtime error: {}", err);
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::calculator::CalculatorApp;

    #[test]
    fn calculator_arithmetic_and_error_recovery() {
        let mut calc = CalculatorApp::new();
        for k in ["1", "2", "+", "3", "4", "="] {
            calc.press_key(k);
        }
        assert_eq!(calc.display_value(), "46");

        for k in ["*", "2", "="] {
            calc.press_key(k);
        }
        assert_eq!(calc.display_value(), "92");

        for k in ["/", "0", "="] {
            calc.press_key(k);
        }
        assert_eq!(calc.display_value(), "Cannot divide by 0");

        for k in ["7", ".", "5", "-", "2", ".", "5", "="] {
            calc.press_key(k);
        }
        assert_eq!(calc.display_value(), "5");
    }

    #[test]
    fn oxide_os_headless_desktop_lazy_assets_occlusion_and_minimize() {
        let assets = OxideAssets::load_or_create().expect("assets should load from PNG files");
        // Lazy wallpaper check: zero wallpapers decoded before first render!
        assert_eq!(assets.wallpaper_cache_stats().entry_count, 0);

        let mut app = OxideOsApp::new(assets, None, true);
        let mut backend = HeadlessBackend::new(1280, 760).unwrap();
        backend.services.fixed_time = Some(LocalTime {
            year: 2026,
            month: 11,
            day: 30,
            hour: 10,
            minute: 15,
            second: 0,
        });

        assert!(backend.render_if_dirty(&mut app));
        assert_eq!(app.rendered_frames(), 1);
        assert_eq!(app.theme().mode, ThemeMode::Dark);
        let dark_pixel = backend.framebuffer.get_pixel(640, 740).unwrap();

        // Click taskbar quick theme toggle button -> flips to Light mode
        let theme_btn_pos = Point::new(1280 - 160, 760 - 22);
        backend.dispatch(
            &mut app,
            &Event::MouseDown {
                pos: theme_btn_pos,
                button: MouseButton::Left,
                clicks: 1,
                modifiers: Modifiers::default(),
            },
        );
        backend.dispatch(
            &mut app,
            &Event::MouseUp {
                pos: theme_btn_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            },
        );
        assert!(backend.render_if_dirty(&mut app));
        assert_eq!(app.theme().mode, ThemeMode::Light);
        let light_pixel = backend.framebuffer.get_pixel(640, 740).unwrap();
        assert_ne!(dark_pixel, light_pixel);

        // Minimize host window -> skips rendering and trims evictable caches
        backend.dispatch(
            &mut app,
            &Event::VisibilityChanged {
                visible: false,
                minimized: true,
            },
        );
        backend.dispatch(&mut app, &Event::Tick { elapsed_ms: 400 });
        assert!(!backend.render_if_dirty(&mut app));
        assert!(app.efficiency_stats().frames_skipped_minimized >= 1);

        // Restore host window -> repaints cleanly at full fidelity
        backend.dispatch(
            &mut app,
            &Event::VisibilityChanged {
                visible: true,
                minimized: false,
            },
        );
        assert!(backend.render_if_dirty(&mut app));

        // 6 registered apps (Widget Lab, Calculator, Text Editor, Image Viewer, Settings, Resource Monitor)
        assert_eq!(app.window_manager().windows().len(), 6);

        // Resize to 1920x1080 and portrait 720x1280 without panic
        backend.dispatch(
            &mut app,
            &Event::Resize {
                size: Size::new(1920, 1080),
            },
        );
        assert!(backend.render_if_dirty(&mut app));
        assert_eq!(backend.framebuffer.width(), 1920);

        backend.dispatch(
            &mut app,
            &Event::Resize {
                size: Size::new(720, 1280),
            },
        );
        assert!(backend.render_if_dirty(&mut app));
        assert_eq!(backend.framebuffer.height(), 1280);
    }
}
