//! Comprehensive integration tests for OxideGUI resource accounting, bounded caches,
//! event queue coalescing & backpressure, visibility/occlusion culling, fair scheduling,
//! lifecycle cleanup, 4K PNG fidelity preservation, and pressure recovery.

use std::sync::Arc;

use oxide_gui::prelude::*;

#[test]
fn raii_resource_accounting_overflow_safety_and_arc_no_double_counting() {
    let reg = ResourceRegistry::new_shared();

    // 1. Acquire, resize up, resize down, drop -> exact zero.
    {
        let mut lease = reg.lease(ResourceCategory::WidgetState, 1024);
        assert_eq!(reg.snapshot().total_current_bytes, 1024);
        assert_eq!(
            reg.snapshot()
                .category(ResourceCategory::WidgetState)
                .live_count,
            1
        );

        lease.resize(4096);
        assert_eq!(reg.snapshot().total_current_bytes, 4096);
        assert_eq!(reg.snapshot().total_peak_bytes, 4096);

        lease.resize(512);
        assert_eq!(reg.snapshot().total_current_bytes, 512);
        assert_eq!(reg.snapshot().total_peak_bytes, 4096);
    }

    let after = reg.snapshot();
    assert_eq!(after.total_current_bytes, 0);
    assert_eq!(after.total_peak_bytes, 4096);
    let ws = after.category(ResourceCategory::WidgetState);
    assert_eq!(ws.live_count, 0);
    assert_eq!(ws.total_allocations, 1);
    assert_eq!(ws.total_deallocations, 1);

    reg.reset_peaks();
    assert_eq!(reg.snapshot().total_peak_bytes, 0);

    // 2. Overflow safety: saturating arithmetic prevents wraparound.
    {
        let _huge1 = reg.lease(ResourceCategory::Other, usize::MAX / 2);
        let _huge2 = reg.lease(ResourceCategory::Other, usize::MAX / 2);
        let snap = reg.snapshot();
        assert!(snap.total_current_bytes >= (usize::MAX / 2) as u64);
    }

    // 3. Arc-backed Image sharing: cloning must NOT double-count memory, and WeakImage must go stale cleanly.
    let img = Image::from_rgba(64, 64, vec![0xAA; 64 * 64 * 4]).unwrap();
    let expected_bytes = img.memory_bytes();
    assert!(expected_bytes >= 64 * 64 * 4);
    assert_eq!(img.strong_count(), 1);

    let weak = img.downgrade();
    assert!(weak.is_alive());
    assert!(weak.upgrade().is_some());

    let before_clones = ResourceRegistry::global()
        .snapshot()
        .category(ResourceCategory::DecodedImage)
        .current_bytes;
    let clones: Vec<Image> = (0..10).map(|_| img.clone()).collect();
    assert_eq!(img.strong_count(), 11);
    let after_clones = ResourceRegistry::global()
        .snapshot()
        .category(ResourceCategory::DecodedImage)
        .current_bytes;
    // Cloning Arc-backed Image does not allocate duplicate pixel buffers.
    assert!(after_clones <= before_clones + 1024);

    drop(clones);
    assert_eq!(img.strong_count(), 1);
    assert!(weak.is_alive());

    drop(img);
    // Stale weak handle safely fails upgrade with no use-after-free.
    assert!(!weak.is_alive());
    assert!(weak.upgrade().is_none());
}

