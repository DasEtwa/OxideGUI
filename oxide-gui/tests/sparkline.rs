use oxide_gui::prelude::*;

#[test]
fn history_is_bounded_and_missing_values_are_distinct_from_zero() {
    let mut graph = Sparkline::new(3);
    graph.push(Some(0.6));
    graph.push(None);
    graph.push(Some(f32::NAN));
    graph.push(Some(-4.0));
    assert_eq!(graph.samples().collect::<Vec<_>>(), [None, None, Some(0.0)]);
    graph.push(Some(2.0));
    assert_eq!(
        graph.samples().collect::<Vec<_>>(),
        [None, Some(0.0), Some(1.0)]
    );
    graph.clear();
    assert_eq!(graph.samples().len(), 0);

    let mut wide = Sparkline::new(usize::MAX);
    for _ in 0..2 * Sparkline::MAX_SAMPLES {
        wide.push(Some(0.5));
    }
    assert_eq!(wide.samples().len(), Sparkline::MAX_SAMPLES);
}

#[test]
fn history_is_right_aligned_and_does_not_draw_across_a_gap() {
    let mut graph = Sparkline::new(5);
    graph.set_bounds(Rect::new(8, 8, 84, 24));
    graph.color = Some(Color::WHITE);
    for value in [Some(0.50), None, Some(0.50)] {
        graph.push(value);
    }
    let theme = Theme::dark();
    let mut frame = Framebuffer::new(104, 40).unwrap();
    frame.clear(Color::BLACK);
    graph.render(&mut Renderer::new(&mut frame), &theme, false);
    assert_ne!(frame.get_pixel(50, 20), Some(Color::BLACK));
    assert_ne!(frame.get_pixel(90, 20), Some(Color::BLACK));
    for x in [9, 20, 30, 70] {
        assert_eq!(frame.get_pixel(x, 20), Some(Color::BLACK));
    }
}

#[test]
fn drawing_during_partial_repaint_matches_full_repaint_inside_the_clip() {
    let mut graph = Sparkline::new(4);
    graph.set_bounds(Rect::new(8, 8, 84, 24));
    graph.color = Some(Color::WHITE);
    for value in [Some(0.0), Some(1.0), Some(0.0), Some(1.0)] {
        graph.push(value);
    }
    let theme = Theme::dark();
    let mut full = Framebuffer::new(104, 40).unwrap();
    let mut partial = Framebuffer::new(104, 40).unwrap();
    let bg = Color::from_hex(0x121314);
    full.clear(bg);
    partial.clear(bg);
    graph.render(&mut Renderer::new(&mut full), &theme, false);
    let clip = Rect::new(56, 14, 21, 20);
    Renderer::new(&mut partial).with_clip(clip, |r| graph.render(r, &theme, false));
    let mut painted = false;
    for y in 0..40 {
        for x in 0..104 {
            let expected = if clip.contains_point(Point::new(x, y)) {
                let pixel = full.get_pixel(x, y);
                painted |= pixel != Some(bg);
                pixel
            } else {
                Some(bg)
            };
            assert_eq!(partial.get_pixel(x, y), expected);
        }
    }
    assert!(painted);
}
