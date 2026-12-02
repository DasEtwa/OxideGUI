//! Deterministic tests for geometry, clipping, alpha blending, 2D rendering correctness,
//! layered compositing, dirty regions, and memory allocation boundaries.

use oxide_gui::prelude::*;

#[test]
fn geometry_rect_operations_and_overflow_safety() {
    let a = Rect::new(10, 20, 100, 50);
    let b = Rect::new(60, 40, 100, 60);
    assert_eq!(a.intersect(b), Some(Rect::new(60, 40, 50, 30)));
    assert_eq!(a.union(b), Rect::new(10, 20, 150, 80));
    assert!(a.contains_point(Point::new(10, 20)));
    assert!(a.contains_point(Point::new(109, 69)));
    assert!(!a.contains_point(Point::new(110, 20)));
    assert!(!a.contains_point(Point::new(10, 70)));

    let disjoint = Rect::new(500, 500, 10, 10);
    assert_eq!(a.intersect(disjoint), None);

    // Inset larger than rect clamps safely to empty rather than underflowing.
    let shrunk = Rect::new(10, 10, 20, 20).inset(Edges::all(15));
    assert!(shrunk.is_empty());

    // Overflow-safe extreme coordinates
    let huge = Rect::new(i32::MAX - 5, i32::MAX - 5, 100, 100);
    assert_eq!(huge.right(), (i32::MAX as i64) + 95);
    assert!(huge.contains_point(Point::new(i32::MAX - 1, i32::MAX - 1)));
}

#[test]
fn memory_allocation_boundaries_4k_landscape_and_portrait() {
    // Valid 4K landscape & portrait limits
    assert!(validate_dimensions(3840, 2160).is_ok());
    assert!(validate_dimensions(2160, 3840).is_ok());
    assert!(validate_dimensions(1, 1).is_ok());

    // Zero dimensions rejected
    assert_eq!(
        validate_dimensions(0, 100),
        Err(DimensionError::ZeroDimension {
            width: 0,
            height: 100
        })
    );
    assert_eq!(
        validate_dimensions(100, 0),
        Err(DimensionError::ZeroDimension {
            width: 100,
            height: 0
        })
    );

    // Oversized dimensions rejected before allocation
    assert!(matches!(
        validate_dimensions(3841, 2160),
        Err(DimensionError::ExceedsLimit { .. })
    ));
    assert!(matches!(
        validate_dimensions(2160, 3841),
        Err(DimensionError::ExceedsLimit { .. })
    ));
    assert!(matches!(
        validate_dimensions(2161, 2161),
        Err(DimensionError::ExceedsLimit { .. })
    ));
    assert!(matches!(
        validate_dimensions(u32::MAX, u32::MAX),
        Err(DimensionError::ExceedsLimit { .. })
    ));

    // Framebuffer refuses invalid allocations & preserves existing buffer on invalid resize
    assert!(Framebuffer::new(3841, 2160).is_err());
    assert!(Framebuffer::new(0, 50).is_err());
    let mut fb = Framebuffer::new(64, 64).unwrap();
    assert!(fb.resize(4000, 4000).is_err());
    assert_eq!(fb.width(), 64);
    assert_eq!(fb.height(), 64);

    // Real 4K landscape and portrait framebuffers allocate cleanly
    let fb_4k = Framebuffer::new(3840, 2160).unwrap();
    assert_eq!(fb_4k.as_argb_slice().len(), 3840 * 2160);
    let fb_4k_portrait = Framebuffer::new(2160, 3840).unwrap();
    assert_eq!(fb_4k_portrait.as_argb_slice().len(), 2160 * 3840);
}

