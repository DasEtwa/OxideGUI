//! Live Resource Monitor diagnostics application for OxideOS.
//!
//! Displays OS process metrics (Working Set, Private Usage, Handles, GDI/USER objects,
//! Threads) separately from framework-owned RAII memory categories, cache stats, and
//! visibility/occlusion efficiency counters.

use oxide_gui::prelude::*;

pub struct DiagnosticsApp {
    pub btn_refresh: Button,
    pub btn_trim_caches: Button,
    pub btn_reset_peaks: Button,
    pub last_os_metrics: ProcessMetrics,
    pub last_status: String,
    pub request_trim: bool,
    pub request_reset_peaks: bool,
    last_sample_ms: u64,
}

impl DiagnosticsApp {
    pub fn new() -> Self {
        Self {
            btn_refresh: Button::new("Refresh")
                .with_variant(ButtonVariant::Secondary)
                .with_tooltip("Sample live OS and framework metrics immediately"),
            btn_trim_caches: Button::new("Trim Caches")
                .with_variant(ButtonVariant::Primary)
                .with_tooltip("Simulate memory pressure to evict unused caches (full fidelity restores on demand)"),
            btn_reset_peaks: Button::new("Reset Peaks")
                .with_variant(ButtonVariant::Ghost)
                .with_tooltip("Reset framework peak high-water counters"),
            last_os_metrics: query_process_metrics(),
            last_status: String::from("Live RAII accounting active (zero heavy hooks in hot loops)"),
            request_trim: false,
            request_reset_peaks: false,
            last_sample_ms: 0,
        }
    }

    pub fn refresh_os_metrics(&mut self) {
        self.last_os_metrics = query_process_metrics();
    }

    pub fn maybe_periodic_refresh(&mut self, elapsed_ms: u64) -> bool {
        if elapsed_ms.saturating_sub(self.last_sample_ms) >= 1000 {
            self.last_sample_ms = elapsed_ms;
            self.last_os_metrics = query_process_metrics();
            true
        } else {
            false
        }
    }

    fn layout(&mut self, client: Rect) {
        let pad = 10i32;
        let row = FlexLayout::horizontal().spacing(8).compute(
            Rect::new(
                client.x + pad,
                client.y + pad,
                client.width.saturating_sub((pad * 2) as u32),
                30,
            ),
            &[
                SizeConstraint::fixed(90, 30),
                SizeConstraint::fixed(116, 30),
                SizeConstraint::fixed(108, 30),
            ],
        );
        self.btn_refresh.set_bounds(row[0]);
        self.btn_trim_caches.set_bounds(row[1]);
        self.btn_reset_peaks.set_bounds(row[2]);
    }

