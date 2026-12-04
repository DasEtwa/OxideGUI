use oxide_gui::prelude::*;

fn linear(duration_ms: u64) -> MeterMotion {
    MeterMotion::Animated {
        duration_ms,
        easing: MeterEasing::Linear,
    }
}

fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.0001, "{a} != {b}");
}

#[test]
fn latest_reading_changes_immediately_and_animation_retargets_without_jumps() {
    let mut meter = Meter::new(MeterShape::Bar, 0.70);
    meter.set_motion(linear(200), 50);
    assert!(meter.set_value(0.40, 100));
    near(meter.value(), 0.40);
    near(meter.displayed_value(), 0.70);
    assert!(meter.advance_animation(200));
    near(meter.displayed_value(), 0.55);
    assert!(meter.set_value(0.90, 200));
    near(meter.displayed_value(), 0.55);
    assert!(!meter.advance_animation(150));
    assert!(meter.advance_animation(300));
    near(meter.displayed_value(), 0.725);
    assert!(!meter.set_value(0.90, 300));
    meter.advance_animation(400);
    near(meter.displayed_value(), 0.90);
    assert!(!meter.advance_animation(u64::MAX));
}

#[test]
fn easing_reduced_motion_and_invalid_samples_are_handled() {
    let mut meter = Meter::new(MeterShape::Ring, f32::NAN);
    assert_eq!(meter.value(), 0.0);
    assert!(meter.set_value(2.0, 0));
    meter.advance_animation(120);
    near(meter.displayed_value(), 0.875);
    assert!(!meter.set_value(f32::INFINITY, 120));
    assert_eq!(meter.value(), 1.0);
    assert!(meter.set_motion(MeterMotion::Instant, 120));
    assert_eq!(meter.displayed_value(), 1.0);
    assert!(meter.set_value(-4.0, 130));
    assert_eq!(meter.displayed_value(), 0.0);
    assert!(!meter.advance_animation(180));
    assert!(!meter.set_motion(linear(0), 180));
    assert!(meter.set_value(0.60, 200));
    assert_eq!(meter.displayed_value(), 0.60);
}

#[test]
fn the_label_updates_before_the_bar_moves() {
    let mut meter = Meter::new(MeterShape::Bar, 0.70);
    meter.set_bounds(Rect::new(0, 0, 100, 36));
    let theme = Theme::dark();
    let mut old = Framebuffer::new(100, 36).unwrap();
    let mut new = Framebuffer::new(100, 36).unwrap();
    meter.render(&mut Renderer::new(&mut old), &theme, false);
    assert!(meter.set_value(0.40, 50));
    meter.render(&mut Renderer::new(&mut new), &theme, false);
    assert!((0..18).any(|y| (0..100).any(|x| new.get_pixel(x, y) != old.get_pixel(x, y))));
    assert!((18..36).all(|y| (0..100).all(|x| new.get_pixel(x, y) == old.get_pixel(x, y))));
}

#[test]
fn ring_fills_clockwise_and_can_be_repainted_in_a_clip() {
    let mut ring = Meter::new(MeterShape::Ring, 0.25);
    ring.set_bounds(Rect::new(8, 8, 80, 80));
    ring.show_label = false;
    ring.fill_color = Some(Color::WHITE);
    ring.track_color = Some(Color::BLACK);
    let theme = Theme::dark();
    let bg = Color::from_hex(0x121314);
    let mut full = Framebuffer::new(100, 100).unwrap();
    let mut partial = Framebuffer::new(100, 100).unwrap();
    full.clear(bg);
    partial.clear(bg);
    ring.render(&mut Renderer::new(&mut full), &theme, false);
    assert_eq!(full.get_pixel(73, 23), Some(Color::WHITE));
    assert_eq!(full.get_pixel(73, 73), Some(Color::BLACK));
    assert_eq!(full.get_pixel(48, 48), Some(bg));
    let clip = Rect::new(65, 16, 23, 30);
    Renderer::new(&mut partial).with_clip(clip, |r| ring.render(r, &theme, false));
    for y in 0..100 {
        for x in 0..100 {
            let expected = if clip.contains_point(Point::new(x, y)) {
                full.get_pixel(x, y)
            } else {
                Some(bg)
            };
            assert_eq!(partial.get_pixel(x, y), expected);
        }
    }
}
