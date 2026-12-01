//! Honest rendering, PNG decoding, and widget stress benchmark at 720p, 1080p, 1440p, and 4K.
//!
//! Run with: `cargo run --release -p oxide-gui --example benchmark`

use std::time::Instant;

use oxide_gui::prelude::*;

fn render_realistic_scene(fb: &mut Framebuffer, theme: &Theme, icon: &Image, buttons: &[Button]) {
    let w = fb.width();
    let h = fb.height();
    let mut r = Renderer::new(fb);

    // 1. Full-screen wallpaper gradient
    r.fill_rect(
        Rect::new(0, 0, w, h),
        LinearGradient::diagonal(Color::from_hex(0x0B132B), Color::from_hex(0x1C2541)),
    );

    // 2. Two shadowed internal desktop windows
    let win1 = Rect::new(48, 40, (w * 52 / 100).max(400), (h * 68 / 100).max(300));
    let win2 = Rect::new(
        (w * 58 / 100) as i32,
        72,
        (w * 36 / 100).max(280),
        (h * 58 / 100).max(260),
    );
    for win in [win1, win2] {
        r.draw_shadow(
            win,
            8.0,
            ShadowStyle {
                offset_x: 0,
                offset_y: 8,
                blur: 18.0,
                spread: 0.0,
                color: Color::rgba(0, 0, 0, 120),
                cutout_interior: true,
            },
        );
        r.fill_rounded_rect(win, 8.0, theme.surface);
        r.stroke_rounded_rect(win, 8.0, theme.border_strong, 1.2);
        r.draw_text(
            Point::new(win.x + 16, win.y + 10),
            "OxideGUI Software Render Benchmark Window",
            theme.font_bold(),
            theme.text_primary,
        );
    }

    // 3. Geometric shapes, lines, alpha overlays, and transparent PNG icons inside win1
    for i in 0..8 {
        let cx = (win1.x + 60 + i * 72) as f32;
        let cy = (win1.y + 120) as f32;
        r.fill_circle(
            cx,
            cy,
            24.0,
            Color::rgba(14 + (i as u8) * 25, 165, 233, 185),
        );
        r.draw_image(
            icon,
            Rect::new(win1.x + 36 + i * 72, win1.y + 170, 48, 48),
            ScaleMode::Bilinear,
        );
    }
    r.draw_line(
        PointF::new((win1.x + 24) as f32, (win1.y + 248) as f32),
        PointF::new((win1.right_i32() - 24) as f32, (win1.y + 248) as f32),
        LineStyle::gradient(Color::CYAN, Color::MAGENTA, 4.0).with_outline(Color::WHITE, 1.5),
    );

    // 4. Interactive widget batch inside win2
    for b in buttons {
        b.render(&mut r, theme, false);
    }

    // 5. Taskbar strip
    let tb = Rect::new(0, h.saturating_sub(44) as i32, w, 44);
    r.fill_rect(tb, theme.taskbar_bg);
    r.draw_text(
        Point::new(16, tb.y + 14),
        "OxideOS Benchmark  |  Pure Rust Software 2D Renderer",
        theme.font_bold(),
        theme.text_primary,
    );
}

fn main() {
    let theme = Theme::dark();

    // Synthesize a 64x64 transparent PNG and benchmark decode speed.
    let raw_icon = Image::from_fn(64, 64, |x, y| {
        let dx = x as f32 - 32.0;
        let dy = y as f32 - 32.0;
        if dx * dx + dy * dy <= 28.0 * 28.0 {
            Color::rgba((x * 4) as u8, (y * 4) as u8, 220, 210)
        } else {
            Color::TRANSPARENT
        }
    })
    .unwrap();
    let png_bytes = encode_png(&raw_icon);
    let t_png = Instant::now();
    let png_iters = 200u32;
    let mut decoded_icon = raw_icon;
    for _ in 0..png_iters {
        decoded_icon = decode_png(&png_bytes).unwrap();
    }
    let png_ms = t_png.elapsed().as_secs_f64() * 1000.0 / (png_iters as f64);
    println!(
        "PNG Decode (64x64 RGBA): {:.3} ms/decode ({} bytes)",
        png_ms,
        png_bytes.len()
    );

    // Benchmark full UI scene across standard display resolutions (720p -> 4K + Portrait 4K).
    let resolutions = [
        ("720p", 1280u32, 720u32, 40u32),
        ("1080p", 1920, 1080, 30),
        ("1440p", 2560, 1440, 20),
        ("4K UHD", 3840, 2160, 12),
        ("4K Portrait", 2160, 3840, 12),
    ];

    println!("\n=== Resolution Rendering Benchmarks (Release Build) ===");
    println!(
        "{:<14} {:>11} {:>10} {:>10} {:>12}",
        "Profile", "Resolution", "ms/frame", "Est. FPS", "MPix/sec"
    );

    for (name, w, h, iters) in resolutions {
        let mut fb = Framebuffer::new(w, h).unwrap();
        let win2 = Rect::new(
            (w * 58 / 100) as i32 + 16,
            116,
            (w * 36 / 100).saturating_sub(32).max(200),
            (h * 58 / 100).saturating_sub(60).max(180),
        );
        let rects = GridLayout::new(4).gap(6, 6).compute(win2, 24);
        let buttons: Vec<Button> = rects
            .into_iter()
            .enumerate()
            .map(|(i, r)| {
                Button::new(format!("Btn {}", i + 1))
                    .with_variant(if i % 4 == 0 {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Secondary
                    })
                    .with_bounds(r)
            })
            .collect();

        // Warmup frame
        render_realistic_scene(&mut fb, &theme, &decoded_icon, &buttons);

        let start = Instant::now();
        for _ in 0..iters {
            render_realistic_scene(&mut fb, &theme, &decoded_icon, &buttons);
        }
        let elapsed_s = start.elapsed().as_secs_f64();
        let ms_per_frame = (elapsed_s * 1000.0) / (iters as f64);
        let fps = (iters as f64) / elapsed_s;
        let mpix_s = ((w as f64 * h as f64) * (iters as f64)) / (elapsed_s * 1_000_000.0);

        println!(
            "{:<14} {:>4}x{:<6} {:>10.2} {:>10.1} {:>12.1}",
            name, w, h, ms_per_frame, fps, mpix_s
        );
    }

    // 2,000-widget stress render timing at 1080p
    let mut stress_fb = Framebuffer::new(1920, 1080).unwrap();
    let stress_rects = GridLayout::new(50)
        .padding(Edges::all(8))
        .gap(2, 2)
        .compute(Rect::new(0, 0, 1920, 1080), 2_000);
    let stress_btns: Vec<Button> = stress_rects
        .into_iter()
        .enumerate()
        .map(|(i, r)| Button::new(format!("{}", i % 100)).with_bounds(r))
        .collect();
    let t_stress = Instant::now();
    let stress_iters = 10u32;
    for _ in 0..stress_iters {
        let mut r = Renderer::new(&mut stress_fb);
        r.clear(theme.background);
        for b in &stress_btns {
            b.render(&mut r, &theme, false);
        }
    }
    let stress_ms = t_stress.elapsed().as_secs_f64() * 1000.0 / (stress_iters as f64);
    println!(
        "\n2,000-Widget Stress Render (1920x1080): {:.2} ms/frame ({:.1} FPS)",
        stress_ms,
        1000.0 / stress_ms
    );
}