    pub fn handle_event(
        &mut self,
        event: &Event,
        client: Rect,
        ctx: &mut WidgetContext<'_>,
    ) -> EventOutcome {
        self.layout(client);
        let mut out = EventOutcome::IGNORED;

        out.merge(self.btn_refresh.handle_event(event, ctx));
        if self.btn_refresh.take_clicked() {
            self.refresh_os_metrics();
            self.last_status = String::from("Refreshed OS & framework resource snapshot.");
            out.consumed = true;
            out.redraw = true;
        }
        out.merge(self.btn_trim_caches.handle_event(event, ctx));
        if self.btn_trim_caches.take_clicked() {
            self.request_trim = true;
            out.consumed = true;
            out.redraw = true;
        }
        out.merge(self.btn_reset_peaks.handle_event(event, ctx));
        if self.btn_reset_peaks.take_clicked() {
            self.request_reset_peaks = true;
            out.consumed = true;
            out.redraw = true;
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        renderer: &mut Renderer<'_>,
        client: Rect,
        theme: &Theme,
        focus: &FocusManager,
        wp_src_cache: CacheStats,
        wp_scaled_cache: CacheStats,
        eff: RenderEfficiencyStats,
    ) {
        self.layout(client);
        self.btn_refresh
            .render(renderer, theme, focus.is_focused(self.btn_refresh.id()));
        self.btn_trim_caches
            .render(renderer, theme, focus.is_focused(self.btn_trim_caches.id()));
        self.btn_reset_peaks
            .render(renderer, theme, focus.is_focused(self.btn_reset_peaks.id()));

        let snap = ResourceRegistry::global().snapshot();
        let os = self.last_os_metrics;
        let pad = 10i32;
        let x = client.x + pad;
        let w = client.width.saturating_sub((pad * 2) as u32);
        let mut y = client.y + 48;
        let mono = theme.font_small().with_monospace(true);

        // Section 1: Native OS Process Metrics
        renderer.draw_text(
            Point::new(x, y),
            "OS Process Metrics (Working Set != Framework Heap)",
            theme.font_bold(),
            theme.accent,
        );
        y += 20;
        let fmt_opt_bytes = |v: Option<u64>| -> String {
            v.map(format_bytes_dual)
                .unwrap_or_else(|| String::from("Unsupported"))
        };
        let fmt_opt_u32 = |v: Option<u32>| -> String {
            v.map(|n| n.to_string())
                .unwrap_or_else(|| String::from("N/A"))
        };
        let os_lines = [
            format!("Working Set : {}", fmt_opt_bytes(os.working_set_bytes)),
            format!("Peak WorkSet: {}", fmt_opt_bytes(os.peak_working_set_bytes)),
            format!("Private Mem : {}", fmt_opt_bytes(os.private_usage_bytes)),
            format!(
                "Handles: {}   GDI: {}   USER: {}   Threads: {}",
                fmt_opt_u32(os.handle_count),
                fmt_opt_u32(os.gdi_object_count),
                fmt_opt_u32(os.user_object_count),
                fmt_opt_u32(os.thread_count),
            ),
        ];
        for line in &os_lines {
            renderer.draw_text(Point::new(x, y), line, mono, theme.text_primary);
            y += 17;
        }

        y += 6;
        renderer.fill_rect(Rect::new(x, y, w, 1), theme.border);
        y += 8;

        // Section 2: Framework-Owned RAII Breakdown
        renderer.draw_text(
            Point::new(x, y),
            &format!(
                "Framework-Owned: {}  (Peak: {})",
                format_bytes_dual(snap.total_current_bytes),
                format_bytes_dual(snap.total_peak_bytes)
            ),
            theme.font_bold(),
            theme.accent,
        );
        y += 20;
        for cat in ResourceCategory::ALL {
            let s = snap.category(cat);
            let row = format!(
                "{:<15} {:>21}  peak {:>10}  live:{}",
                cat.label(),
                format_bytes_dual(s.current_bytes),
                format!("{:.2} MiB", bytes_to_mib(s.peak_bytes)),
                s.live_count,
            );
            renderer.draw_text(Point::new(x, y), &row, mono, theme.text_primary);
            y += 16;
        }

        y += 6;
        renderer.fill_rect(Rect::new(x, y, w, 1), theme.border);
        y += 8;

        // Section 3: Caches & Occlusion Render Efficiency
        renderer.draw_text(
            Point::new(x, y),
            "Bounded Caches & Visibility / Occlusion Culling",
            theme.font_bold(),
            theme.accent,
        );
        y += 20;
        let cache_lines = [
            format!(
                "Src WP Cache   : {:.2}/{:.1} MiB ({} items, hits {}, evicts {})",
                bytes_to_mib(wp_src_cache.current_bytes as u64),
                bytes_to_mib(wp_src_cache.max_bytes as u64),
                wp_src_cache.entry_count,
                wp_src_cache.hits,
                wp_src_cache.evictions
            ),
            format!(
                "Scaled WP Cache: {:.2}/{:.1} MiB ({} items, hits {}, evicts {})",
                bytes_to_mib(wp_scaled_cache.current_bytes as u64),
                bytes_to_mib(wp_scaled_cache.max_bytes as u64),
                wp_scaled_cache.entry_count,
                wp_scaled_cache.hits,
                wp_scaled_cache.evictions
            ),
            format!(
                "Frames Rendered: {} | Skipped Hidden Wins: {} | Occluded: {}",
                eff.frames_rendered,
                eff.surfaces_skipped_hidden_total,
                eff.surfaces_skipped_occluded_total
            ),
            format!(
                "Partial Clips  : {} | BG Skips: {} | Saved MPix: {:.2}",
                eff.surfaces_partially_clipped_total,
                eff.background_skips_total,
                (eff.occluded_pixels_saved_total as f64) / 1_000_000.0
            ),
        ];
        for line in &cache_lines {
            renderer.draw_text(Point::new(x, y), line, mono, theme.text_secondary);
            y += 16;
        }

        // Bottom status strip
        let status_r = Rect::new(client.x + pad, client.bottom_i32() - 24, w, 20);
        renderer.draw_text_in_rect(
            status_r,
            &self.last_status,
            TextAlign::Left,
            VerticalAlign::Center,
            theme.font_small(),
            theme.success,
        );
    }
}