#[test]
fn framebuffer_resize_shrinks_capacity_and_validates_limits() {
    let mut fb = Framebuffer::new(3840, 2160).expect("4K UHD framebuffer should succeed");
    let peak_alloc = fb.allocated_bytes();
    assert!(peak_alloc >= 3840 * 2160 * 4);

    // Downsizing significantly from 4K (~31.64 MiB) to 720p (~3.52 MiB) must reclaim capacity.
    fb.resize(1280, 720).expect("720p resize should succeed");
    assert_eq!(fb.width(), 1280);
    assert_eq!(fb.height(), 720);
    assert!(
        fb.allocated_bytes() < 5 * 1024 * 1024,
        "framebuffer retained excessive capacity after shrinking: {} bytes",
        fb.allocated_bytes()
    );

    // Repeated resize churn including portrait 4K and small sizes.
    let sizes = [
        (1920, 1080),
        (2160, 3840),
        (800, 600),
        (3840, 2160),
        (640, 480),
        (1280, 720),
    ];
    for &(w, h) in &sizes {
        fb.resize(w, h).expect("valid resize should succeed");
        assert_eq!((fb.width(), fb.height()), (w, h));
    }
    fb.shrink_to_fit();
    assert_eq!(fb.allocated_bytes(), 1280 * 720 * 4);

    // Reject oversized buffers cleanly without allocating.
    assert!(Framebuffer::new(3841, 2160).is_err());
    assert!(Framebuffer::new(2160, 3841).is_err());
    assert!(Framebuffer::new(0, 100).is_err());
}

#[test]
fn bounded_cache_lru_pinning_oversized_bypass_and_pressure_recovery() {
    let reg = ResourceRegistry::new_shared();
    let mut cache: BoundedCache<u32, Vec<u8>> =
        BoundedCache::new(1024, 4).with_accounting(Arc::clone(&reg), ResourceCategory::ImageCache);

    // Insert 3 items (300 B each = 900 B <= 1024 B)
    assert_eq!(
        cache.insert(1, vec![1; 300], 300),
        CacheInsertOutcome::Cached { evicted_count: 0 }
    );
    assert_eq!(
        cache.insert(2, vec![2; 300], 300),
        CacheInsertOutcome::Cached { evicted_count: 0 }
    );
    assert_eq!(
        cache.insert(3, vec![3; 300], 300),
        CacheInsertOutcome::Cached { evicted_count: 0 }
    );
    assert_eq!(cache.current_bytes(), 900);
    assert_eq!(
        reg.snapshot()
            .category(ResourceCategory::ImageCache)
            .current_bytes,
        900
    );

    // Touch key 1 so key 2 becomes LRU.
    assert!(cache.get(&1).is_some());
    assert!(cache.get(&999).is_none());

    // Inserting key 4 (300 B) exceeds 1024 B -> must evict LRU key 2!
    assert_eq!(
        cache.insert(4, vec![4; 300], 300),
        CacheInsertOutcome::Cached { evicted_count: 1 }
    );
    assert!(cache.peek(&2).is_none());
    assert!(cache.peek(&1).is_some());
    assert!(cache.peek(&3).is_some());
    assert!(cache.peek(&4).is_some());

    // Pin key 3 (the current LRU) -> next insert must skip key 3 and evict key 1 instead!
    assert!(cache.pin(&3));
    assert_eq!(
        cache.insert(5, vec![5; 300], 300),
        CacheInsertOutcome::Cached { evicted_count: 1 }
    );
    assert!(
        cache.peek(&3).is_some(),
        "pinned entry must never be evicted"
    );
    assert!(
        cache.peek(&1).is_none(),
        "oldest unpinned entry should be evicted"
    );

    // Oversized item (> max_bytes) must bypass cache without thrashing existing entries.
    let before_entries = cache.len();
    assert_eq!(
        cache.insert(99, vec![9; 2048], 2048),
        CacheInsertOutcome::BypassedOversized
    );
    assert_eq!(cache.len(), before_entries);
    assert_eq!(cache.stats().oversized_bypasses, 1);

    // Memory pressure: Moderate -> High -> Critical; pinned key 3 MUST survive Critical!
    let _ev_mod = cache.handle_pressure(MemoryPressure::Moderate);
    assert!(cache.current_bytes() <= 512 || cache.stats().pinned_entries > 0);
    let _ev_crit = cache.handle_pressure(MemoryPressure::Critical);
    assert_eq!(cache.len(), 1);
    assert!(cache.peek(&3).is_some());
    assert_eq!(cache.current_bytes(), 300);

    // Pin all remaining capacity and confirm BypassedAllPinned when no room can be freed.
    assert_eq!(
        cache.insert(6, vec![6; 700], 700),
        CacheInsertOutcome::Cached { evicted_count: 0 }
    );
    assert!(cache.pin(&6));
    assert_eq!(
        cache.insert(7, vec![7; 400], 400),
        CacheInsertOutcome::BypassedAllPinned
    );
    assert!(cache.stats().pinned_skips >= 1);

    // Unpin and recover cleanly.
    cache.unpin(&3);
    cache.unpin(&6);
    assert_eq!(cache.handle_pressure(MemoryPressure::Critical), 2);
    assert_eq!(cache.current_bytes(), 0);
    assert_eq!(
        reg.snapshot()
            .category(ResourceCategory::ImageCache)
            .current_bytes,
        0
    );

    // Recovery: cache works normally again after pressure subsides.
    assert_eq!(
        cache.insert(10, vec![10; 256], 256),
        CacheInsertOutcome::Cached { evicted_count: 0 }
    );
    assert_eq!(cache.current_bytes(), 256);
    cache.clear_all();
    assert_eq!(
        reg.snapshot()
            .category(ResourceCategory::ImageCache)
            .current_bytes,
        0
    );
}

