//! Comprehensive tests for input dispatch, widgets, scrollbars, keyboard focus,
//! text editing, layout calculations, internal window movement, themes, and 2,000-widget stress testing.

use oxide_gui::prelude::*;

fn click_at(pos: Point) -> [Event; 2] {
    [
        Event::MouseDown {
            pos,
            button: MouseButton::Left,
            clicks: 1,
            modifiers: Modifiers::default(),
        },
        Event::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        },
    ]
}

#[test]
fn button_interaction_states_and_disabled_behavior() {
    let theme = Theme::dark();
    let mut focus = FocusManager::new();
    let mut btn = Button::new("Save").with_bounds(Rect::new(10, 10, 100, 32));

    // Hover
    let mut ctx = WidgetContext::new(&theme, &mut focus);
    let r = btn.handle_event(
        &Event::MouseMove {
            pos: Point::new(50, 20),
            modifiers: Modifiers::default(),
        },
        &mut ctx,
    );
    assert!(btn.is_hovered());
    assert_eq!(r.cursor, Some(CursorIcon::Pointer));

    // Click inside triggers clicked once
    for ev in click_at(Point::new(50, 20)) {
        btn.handle_event(&ev, &mut ctx);
    }
    assert!(btn.take_clicked());
    assert!(!btn.take_clicked());
    assert!(ctx.is_focused(btn.id()));

    // Keyboard Space triggers click while focused
    btn.handle_event(
        &Event::KeyDown {
            key: KeyCode::Space,
            modifiers: Modifiers::default(),
            repeat: false,
        },
        &mut ctx,
    );
    assert!(btn.take_clicked());

    // Disabled button ignores clicks
    btn.enabled = false;
    for ev in click_at(Point::new(50, 20)) {
        btn.handle_event(&ev, &mut ctx);
    }
    assert!(!btn.take_clicked());
}

#[test]
fn checkbox_toggle_radio_slider_dropdown_and_modal() {
    let theme = Theme::dark();
    let mut focus = FocusManager::new();
    let mut ctx = WidgetContext::new(&theme, &mut focus);

    // Checkbox
    let mut cb = Checkbox::new("Accept", false);
    cb.set_bounds(Rect::new(0, 0, 140, 24));
    for ev in click_at(Point::new(10, 12)) {
        cb.handle_event(&ev, &mut ctx);
    }
    assert_eq!(cb.take_changed(), Some(true));
    assert!(cb.checked);

    // ToggleButton
    let mut tg = ToggleButton::new("Dark", false);
    tg.set_bounds(Rect::new(0, 30, 140, 28));
    for ev in click_at(Point::new(20, 44)) {
        tg.handle_event(&ev, &mut ctx);
    }
    assert_eq!(tg.take_changed(), Some(true));
    assert!(tg.active);

    // RadioGroup
    let mut rg = RadioGroup::new(vec!["A".into(), "B".into(), "C".into()], 0);
    rg.set_bounds(Rect::new(0, 0, 150, 90));
    rg.handle_event(
        &Event::MouseDown {
            pos: Point::new(15, 70),
            button: MouseButton::Left,
            clicks: 1,
            modifiers: Modifiers::default(),
        },
        &mut ctx,
    );
    assert_eq!(rg.take_changed(), Some(2));
    assert_eq!(rg.selected, 2);

    // Horizontal & Vertical sliders
    let mut hs = Slider::horizontal(0.0, 100.0, 0.0);
    hs.set_bounds(Rect::new(0, 0, 200, 24));
    hs.handle_event(
        &Event::MouseDown {
            pos: Point::new(100, 12),
            button: MouseButton::Left,
            clicks: 1,
            modifiers: Modifiers::default(),
        },
        &mut ctx,
    );
    assert!((hs.value - 50.0).abs() < 3.0);

    let mut vs = Slider::vertical(0.0, 100.0, 0.0);
    vs.set_bounds(Rect::new(0, 0, 24, 200));
    vs.handle_event(
        &Event::MouseDown {
            pos: Point::new(12, 10),
            button: MouseButton::Left,
            clicks: 1,
            modifiers: Modifiers::default(),
        },
        &mut ctx,
    );
    assert!(vs.value > 90.0);

    // Dropdown open + select via overlay
    let mut dd = Dropdown::new(vec!["One".into(), "Two".into(), "Three".into()], 0);
    dd.set_bounds(Rect::new(10, 10, 160, 30));
    dd.handle_event(
        &Event::MouseDown {
            pos: Point::new(40, 20),
            button: MouseButton::Left,
            clicks: 1,
            modifiers: Modifiers::default(),
        },
        &mut ctx,
    );
    assert!(dd.open);
    let popup = dd.popup_rect(Size::new(600, 400));
    dd.handle_popup_event(
        &Event::MouseDown {
            pos: Point::new(popup.x + 20, popup.y + 40),
            button: MouseButton::Left,
            clicks: 1,
            modifiers: Modifiers::default(),
        },
        &mut ctx,
        Size::new(600, 400),
    );
    assert!(!dd.open);
    assert_eq!(dd.selected, 1);

    // ModalDialog consumes events and returns result on Escape
    let mut modal = ModalDialog::new();
    modal.show(
        "Confirm",
        "Proceed?",
        vec![ModalButton::new("ok", "OK", ButtonVariant::Primary)],
    );
    let mres = modal.handle_event(
        &Event::KeyDown {
            key: KeyCode::Escape,
            modifiers: Modifiers::default(),
            repeat: false,
        },
        &mut ctx,
        Size::new(800, 600),
    );
    assert!(mres.consumed);
    assert!(!modal.open);
    assert_eq!(modal.take_result().as_deref(), Some("cancel"));
}