#[test]
fn alpha_blending_exact_porter_duff_over() {
    let dst = Color::rgb(100, 50, 200);

    // Transparent source leaves destination identical.
    assert_eq!(Color::rgba(255, 0, 0, 0).blend_over(dst), dst);

    // Opaque source replaces destination completely.
    let opaque = Color::rgb(12, 34, 56);
    assert_eq!(opaque.blend_over(dst), opaque);

    // Semi-transparent red (a=128) over opaque blue (0, 0, 255)
    let src = Color::rgba(255, 0, 0, 128);
    let blended = src.blend_over(Color::rgb(0, 0, 255));
    assert_eq!(blended.a, 255);
    assert!((blended.r as i32 - 128).abs() <= 1);
    assert_eq!(blended.g, 0);
    assert!((blended.b as i32 - 127).abs() <= 1);

    // Translucent over translucent: 50% red over 50% green -> out_a ~ 75% (191)
    let s = Color::rgba(255, 0, 0, 128);
    let d = Color::rgba(0, 255, 0, 128);
    let out = s.blend_over(d);
    assert!((out.a as i32 - 191).abs() <= 2);
    assert!(out.r > out.g); // source contributes 2x weight of dst
}

#[test]
fn deterministic_framebuffer_clipping_and_shapes() {
    let mut fb = Framebuffer::new_filled(120, 120, Color::BLACK).unwrap();
    {
        let mut r = Renderer::new(&mut fb);

        // Clipping restricts drawing strictly inside clip rectangle.
        r.push_clip(Rect::new(20, 20, 40, 40));
        r.fill_rect(Rect::new(0, 0, 120, 120), Color::RED);
        r.pop_clip();
    }
    assert_eq!(fb.get_pixel(19, 25), Some(Color::BLACK));
    assert_eq!(fb.get_pixel(20, 20), Some(Color::RED));
    assert_eq!(fb.get_pixel(59, 59), Some(Color::RED));
    assert_eq!(fb.get_pixel(60, 59), Some(Color::BLACK));
    assert_eq!(fb.get_pixel(-1, 0), None);
    assert_eq!(fb.get_pixel(120, 0), None);

    // Outlined rect & rounded rect corners
    let mut fb2 = Framebuffer::new_filled(100, 100, Color::BLACK).unwrap();
    {
        let mut r = Renderer::new(&mut fb2);
        r.fill_rounded_rect(Rect::new(10, 10, 60, 60), 16.0, Color::BLUE);
        r.stroke_rect(Rect::new(80, 10, 12, 12), Color::GREEN, 2);
    }
    // Extreme corner of rounded rect remains black; center is pure blue.
    assert_eq!(fb2.get_pixel(10, 10), Some(Color::BLACK));
    assert_eq!(fb2.get_pixel(40, 40), Some(Color::BLUE));
    // Stroked rect border is green; interior remains black.
    assert_eq!(fb2.get_pixel(80, 10), Some(Color::GREEN));
    assert_eq!(fb2.get_pixel(86, 16), Some(Color::BLACK));
}