#[test]
fn bounded_event_queue_coalescing_ordering_and_reliable_backpressure() {
    let reg = ResourceRegistry::new_shared();
    let mut q = BoundedEventQueue::with_registry(16, Arc::clone(&reg));

    // Flood replaceable high-rate events: must coalesce cleanly without overflowing.
    for i in 0..5_000i32 {
        q.push(Event::MouseMove {
            pos: Point::new(i, i / 2),
            modifiers: Modifiers::default(),
        })
        .unwrap();
    }
    for i in 0..1_000u32 {
        q.push(Event::Resize {
            size: Size::new(800 + i, 600 + i),
        })
        .unwrap();
    }
    for i in 1..=1_000u64 {
        q.push(Event::Tick { elapsed_ms: i * 16 }).unwrap();
    }
    for _ in 0..500 {
        q.push(Event::MouseWheel {
            pos: Point::new(100, 100),
            delta_x: 0.0,
            delta_y: 120.0,
            modifiers: Modifiers::default(),
        })
        .unwrap();
    }

    assert_eq!(q.len(), 4);
    let stats = q.stats();
    assert_eq!(stats.coalesced_mouse_moves, 4_999);
    assert_eq!(stats.coalesced_resizes, 999);
    assert_eq!(stats.coalesced_ticks, 999);
    assert_eq!(stats.coalesced_wheels, 499);

    let drained = q.drain_bounded(10);
    assert_eq!(drained.len(), 4);
    assert_eq!(
        drained[0],
        Event::MouseMove {
            pos: Point::new(4999, 2499),
            modifiers: Modifiers::default(),
        }
    );
    assert_eq!(
        drained[1],
        Event::Resize {
            size: Size::new(1799, 1599),
        }
    );
    assert_eq!(drained[2], Event::Tick { elapsed_ms: 16_000 });
    assert_eq!(
        drained[3],
        Event::MouseWheel {
            pos: Point::new(100, 100),
            delta_x: 0.0,
            delta_y: 500.0 * 120.0,
            modifiers: Modifiers::default(),
        }
    );

    // Ordering preservation: MouseMove after MouseDown MUST NOT coalesce into MouseMove before MouseDown.
    q.push(Event::MouseMove {
        pos: Point::new(10, 10),
        modifiers: Modifiers::default(),
    })
    .unwrap();
    q.push(Event::MouseDown {
        pos: Point::new(10, 10),
        button: MouseButton::Left,
        clicks: 1,
        modifiers: Modifiers::default(),
    })
    .unwrap();
    q.push(Event::MouseMove {
        pos: Point::new(50, 50),
        modifiers: Modifiers::default(),
    })
    .unwrap();
    assert_eq!(q.len(), 3);
    q.clear();

    // Reliable event backpressure: fill capacity=16 with reliable CharInput events.
    for i in 0..16u8 {
        q.push(Event::CharInput {
            ch: (b'A' + i) as char,
            modifiers: Modifiers::default(),
        })
        .expect("queue below capacity must accept reliable event");
    }
    let overflow = q.push(Event::CharInput {
        ch: 'Z',
        modifiers: Modifiers::default(),
    });
    match overflow {
        Err(err) => {
            assert_eq!(err.capacity, 16);
            assert_eq!(
                err.event,
                Event::CharInput {
                    ch: 'Z',
                    modifiers: Modifiers::default(),
                }
            );
        }
        Ok(()) => panic!("expected explicit backpressure when full of reliable events"),
    }
    assert_eq!(q.stats().backpressure_events, 1);

    // Drain half, verify strict FIFO order, and confirm queue recovers.
    let batch = q.drain_bounded(8);
    assert_eq!(batch.len(), 8);
    assert_eq!(
        batch[0],
        Event::CharInput {
            ch: 'A',
            modifiers: Modifiers::default(),
        }
    );
    assert_eq!(
        batch[7],
        Event::CharInput {
            ch: 'H',
            modifiers: Modifiers::default(),
        }
    );
    q.push(Event::CloseRequested).unwrap();

    drop(q);
    assert_eq!(
        reg.snapshot()
            .category(ResourceCategory::EventQueue)
            .current_bytes,
        0
    );
}