#[test]
fn scrollbar_and_scroll_container_behavior() {
    let theme = Theme::dark();
    let mut focus = FocusManager::new();
    let mut ctx = WidgetContext::new(&theme, &mut focus);

    let mut sb = Scrollbar::vertical();
    sb.set_bounds(Rect::new(0, 0, 14, 200));
    sb.set_metrics(1000.0, 200.0);
    assert_eq!(sb.max_offset(), 800.0);

    let thumb = sb.thumb_rect();
    // Drag thumb downward by 80px
    sb.handle_event(
        &Event::MouseDown {
            pos: thumb.center(),
            button: MouseButton::Left,
            clicks: 1,
            modifiers: Modifiers::default(),
        },
        &mut ctx,
    );
    sb.handle_event(
        &Event::MouseMove {
            pos: Point::new(thumb.center().x, thumb.center().y + 80),
            modifiers: Modifiers::default(),
        },
        &mut ctx,
    );
    sb.handle_event(
        &Event::MouseUp {
            pos: Point::new(thumb.center().x, thumb.center().y + 80),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        },
        &mut ctx,
    );
    assert!(sb.offset > 350.0 && sb.offset < 450.0);

    // ScrollContainer wheel scrolling and bounds clamping
    let mut sc = ScrollContainer::new(Rect::new(0, 0, 200, 200), Size::new(600, 600));
    sc.handle_event(
        &Event::MouseWheel {
            pos: Point::new(50, 50),
            delta_x: -1.0,
            delta_y: -2.0,
            modifiers: Modifiers::default(),
        },
        &mut ctx,
    );
    assert!(sc.scroll_y() > 0.0);
    assert!(sc.scroll_x() > 0.0);
    sc.set_scroll(9999.0, 9999.0);
    assert!(sc.scroll_y() <= sc.v_bar.max_offset() + 0.01);
}