#[test]
fn deterministic_circles_ellipses_gradients_lines_shadows_and_text() {
    let mut fb = Framebuffer::new_filled(240, 200, Color::rgb(20, 20, 20)).unwrap();
    {
        let mut r = Renderer::new(&mut fb);

        // Filled circle
        r.fill_circle(40.0, 40.0, 20.0, Color::GREEN);
        // Stroked circle
        r.stroke_circle(100.0, 40.0, 18.0, Color::YELLOW, 3.0);
        // Filled ellipse
        r.fill_ellipse(Rect::new(140, 20, 80, 40), Color::CYAN);
        // Horizontal linear gradient
        r.fill_rect(
            Rect::new(10, 80, 100, 20),
            LinearGradient::horizontal(Color::rgb(0, 0, 0), Color::rgb(255, 0, 0)),
        );
        // Dashed line
        r.draw_line(
            PointF::new(10.0, 120.0),
            PointF::new(110.0, 120.0),
            LineStyle::dashed(Color::WHITE, 2.0, 10.0, 10.0),
        );
        // Dotted line
        r.draw_line(
            PointF::new(10.0, 136.0),
            PointF::new(110.0, 136.0),
            LineStyle::dotted(Color::ORANGE, 4.0, 12.0),
        );
        // Gradient outlined thick line
        r.draw_line(
            PointF::new(10.0, 156.0),
            PointF::new(110.0, 156.0),
            LineStyle::gradient(Color::BLUE, Color::RED, 4.0).with_outline(Color::WHITE, 2.0),
        );
        // Shadow under light area
        r.fill_rect(Rect::new(130, 80, 100, 80), Color::WHITE);
        r.draw_shadow(
            Rect::new(150, 95, 50, 40),
            6.0,
            ShadowStyle {
                offset_x: 0,
                offset_y: 6,
                blur: 10.0,
                spread: 0.0,
                color: Color::rgba(0, 0, 0, 160),
                cutout_interior: true,
            },
        );
        // Text rendering
        r.draw_text(
            Point::new(10, 175),
            "OxideGUI",
            FontStyle::bold(),
            Color::WHITE,
        );
    }

    // Circle center green, outside background
    assert_eq!(fb.get_pixel(40, 40), Some(Color::GREEN));
    assert_eq!(fb.get_pixel(15, 15), Some(Color::rgb(20, 20, 20)));
    // Stroked circle center untouched, rim yellow
    assert_eq!(fb.get_pixel(100, 40), Some(Color::rgb(20, 20, 20)));
    assert_eq!(fb.get_pixel(118, 40), Some(Color::YELLOW));
    // Ellipse center cyan
    assert_eq!(fb.get_pixel(180, 40), Some(Color::CYAN));
    // Linear gradient increases monotonically in red channel
    let g_left = fb.get_pixel(12, 90).unwrap().r;
    let g_mid = fb.get_pixel(60, 90).unwrap().r;
    let g_right = fb.get_pixel(108, 90).unwrap().r;
    assert!(g_left < g_mid && g_mid < g_right);
    // Dashed line has lit pixel in first dash (x=15) and gap pixel at x=25
    assert_eq!(fb.get_pixel(15, 120), Some(Color::WHITE));
    assert_eq!(fb.get_pixel(25, 120), Some(Color::rgb(20, 20, 20)));
    // Dotted line has orange dot near x=10 and dark gap around x=18
    assert_eq!(fb.get_pixel(10, 136), Some(Color::ORANGE));
    assert_eq!(fb.get_pixel(18, 136), Some(Color::rgb(20, 20, 20)));
    // Outlined gradient line has white border above/below and blue->red core
    assert_eq!(fb.get_pixel(20, 153), Some(Color::WHITE));
    assert!(fb.get_pixel(20, 156).unwrap().b > 180);
    assert!(fb.get_pixel(100, 156).unwrap().r > 180);
    // Shadow darkened pixels directly below the box on white canvas
    let shadow_px = fb.get_pixel(175, 138).unwrap();
    assert!(shadow_px.r < 220 && shadow_px.g < 220 && shadow_px.b < 220);
    // Text drew at least some white pixels in its region
    let mut text_lit = 0usize;
    for y in 175..195 {
        for x in 10..90 {
            if fb.get_pixel(x, y) == Some(Color::WHITE) {
                text_lit += 1;
            }
        }
    }
    assert!(
        text_lit > 40,
        "expected rendered glyph pixels, got {}",
        text_lit
    );
}