#[test]
fn visibility_occlusion_partial_transparent_rounded_and_exposure_tracking() {
    let vp = Rect::new(0, 0, 1280, 720);

    // 1. Opaque upper surface completely covers lower surface; semi-transparent overlay does NOT occlude.
    let surfaces = vec![
        SurfaceDescriptor {
            id: 1, // bottom window, completely covered by #2
            rect: Rect::new(100, 100, 300, 200),
            visible: true,
            minimized: false,
            opaque: true,
        },
        SurfaceDescriptor {
            id: 2, // middle opaque window covering #1
            rect: Rect::new(80, 80, 400, 300),
            visible: true,
            minimized: false,
            opaque: true,
        },
        SurfaceDescriptor {
            id: 3, // partially occluded window on the right
            rect: Rect::new(400, 100, 300, 200),
            visible: true,
            minimized: false,
            opaque: true,
        },
        SurfaceDescriptor {
            id: 4, // hidden/minimized window
            rect: Rect::new(0, 0, 1280, 720),
            visible: true,
            minimized: true,
            opaque: true,
        },
        SurfaceDescriptor {
            id: 5, // transparent overlay covering everything -> MUST NOT occlude anything below!
            rect: Rect::new(0, 0, 1280, 720),
            visible: true,
            minimized: false,
            opaque: false,
        },
    ];

    let report = compute_visibility(vp, &surfaces);
    assert!(!report.background_occluded);
    assert_eq!(report.surfaces[0].state, VisibilityState::FullyOccluded);
    // Surface #2 is partially covered on the right by #3 (x=400..480, y=100..300)
    assert!(matches!(
        report.surfaces[1].state,
        VisibilityState::PartiallyVisible { .. }
    ));
    let expected_s2_area = (400u64 * 300) - (80 * 200);
    assert_eq!(report.surfaces[1].state.visible_area(), expected_s2_area);
    // Surface #3 is untouched by #5 because #5 is non-opaque!
    assert_eq!(
        report.surfaces[2].state,
        VisibilityState::FullyVisible {
            rect: Rect::new(400, 100, 300, 200)
        }
    );
    assert_eq!(report.surfaces[3].state, VisibilityState::Hidden);
    assert_eq!(
        report.surfaces[4].state,
        VisibilityState::FullyVisible { rect: vp }
    );

    // 2. WindowManager rounded-corner conservative occlusion vs maximized full occlusion.
    let mut wm = WindowManager::new();
    wm.add_window(InternalWindow::new(
        "bottom",
        "Bottom",
        Rect::new(100, 100, 400, 300),
    ));
    wm.add_window(InternalWindow::new(
        "top",
        "Top",
        Rect::new(100, 100, 400, 300),
    ));
    // With border_radius = 8.0, top window's rounded corners do NOT occlude bottom's corners!
    let rounded_rep = wm.compute_visibility(vp, 8.0);
    assert!(
        matches!(
            rounded_rep.surfaces[0].state,
            VisibilityState::PartiallyVisible { .. }
        ),
        "rounded floating window must leave lower corners conservatively un-occluded"
    );
    // When top window is maximized (square corners), it fully occludes both bottom AND desktop background!
    wm.get_mut("top").unwrap().toggle_maximize(vp);
    let max_rep = wm.compute_visibility(vp, 8.0);
    assert_eq!(max_rep.surfaces[0].state, VisibilityState::FullyOccluded);
    assert!(max_rep.background_occluded);

    // 3. OcclusionTracker exposure detection on move/hide/restore.
    let mut tracker = OcclusionTracker::new();
    let frame1 = vec![
        SurfaceDescriptor {
            id: 1,
            rect: Rect::new(100, 100, 300, 200),
            visible: true,
            minimized: false,
            opaque: true,
        },
        SurfaceDescriptor {
            id: 2,
            rect: Rect::new(100, 100, 300, 200),
            visible: true,
            minimized: false,
            opaque: true,
        },
    ];
    let (r1, dmg1) = tracker.update(vp, &frame1);
    assert_eq!(r1.surfaces[0].state, VisibilityState::FullyOccluded);
    assert!(dmg1.is_some());

    // Unchanged frame -> zero newly exposed damage.
    let (_r2, dmg2) = tracker.update(vp, &frame1);
    assert!(dmg2.is_none());

    // Minimize top window #2 -> bottom window #1 becomes exposed and produces exact damage rect!
    let mut frame3 = frame1.clone();
    frame3[1].minimized = true;
    let (r3, dmg3) = tracker.update(vp, &frame3);
    assert_eq!(
        r3.surfaces[0].state,
        VisibilityState::FullyVisible {
            rect: Rect::new(100, 100, 300, 200)
        }
    );
    assert_eq!(dmg3, Some(Rect::new(100, 100, 300, 200)));
}