#[test]
fn keyboard_focus_and_tab_navigation() {
    let mut fm = FocusManager::new();
    let a = WidgetId::next();
    let b = WidgetId::next();
    let c = WidgetId::next();
    fm.set_focus_order(vec![a, b, c]);

    let tab = Event::KeyDown {
        key: KeyCode::Tab,
        modifiers: Modifiers::default(),
        repeat: false,
    };
    let shift_tab = Event::KeyDown {
        key: KeyCode::Tab,
        modifiers: Modifiers {
            shift: true,
            ctrl: false,
            alt: false,
        },
        repeat: false,
    };

    assert!(fm.handle_tab_event(&tab));
    assert_eq!(fm.focused(), Some(a));
    assert!(fm.handle_tab_event(&tab));
    assert_eq!(fm.focused(), Some(b));
    assert!(fm.handle_tab_event(&tab));
    assert_eq!(fm.focused(), Some(c));
    assert!(fm.handle_tab_event(&tab));
    assert_eq!(fm.focused(), Some(a)); // wraps around
    assert!(fm.handle_tab_event(&shift_tab));
    assert_eq!(fm.focused(), Some(c)); // reverse wrap
}

#[test]
fn text_input_password_and_textarea_editing() {
    let theme = Theme::dark();
    let mut focus = FocusManager::new();
    let mut clip = MemoryClipboard::default();

    let mut input = TextInput::new("Name");
    input.set_bounds(Rect::new(0, 0, 200, 32));
    focus.set_focus(Some(input.id()));

    {
        let mut ctx = WidgetContext::new(&theme, &mut focus).with_clipboard(&mut clip);
        for ch in "Hello World".chars() {
            input.handle_event(
                &Event::CharInput {
                    ch,
                    modifiers: Modifiers::default(),
                },
                &mut ctx,
            );
        }
        assert_eq!(input.text, "Hello World");

        // Select last 5 chars ("World") with Shift+Left and copy
        for _ in 0..5 {
            input.handle_event(
                &Event::KeyDown {
                    key: KeyCode::Left,
                    modifiers: Modifiers {
                        shift: true,
                        ctrl: false,
                        alt: false,
                    },
                    repeat: false,
                },
                &mut ctx,
            );
        }
        assert_eq!(input.selected_text(), Some("World"));
        input.handle_event(
            &Event::KeyDown {
                key: KeyCode::Char('c'),
                modifiers: Modifiers {
                    shift: false,
                    ctrl: true,
                    alt: false,
                },
                repeat: false,
            },
            &mut ctx,
        );
        // Replace selection by typing "Rust"
        for ch in "Rust".chars() {
            input.handle_event(
                &Event::CharInput {
                    ch,
                    modifiers: Modifiers::default(),
                },
                &mut ctx,
            );
        }
        assert_eq!(input.text, "Hello Rust");

        // Backspace removes 't'
        input.handle_event(
            &Event::KeyDown {
                key: KeyCode::Backspace,
                modifiers: Modifiers::default(),
                repeat: false,
            },
            &mut ctx,
        );
        assert_eq!(input.text, "Hello Rus");

        // Paste ("World") via Ctrl+V
        input.handle_event(
            &Event::KeyDown {
                key: KeyCode::Char('v'),
                modifiers: Modifiers {
                    shift: false,
                    ctrl: true,
                    alt: false,
                },
                repeat: false,
            },
            &mut ctx,
        );
        assert_eq!(input.text, "Hello RusWorld");
    }

    // PasswordInput prevents Ctrl+C copy while masked
    clip.text = Some(String::from("unchanged"));
    let mut pw = PasswordInput::new("Secret").with_text("topsecret");
    pw.set_bounds(Rect::new(0, 0, 220, 32));
    focus.set_focus(Some(pw.id()));
    {
        let mut ctx = WidgetContext::new(&theme, &mut focus).with_clipboard(&mut clip);
        pw.handle_event(
            &Event::KeyDown {
                key: KeyCode::Char('a'),
                modifiers: Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
                repeat: false,
            },
            &mut ctx,
        );
        pw.handle_event(
            &Event::KeyDown {
                key: KeyCode::Char('c'),
                modifiers: Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
                repeat: false,
            },
            &mut ctx,
        );
    }
    assert_eq!(clip.text.as_deref(), Some("unchanged"));

    // Multi-line TextArea
    let mut ta = TextArea::new("Line1");
    ta.set_bounds(Rect::new(0, 0, 300, 200));
    focus.set_focus(Some(ta.id()));
    {
        let mut ctx = WidgetContext::new(&theme, &mut focus).with_clipboard(&mut clip);
        ta.handle_event(
            &Event::KeyDown {
                key: KeyCode::Enter,
                modifiers: Modifiers::default(),
                repeat: false,
            },
            &mut ctx,
        );
        for ch in "Line2".chars() {
            ta.handle_event(
                &Event::CharInput {
                    ch,
                    modifiers: Modifiers::default(),
                },
                &mut ctx,
            );
        }
    }
    assert_eq!(ta.text(), "Line1\nLine2");
    assert_eq!(ta.line_count(), 2);
    assert_eq!(ta.cursor_line_col(), (2, 6));
}