#[test]
fn layered_compositing_respects_z_order_and_opacity() {
    let mut base = Framebuffer::new_filled(64, 64, Color::BLACK).unwrap();
    let mut comp = LayerCompositor::new();

    // Add higher z-index FIRST to verify sorting by z_index!
    let mut top = RenderLayer::new(64, 64, 10).unwrap();
    top.opacity = 0.5;
    Renderer::new(&mut top.buffer).fill_rect(Rect::new(10, 10, 40, 40), Color::rgb(255, 0, 0));

    let mut bottom = RenderLayer::new(64, 64, 1).unwrap();
    Renderer::new(&mut bottom.buffer).fill_rect(Rect::new(0, 0, 64, 64), Color::rgb(0, 0, 255));

    comp.add_layer(top);
    comp.add_layer(bottom);
    comp.composite_into(&mut base);

    // Outside top rect -> pure blue from z=1
    assert_eq!(base.get_pixel(2, 2), Some(Color::rgb(0, 0, 255)));
    // Inside top rect -> 50% red composited OVER blue
    let px = base.get_pixel(25, 25).unwrap();
    assert!((px.r as i32 - 128).abs() <= 2);
    assert!((px.b as i32 - 127).abs() <= 2);
}

#[test]
fn dirty_region_tracking_and_headless_skip_unchanged() {
    let mut fb = Framebuffer::new_filled(80, 60, Color::BLACK).unwrap();
    fb.clear_dirty();
    assert!(!fb.dirty_region().is_dirty());

    Renderer::new(&mut fb).fill_rect(Rect::new(10, 12, 15, 20), Color::WHITE);
    assert_eq!(fb.dirty_region().rect(), Some(Rect::new(10, 12, 15, 20)));
    fb.clear_dirty();
    assert!(!fb.dirty_region().is_dirty());

    // HeadlessBackend skips rendering when handler does not request redraw
    struct DummyApp;
    impl AppHandler for DummyApp {
        fn on_event(&mut self, event: &Event, control: &mut AppControl<'_>) {
            if matches!(event, Event::MouseDown { .. }) {
                control.request_redraw();
            }
        }
        fn on_render(&mut self, renderer: &mut Renderer<'_>, _control: &mut AppControl<'_>) {
            renderer.clear(Color::BLUE);
        }
    }

    let mut app = DummyApp;
    let mut headless = HeadlessBackend::new(64, 64).unwrap();
    assert!(headless.render_if_dirty(&mut app)); // Initial frame renders
    assert_eq!(headless.render_count, 1);
    headless.dispatch(&mut app, &Event::Tick { elapsed_ms: 100 });
    assert!(!headless.render_if_dirty(&mut app)); // Unchanged -> skipped!
    assert_eq!(headless.render_count, 1);
    headless.dispatch(
        &mut app,
        &Event::MouseDown {
            pos: Point::new(5, 5),
            button: MouseButton::Left,
            clicks: 1,
            modifiers: Modifiers::default(),
        },
    );
    assert!(headless.render_if_dirty(&mut app)); // Dirty -> rendered!
    assert_eq!(headless.render_count, 2);
}