#[test]
fn fair_scheduler_20_50_100_instances_no_starvation_and_background_logic() {
    for &count in &[20u64, 50u64, 100u64] {
        let mut sched = FairScheduler::new();
        for id in 0..count {
            let visible = id % 5 != 0; // 20% hidden
            sched.register(id, visible);
            if visible && id % 5 == 1 {
                // Another 20% visible-but-occluded
                sched.set_visibility(id, true, true);
            }
        }

        // Run 150 frames with bounded per-frame work budgets.
        for _ in 0..150 {
            sched.mark_all_dirty(true, true);
            let _logic = sched.next_logic_batch(16);
            let _renders = sched.next_render_batch(10);
        }

        let stats = sched.stats();
        assert_eq!(stats.total_instances, count as usize);
        assert!(
            stats.visible_render_fairness_spread <= 1,
            "unfair render spread {} for {} instances",
            stats.visible_render_fairness_spread,
            count
        );
        assert!(
            stats.logic_fairness_spread <= 1,
            "unfair logic spread {} for {} instances",
            stats.logic_fairness_spread,
            count
        );
        assert!(stats.total_skipped_hidden_renders > 0);

        // Verify hidden & occluded instances never rendered, yet kept receiving logic ticks.
        for inst in sched.instances() {
            assert!(inst.logic_runs > 0, "instance {} logic starved", inst.id);
            if !inst.visible || inst.occluded {
                assert_eq!(
                    inst.render_runs, 0,
                    "hidden/occluded instance {} should not render",
                    inst.id
                );
            } else {
                assert!(
                    inst.render_runs > 0,
                    "visible instance {} render starved",
                    inst.id
                );
            }
        }

        // Exposing an occluded instance automatically marks it dirty for render.
        let occluded_id = 1u64;
        sched.set_visibility(occluded_id, true, false);
        let batch = sched.next_render_batch(count as usize);
        assert!(batch.contains(&occluded_id));
    }
}

struct MinimizePauseTestApp {
    logic_ticks: u64,
    renders: u64,
    minimized: bool,
}