#[test]
fn layout_calculations_nested_and_responsive() {
    let root = LayoutNode::Flex {
        id: 1,
        layout: FlexLayout::vertical().padding(Edges::all(10)).spacing(10),
        constraint: SizeConstraint::default(),
        children: vec![
            LayoutNode::Leaf {
                id: 2,
                constraint: SizeConstraint::default().height(40),
            },
            LayoutNode::Flex {
                id: 3,
                layout: FlexLayout::horizontal().spacing(8),
                constraint: SizeConstraint::flex(1.0),
                children: vec![
                    LayoutNode::Leaf {
                        id: 4,
                        constraint: SizeConstraint::fixed(100, 50),
                    },
                    LayoutNode::Leaf {
                        id: 5,
                        constraint: SizeConstraint::flex(1.0)
                            .min_size(50, 20)
                            .max_size(500, 500),
                    },
                    LayoutNode::Leaf {
                        id: 6,
                        constraint: SizeConstraint::flex(2.0),
                    },
                ],
            },
        ],
    };

    let solved = root.solve(Rect::new(0, 0, 500, 300));
    assert_eq!(solved[&2], Rect::new(10, 10, 480, 40));
    assert_eq!(solved[&3], Rect::new(10, 60, 480, 230));
    assert_eq!(solved[&4].width, 100);
    // Remaining horizontal width = 480 - 100 - 16(gaps) = 364; 1:2 ratio => 121 and 243
    assert!((solved[&5].width as i32 - 121).abs() <= 1);
    assert!((solved[&6].width as i32 - 243).abs() <= 1);

    // Responsive resize updates flex items proportionally
    let larger = root.solve(Rect::new(0, 0, 1000, 600));
    assert_eq!(larger[&2].width, 980);
    assert!(larger[&6].width > solved[&6].width);

    // Absolute anchoring
    let anchored =
        AbsoluteSpec::anchored_bottom_right(12, 16, 80, 30).resolve(Rect::new(0, 0, 400, 300));
    assert_eq!(anchored, Rect::new(308, 254, 80, 30));
}