#[test]
fn extreme_bounds_overflow_and_nan_safety() {
    // Geometry overflow guards
    assert_eq!(
        Point::new(i32::MIN, i32::MIN).distance_sq(Point::new(i32::MAX, i32::MAX)),
        i64::MAX
    );
    let max_rect = Rect::from_edges(i64::MIN, i64::MIN, i64::MAX, i64::MAX).unwrap();
    assert_eq!(max_rect.x, i32::MIN);
    assert_eq!(max_rect.width, u32::MAX);

    let edge_rect = Rect::new(i32::MAX - 5, i32::MAX - 5, 100, 100);
    assert_eq!(edge_rect.center(), Point::new(i32::MAX, i32::MAX));

    // DirtyRegion ignores zero-sized mark_all
    let mut dirty = DirtyRegion::clean();
    dirty.mark_all(0, 0);
    assert!(!dirty.is_dirty());

    // Framebuffer & Renderer survive extreme coordinates, negative radii, and NaN without panicking
    let mut fb = Framebuffer::new_filled(64, 64, Color::BLACK).unwrap();
    let layer = Framebuffer::new_filled(8, 8, Color::RED).unwrap();
    fb.composite_layer(&layer, Point::new(i32::MIN, i32::MIN), 1.0);

    let img = Image::from_rgba(4, 4, vec![255; 4 * 4 * 4]).unwrap();
    let mut r = Renderer::new(&mut fb);
    r.stroke_rect(Rect::new(0, 0, u32::MAX, u32::MAX), Color::GREEN, u32::MAX);
    r.draw_shadow(Rect::new(10, 10, 40, 40), -5.0, ShadowStyle::default());
    r.fill_rounded_rect(Rect::new(10, 10, 40, 40), f32::NAN, Color::BLUE);
    r.stroke_rounded_rect(Rect::new(10, 10, 40, 40), f32::NAN, Color::BLUE, f32::NAN);
    r.fill_circle(f32::NAN, 10.0, f32::NAN, Color::RED);
    r.stroke_circle(10.0, 10.0, 5.0, Color::RED, f32::NAN);
    r.stroke_ellipse(Rect::new(10, 10, 20, 20), Color::RED, f32::NAN);
    r.draw_line(
        PointF::new(f32::NAN, 0.0),
        PointF::new(10.0, 10.0),
        LineStyle::solid(Color::WHITE, 2.0),
    );
    r.draw_image(
        &img,
        Rect::new(i32::MIN, 0, u32::MAX, 64),
        ScaleMode::Nearest,
    );
    r.draw_image(
        &img,
        Rect::new(i32::MIN, 0, u32::MAX, 64),
        ScaleMode::Bilinear,
    );
    r.draw_checkerboard(
        Rect::new(i32::MIN, 0, u32::MAX, 64),
        u32::MAX,
        Color::WHITE,
        Color::BLACK,
    );
}

#[test]
fn partial_redraw_recomposes_only_combined_damage_and_preserves_followup() {
    struct App {
        color: Color,
        followup: bool,
        clips: Vec<Rect>,
    }
    impl AppHandler for App {
        fn on_event(&mut self, event: &Event, control: &mut AppControl<'_>) {
            if let Event::Tick { elapsed_ms } = event {
                match elapsed_ms {
                    1 => control.request_redraw_rect(Rect::new(1, 1, 2, 2)),
                    2 => control.request_redraw_rect(Rect::new(5, 1, 2, 2)),
                    3 => control.request_redraw(),
                    _ => {}
                }
            }
        }
        fn on_render(&mut self, renderer: &mut Renderer<'_>, control: &mut AppControl<'_>) {
            self.clips.push(renderer.current_clip());
            renderer.clear(self.color);
            if self.followup {
                self.followup = false;
                control.request_redraw_rect(Rect::new(8, 8, 1, 1));
            }
        }
    }
    let mut app = App {
        color: Color::BLUE,
        followup: false,
        clips: vec![],
    };
    let mut backend = HeadlessBackend::new(10, 10).unwrap();
    assert!(backend.render_if_dirty(&mut app));
    app.color = Color::WHITE;
    backend.dispatch(&mut app, &Event::Tick { elapsed_ms: 1 });
    backend.dispatch(&mut app, &Event::Tick { elapsed_ms: 2 });
    app.followup = true;
    assert!(backend.render_if_dirty(&mut app));
    assert_eq!(app.clips[1], Rect::new(1, 1, 6, 2));
    assert_eq!(backend.framebuffer.get_pixel(1, 1), Some(Color::WHITE));
    assert_eq!(backend.framebuffer.get_pixel(0, 0), Some(Color::BLUE));
    assert!(backend.render_if_dirty(&mut app));
    assert_eq!(app.clips[2], Rect::new(8, 8, 1, 1));
    assert!(!backend.render_if_dirty(&mut app));
    backend.dispatch(&mut app, &Event::Tick { elapsed_ms: 1 });
    backend.dispatch(&mut app, &Event::Tick { elapsed_ms: 3 });
    assert!(backend.render_if_dirty(&mut app));
    assert_eq!(app.clips[3], Rect::new(0, 0, 10, 10));
}