impl AppHandler for MinimizePauseTestApp {
    fn on_event(&mut self, event: &Event, control: &mut AppControl<'_>) {
        match *event {
            Event::VisibilityChanged { visible, minimized } => {
                self.minimized = minimized || !visible;
                if !self.minimized {
                    control.request_redraw();
                }
            }
            Event::Tick { .. } => {
                self.logic_ticks += 1;
                if !self.minimized && !control.is_window_minimized() {
                    control.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn on_render(&mut self, renderer: &mut Renderer<'_>, _control: &mut AppControl<'_>) {
        self.renders += 1;
        renderer.clear(Color::rgb(20, 30, 40));
    }
}

#[test]
fn headless_backend_skips_minimized_rendering_while_keeping_logic_alive() {
    let mut app = MinimizePauseTestApp {
        logic_ticks: 0,
        renders: 0,
        minimized: false,
    };
    let mut backend = HeadlessBackend::new(640, 360).unwrap();

    // Initial render
    assert!(backend.render_if_dirty(&mut app));
    assert_eq!(app.renders, 1);

    // Minimize -> logic keeps ticking, rendering strictly paused!
    backend.dispatch(
        &mut app,
        &Event::VisibilityChanged {
            visible: false,
            minimized: true,
        },
    );
    for i in 1..=50u64 {
        backend.dispatch(&mut app, &Event::Tick { elapsed_ms: i * 16 });
        assert!(!backend.render_if_dirty(&mut app));
    }
    assert_eq!(app.logic_ticks, 50);
    assert_eq!(app.renders, 1);

    // Restore -> immediately repaints cleanly
    backend.dispatch(
        &mut app,
        &Event::VisibilityChanged {
            visible: true,
            minimized: false,
        },
    );
    assert!(backend.render_if_dirty(&mut app));
    assert_eq!(app.renders, 2);
}

#[test]
fn png_4k_full_fidelity_preserved_and_repeated_decode_cleanly_released() {
    // Construct a full 4K UHD (3840x2160) RGBA image with distinct sentinel pixels.
    // Horizontal constant stripes keep PNG deflate/inflate fast even in unoptimized debug tests.
    let w = 3840u32;
    let h = 2160u32;
    let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
    for y in 0..h {
        let band = (y / 270) as u8;
        let r = 20 + band * 24;
        let g = 40 + band * 18;
        let b = 80 + band * 14;
        let row_start = (y as usize) * (w as usize) * 4;
        let row = &mut rgba[row_start..row_start + (w as usize) * 4];
        for px in row.as_chunks_mut::<4>().0 {
            px[0] = r;
            px[1] = g;
            px[2] = b;
            px[3] = 255;
        }
    }
    // Distinct corner & center sentinels verifying zero silent downsampling or cropping.
    let sentinels: [(u32, u32, [u8; 4]); 5] = [
        (0, 0, [255, 0, 0, 255]),
        (w - 1, 0, [0, 255, 0, 255]),
        (0, h - 1, [0, 0, 255, 255]),
        (w - 1, h - 1, [255, 255, 0, 200]),
        (w / 2, h / 2, [12, 34, 56, 180]),
    ];
    for &(sx, sy, px) in &sentinels {
        let idx = ((sy as usize) * (w as usize) + (sx as usize)) * 4;
        rgba[idx..idx + 4].copy_from_slice(&px);
    }

    let source = Image::from_rgba(w, h, rgba).expect("4K RGBA image should succeed");
    let png_bytes = encode_png(&source);
    drop(source);

    // Repeated decode & release cycles: verify exact 4K dimensions, exact pixels, and deterministic release.
    for _ in 0..2 {
        let decoded = decode_png(&png_bytes).expect("4K PNG decode should succeed");
        assert_eq!(decoded.width(), 3840);
        assert_eq!(decoded.height(), 2160);
        assert!(decoded.memory_bytes() >= 3840 * 2160 * 4);
        for &(sx, sy, px) in &sentinels {
            assert_eq!(
                decoded.get_pixel(sx, sy),
                Some(Color::rgba(px[0], px[1], px[2], px[3])),
                "4K pixel mismatch at ({}, {})",
                sx,
                sy
            );
        }
        let weak = decoded.downgrade();
        drop(decoded);
        assert!(!weak.is_alive());
    }

    // Verify orientation-aware 4K portrait maximum and rejection above 4K.
    assert!(Image::from_rgba(2160, 3840, vec![0; 2160 * 3840 * 4]).is_ok());
    assert!(Image::from_rgba(3841, 2160, vec![0; 3841 * 2160 * 4]).is_err());
    assert!(Image::from_rgba(2160, 3841, vec![0; 2160 * 3841 * 4]).is_err());
}

#[test]
fn stress_ten_thousand_widgets_and_hundred_thousand_window_cycles() {
    // 1. 10,000 widgets creation, viewport-sliced layout/render, and deterministic drop.
    {
        let theme = Theme::dark();
        let focus = FocusManager::new();
        let mut buttons: Vec<Button> = (0..10_000)
            .map(|i| Button::new(format!("Item #{i}")))
            .collect();
        let mut fb = Framebuffer::new(1280, 720).unwrap();
        let mut r = Renderer::new(&mut fb);
        r.clear(theme.background);
        // Only render the 20 items currently intersecting the viewport (virtualized culling pattern).
        for (idx, btn) in buttons.iter_mut().take(20).enumerate() {
            let rect = Rect::new(16, 16 + (idx as i32) * 32, 240, 28);
            btn.set_bounds(rect);
            btn.render(&mut r, &theme, focus.is_focused(btn.id()));
        }
        assert_eq!(buttons.len(), 10_000);
    }

    // 2. 100,000 window create/destroy cycles via WindowManager.
    let mut wm = WindowManager::new();
    for cycle in 0..100_000u32 {
        let id = format!("win-{}", cycle % 64);
        wm.add_window(InternalWindow::new(
            &id,
            "Transient",
            Rect::new((cycle % 400) as i32, (cycle % 200) as i32, 320, 200),
        ));
        if cycle % 64 == 63 {
            for w in wm.windows_mut() {
                w.open = false;
            }
            let purged = wm.purge_closed();
            assert_eq!(purged, 64);
        }
    }
    for w in wm.windows_mut() {
        w.open = false;
    }
    wm.purge_closed();
    assert!(wm.windows().is_empty());

    // 3. Process metrics query works cleanly on Windows without panicking or leaking handles.
    let pm = query_process_metrics();
    #[cfg(target_os = "windows")]
    {
        assert!(pm.working_set_bytes.unwrap_or(0) > 0);
        assert!(pm.private_usage_bytes.unwrap_or(0) > 0);
        assert!(pm.handle_count.unwrap_or(0) > 0);
        assert!(pm.thread_count.unwrap_or(0) >= 1);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = pm;
    }
}

#[test]
fn bounded_cache_preserves_pinned_and_unpinned_entries_on_impossible_insert() {
    let reg = ResourceRegistry::new_shared();
    let mut cache: BoundedCache<u32, Vec<u8>> =
        BoundedCache::new(1024, 4).with_accounting(Arc::clone(&reg), ResourceCategory::ImageCache);

    assert_eq!(
        cache.insert(1, vec![1; 600], 600),
        CacheInsertOutcome::Cached { evicted_count: 0 }
    );
    assert!(cache.pin(&1));
    assert_eq!(
        cache.insert(2, vec![2; 300], 300),
        CacheInsertOutcome::Cached { evicted_count: 0 }
    );

    // 600 (pinned) + 500 > 1024 -> cannot fit even if unpinned key 2 were evicted.
    // Must bypass cleanly without thrashing key 2 and count exactly 1 pinned skip.
    assert_eq!(
        cache.insert(3, vec![3; 500], 500),
        CacheInsertOutcome::BypassedAllPinned
    );
    assert!(cache.peek(&1).is_some(), "pinned key 1 must remain cached");
    assert!(
        cache.peek(&2).is_some(),
        "unpinned key 2 must not be needlessly evicted on impossible insert"
    );
    assert_eq!(cache.current_bytes(), 900);
    assert_eq!(cache.stats().pinned_skips, 1);

    // Replacing a pinned entry with a larger value that cannot fit alongside other pinned entries
    // must preserve the existing pinned entry rather than dropping it.
    assert!(cache.pin(&2));
    assert_eq!(
        cache.insert(1, vec![9; 800], 800),
        CacheInsertOutcome::BypassedAllPinned
    );
    assert_eq!(cache.peek(&1).map(Vec::len), Some(600));
    assert!(cache.is_pinned(&1));
    assert_eq!(cache.current_bytes(), 900);
    assert_eq!(
        reg.snapshot()
            .category(ResourceCategory::ImageCache)
            .current_bytes,
        900
    );
}

#[test]
fn bounded_event_queue_preserves_resize_under_backpressure_and_scheduler_unregister() {
    let mut q = BoundedEventQueue::new(4);
    q.push(Event::Resize {
        size: Size::new(1920, 1080),
    })
    .unwrap();
    for ch in ['a', 'b', 'c'] {
        q.push(Event::CharInput {
            ch,
            modifiers: Modifiers::default(),
        })
        .unwrap();
    }
    // Queue is full of [Resize, 'a', 'b', 'c']: pushing another reliable CharInput must
    // surface backpressure instead of silently discarding the pending Resize event.
    assert!(q
        .push(Event::CharInput {
            ch: 'd',
            modifiers: Modifiers::default(),
        })
        .is_err());
    let drained = q.drain_bounded(4);
    assert_eq!(
        drained[0],
        Event::Resize {
            size: Size::new(1920, 1080),
        }
    );

    // By contrast, an ephemeral MouseMove IS shed when a reliable event arrives at capacity.
    q.push(Event::MouseMove {
        pos: Point::new(1, 2),
        modifiers: Modifiers::default(),
    })
    .unwrap();
    for ch in ['x', 'y', 'z'] {
        q.push(Event::CharInput {
            ch,
            modifiers: Modifiers::default(),
        })
        .unwrap();
    }
    q.push(Event::CharInput {
        ch: '!',
        modifiers: Modifiers::default(),
    })
    .unwrap();
    assert_eq!(q.len(), 4);
    assert_eq!(
        q.pop(),
        Some(Event::CharInput {
            ch: 'x',
            modifiers: Modifiers::default(),
        })
    );

    // FairScheduler::unregister before cursor must not skip the subsequent instance.
    let mut sched = FairScheduler::new();
    for id in 1..=4u64 {
        sched.register(id, true);
    }
    assert_eq!(sched.next_logic_batch(2), vec![1, 2]);
    // Cursor now points at index 2 (id=3). Unregister id=1 (index 0 < cursor).
    assert!(sched.unregister(1));
    assert_eq!(sched.next_logic_batch(2), vec![3, 4]);
}

#[test]
fn occlusion_tracker_detects_vacated_background_on_move_and_shrink() {
    let vp = Rect::new(0, 0, 1280, 720);
    let mut tracker = OcclusionTracker::new();

    let s1 = vec![SurfaceDescriptor {
        id: 10,
        rect: Rect::new(100, 100, 300, 200),
        visible: true,
        minimized: false,
        opaque: true,
    }];
    let (_, dmg1) = tracker.update(vp, &s1);
    assert!(dmg1.is_some());

    // Shrinking surface #10 uncovers background at (250, 100, 150, 200).
    let s2 = vec![SurfaceDescriptor {
        id: 10,
        rect: Rect::new(100, 100, 150, 200),
        visible: true,
        minimized: false,
        opaque: true,
    }];
    let (_, dmg2) = tracker.update(vp, &s2);
    assert_eq!(dmg2, Some(Rect::new(250, 100, 150, 200)));

    // Moving surface #10 right must report damage covering both vacated and new regions.
    let s3 = vec![SurfaceDescriptor {
        id: 10,
        rect: Rect::new(400, 100, 150, 200),
        visible: true,
        minimized: false,
        opaque: true,
    }];
    let (_, dmg3) = tracker.update(vp, &s3);
    assert_eq!(dmg3, Some(Rect::new(100, 100, 450, 200)));
}