#[test]
fn internal_window_movement_resizing_and_theme_switching() {
    let workspace = Rect::new(0, 0, 1280, 720);
    let mut wm = WindowManager::new();
    wm.add_window(InternalWindow::new(
        "w1",
        "Window 1",
        Rect::new(100, 100, 400, 300),
    ));
    wm.add_window(InternalWindow::new(
        "w2",
        "Window 2",
        Rect::new(160, 140, 400, 300),
    ));

    assert_eq!(wm.active_id(), Some("w2"));
    wm.focus_or_open("w1");
    assert_eq!(wm.active_id(), Some("w1"));

    // Drag w1 by (+50, +40) via titlebar
    let w1 = wm.get_mut("w1").unwrap();
    let tb_pt = Point::new(140, 115);
    w1.handle_chrome_event(
        &Event::MouseDown {
            pos: tb_pt,
            button: MouseButton::Left,
            clicks: 1,
            modifiers: Modifiers::default(),
        },
        workspace,
    );
    w1.handle_chrome_event(
        &Event::MouseMove {
            pos: Point::new(190, 155),
            modifiers: Modifiers::default(),
        },
        workspace,
    );
    w1.handle_chrome_event(
        &Event::MouseUp {
            pos: Point::new(190, 155),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        },
        workspace,
    );
    assert_eq!(w1.rect.x, 150);
    assert_eq!(w1.rect.y, 140);

    // Maximize & restore
    assert_eq!(w1.toggle_maximize(workspace), WindowAction::Maximized);
    assert_eq!(w1.rect, workspace);
    assert_eq!(w1.toggle_maximize(workspace), WindowAction::Restored);
    assert_eq!(w1.rect, Rect::new(150, 140, 400, 300));

    // Theme switching visibly changes background and surface colors
    let dark = Theme::dark();
    let light = Theme::light().with_accent(Color::ORANGE).with_scale(1.25);
    assert_ne!(dark.background, light.background);
    assert_ne!(dark.text_primary, light.text_primary);
    assert_eq!(light.accent, Color::ORANGE);
    assert!((light.font_scale - 1.25).abs() < 1e-4);
}

#[test]
fn stress_test_two_thousand_widgets_layout_dispatch_and_render() {
    let theme = Theme::dark();
    let mut focus = FocusManager::new();
    let mut fb = Framebuffer::new_filled(1920, 1080, theme.background).unwrap();

    // Create 2,000 interactive buttons laid out on a 50x40 grid!
    let count = 2_000usize;
    let rects = GridLayout::new(50)
        .padding(Edges::all(8))
        .gap(2, 2)
        .compute(Rect::new(0, 0, 1920, 1080), count);
    let mut widgets: Vec<Button> = (0..count)
        .map(|i| {
            Button::new(format!("{}", i % 100))
                .with_variant(if i % 5 == 0 {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                })
                .with_bounds(rects[i])
        })
        .collect();

    // Dispatch click to widget #1234
    let target_pt = widgets[1234].bounds.center();
    {
        let mut ctx = WidgetContext::new(&theme, &mut focus);
        for ev in click_at(target_pt) {
            for w in &mut widgets {
                if w.handle_event(&ev, &mut ctx).consumed {
                    break;
                }
            }
        }
    }
    assert!(widgets[1234].take_clicked());

    // Render all 2,000 widgets into 1080p framebuffer cleanly
    {
        let mut r = Renderer::new(&mut fb);
        for w in &widgets {
            w.render(&mut r, &theme, focus.is_focused(w.id()));
        }
    }
    // Verify pixels inside widget #1234 were actually rendered (non-background)
    assert_ne!(
        fb.get_pixel(target_pt.x, target_pt.y),
        Some(theme.background)
    );
}

#[test]
fn inverted_layout_constraints_grid_overflow_and_narrow_window_clamp_never_panic() {
    // Inverted min > max constraints must never panic inside FlexLayout::compute
    let rects = FlexLayout::horizontal().compute(
        Rect::new(0, 0, 400, 100),
        &[
            SizeConstraint::flex(1.0)
                .min_size(200, 80)
                .max_size(100, 40),
            SizeConstraint::default()
                .width(50)
                .min_size(80, 60)
                .max_size(40, 20),
        ],
    );
    assert_eq!(rects.len(), 2);
    assert!(rects[0].width >= 200);
    assert!(rects[1].width >= 80);

    // Extreme gap values must not overflow GridLayout::compute
    let grid = GridLayout::new(10)
        .gap(i32::MAX, i32::MAX)
        .compute(Rect::new(0, 0, 100, 100), 20);
    assert_eq!(grid.len(), 20);

    // Narrow window (< 80px wide) clamped inside a 100px workspace must not panic
    let mut win = InternalWindow::new("tiny", "Tiny", Rect::new(500, 500, 50, 50))
        .with_min_size(Size::new(40, 40));
    win.clamp_to_workspace(Rect::new(0, 0, 100, 100));
    assert!(win.rect.width <= 100 && win.rect.height <= 100);
}
