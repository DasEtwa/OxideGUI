//! Live Resource Monitor diagnostics application for OxideOS.
//!
//! Displays OS process metrics (Working Set, Private Usage, Handles, GDI/USER objects,
//! Threads) separately from framework-owned RAII memory categories, cache stats, and
//! visibility/occlusion efficiency counters.

use std::collections::VecDeque;

use oxide_gui::{font::measure_text, prelude::*};

const MIB: u64 = 1024 * 1024;
const HISTORY_SLOTS: usize = 60;
const SAMPLE_INTERVAL_MS: u64 = 1000;

struct WorkingSetHistory {
    samples: VecDeque<Option<u64>>,
    plot: Sparkline,
    last_slot: Option<u64>,
    upper_mib: u64,
}

impl WorkingSetHistory {
    fn new() -> Self {
        Self {
            samples: VecDeque::with_capacity(HISTORY_SLOTS),
            plot: Sparkline::new(HISTORY_SLOTS),
            last_slot: None,
            upper_mib: 16,
        }
    }

    fn push(&mut self, value: Option<u64>) {
        if self.samples.len() == HISTORY_SLOTS {
            self.samples.pop_front();
        }
        self.samples.push_back(value);
    }

    fn record(&mut self, slot: u64, value: Option<u64>) {
        if let Some(previous) = self.last_slot {
            let skipped = slot.saturating_sub(previous).saturating_sub(1);
            for _ in 0..skipped.min((HISTORY_SLOTS - 1) as u64) {
                self.push(None);
            }
        }
        self.push(value);
        self.last_slot = Some(slot);

        let peak = self.samples.iter().flatten().copied().max().unwrap_or(0);
        // Keep a labeled zero baseline, rounding the rolling peak up to a power of two.
        self.upper_mib = peak.div_ceil(MIB).max(16).next_power_of_two();
        let ceiling = self.upper_mib as f64 * MIB as f64;
        self.plot.clear();
        for sample in &self.samples {
            self.plot
                .push(sample.map(|bytes| (bytes as f64 / ceiling) as f32));
        }
    }

    fn render(&mut self, renderer: &mut Renderer<'_>, area: Rect, label: &str, theme: &Theme) {
        renderer.draw_text_in_rect(
            Rect::new(area.x, area.y, area.width, 16),
            label,
            TextAlign::Left,
            VerticalAlign::Center,
            theme.font_small(),
            theme.text_secondary,
        );
        let plot = Rect::new(area.x, area.y + 17, area.width, 31);
        renderer.fill_rounded_rect(plot, 4.0, theme.scrollbar_track);
        self.plot.set_bounds(plot);
        if self.samples.iter().any(Option::is_some) {
            self.plot.render(renderer, theme, false);
        } else {
            renderer.draw_text_in_rect(
                plot,
                "No samples",
                TextAlign::Center,
                VerticalAlign::Center,
                theme.font_small(),
                theme.text_secondary,
            );
        }
    }
}

const METRICS_TOP: u32 = 48;
const STATUS_HEIGHT: u32 = 24;
const CHART_HEIGHT: u32 = 48;
const STACKED_CHART_SPACE: u32 = CHART_HEIGHT + 6;

struct MetricsLayout {
    os_lines: [String; 4],
    chart_label: String,
    chart_width: u32,
    content_width: u32,
    beside: bool,
    row: u32,
    heading: u32,
}

impl MetricsLayout {
    fn height(&self) -> u32 {
        // Three headings, two section dividers, and the OS/framework/cache rows.
        3 * self.heading
            + 2 * 14
            + (8 + ResourceCategory::ALL.len() as u32) * self.row
            + if self.beside { 0 } else { STACKED_CHART_SPACE }
    }
}

pub struct DiagnosticsApp {
    pub btn_refresh: Button,
    pub btn_trim_caches: Button,
    pub btn_reset_peaks: Button,
    pub last_os_metrics: ProcessMetrics,
    pub last_status: String,
    pub request_trim: bool,
    pub request_reset_peaks: bool,
    working_set: WorkingSetHistory,
    metrics: ScrollContainer,
}

impl DiagnosticsApp {
    pub fn new() -> Self {
        let mut metrics = ScrollContainer::new(Rect::ZERO, Size::new(0, 0));
        metrics.show_border = false;
        Self {
            metrics,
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
            working_set: WorkingSetHistory::new(),
        }
    }

    pub fn refresh_os_metrics(&mut self) {
        self.last_os_metrics = query_process_metrics();
    }

    pub fn maybe_periodic_refresh(&mut self, elapsed_ms: u64) -> bool {
        let slot = elapsed_ms / SAMPLE_INTERVAL_MS;
        if slot <= self.working_set.last_slot.unwrap_or(0) {
            return false;
        }
        self.refresh_os_metrics();
        self.working_set
            .record(slot, self.last_os_metrics.working_set_bytes);
        true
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

    fn prepare_metrics(&mut self, client: Rect, theme: &Theme) -> MetricsLayout {
        let bounds = Rect::new(
            client.x + 10,
            client.y + METRICS_TOP as i32,
            client.width.saturating_sub(20),
            client.height.saturating_sub(METRICS_TOP + STATUS_HEIGHT),
        );
        // Reserve the vertical scrollbar gutter even when the content just fits;
        // that keeps the chart's layout independent of scrollbar visibility.
        let content_width = bounds
            .width
            .saturating_sub(self.metrics.scrollbar_thickness);
        let os = self.last_os_metrics;
        let fmt_bytes = |v: Option<u64>| {
            v.map(format_bytes_dual)
                .unwrap_or_else(|| "Unsupported".into())
        };
        let fmt_count = |v: Option<u32>| v.map_or_else(|| "N/A".into(), |n| n.to_string());
        let os_lines = [
            format!("Working Set : {}", fmt_bytes(os.working_set_bytes)),
            format!("Peak WorkSet: {}", fmt_bytes(os.peak_working_set_bytes)),
            format!("Private Mem : {}", fmt_bytes(os.private_usage_bytes)),
            format!(
                "Handles: {}   GDI: {}   USER: {}   Threads: {}",
                fmt_count(os.handle_count),
                fmt_count(os.gdi_object_count),
                fmt_count(os.user_object_count),
                fmt_count(os.thread_count),
            ),
        ];
        let chart_label = format!("Work set / 60 s / 0-{} MiB", self.working_set.upper_mib);
        let mono = theme.font_small().with_monospace(true);
        let os_width = os_lines[..3]
            .iter()
            .map(|line| measure_text(line, mono).width)
            .max()
            .unwrap_or(0);
        let chart_width = measure_text(&chart_label, theme.font_small())
            .width
            .max(150);
        let layout = MetricsLayout {
            os_lines,
            chart_label,
            chart_width,
            content_width,
            beside: content_width >= os_width.saturating_add(chart_width).saturating_add(12),
            row: (measure_text("Mg", mono).height + 2).max(17),
            heading: (measure_text("Mg", theme.font_bold()).height + 3).max(20),
        };
        self.metrics.set_bounds(bounds);
        self.metrics
            .set_content_size(Size::new(content_width, layout.height()));
        layout
    }

    pub fn handle_event(
        &mut self,
        event: &Event,
        client: Rect,
        ctx: &mut WidgetContext<'_>,
    ) -> EventOutcome {
        self.layout(client);
        let mut out = self.metrics.handle_event(event, ctx);
        if out.consumed {
            return out;
        }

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

        let layout = self.prepare_metrics(client, theme);
        let working_set = &mut self.working_set;
        self.metrics
            .render_with(renderer, theme, |renderer, origin, _| {
                let snap = ResourceRegistry::global().snapshot();
                let x = origin.x;
                let w = layout.content_width;
                let mut y = origin.y;
                let mono = theme.font_small().with_monospace(true);
                // Section 1: Native OS Process Metrics
                renderer.draw_text(
                    Point::new(x, y),
                    "OS Process Metrics (Working Set != Framework Heap)",
                    theme.font_bold(),
                    theme.accent,
                );
                y += layout.heading as i32;
                if layout.beside {
                    let chart = Rect::new(
                        x + (w - layout.chart_width) as i32,
                        y,
                        layout.chart_width,
                        CHART_HEIGHT,
                    );
                    working_set.render(renderer, chart, &layout.chart_label, theme);
                }
                for line in &layout.os_lines {
                    renderer.draw_text(Point::new(x, y), line, mono, theme.text_primary);
                    y += layout.row as i32;
                }
                if !layout.beside && w > 0 {
                    working_set.render(
                        renderer,
                        Rect::new(x, y + 3, w, CHART_HEIGHT),
                        &layout.chart_label,
                        theme,
                    );
                    y += STACKED_CHART_SPACE as i32;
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
                y += layout.heading as i32;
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
                    y += layout.row as i32;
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
                y += layout.heading as i32;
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
                    y += layout.row as i32;
                }
            });

        // Bottom status strip
        let status_r = Rect::new(
            client.x + 10,
            client.bottom_i32() - STATUS_HEIGHT as i32,
            client.width.saturating_sub(20),
            20,
        );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_preserves_missing_seconds_and_rescales_without_clipping() {
        let mut history = WorkingSetHistory::new();
        history.record(1, Some(8 * MIB));
        assert_eq!(history.upper_mib, 16);
        history.record(4, Some(32 * MIB));
        assert_eq!(history.upper_mib, 32);
        assert_eq!(
            history.plot.samples().collect::<Vec<_>>(),
            [Some(0.25), None, None, Some(1.0)]
        );

        history.record(5, Some(u64::MAX));
        assert_eq!(history.plot.samples().last(), Some(Some(1.0)));

        history.record(u64::MAX, None);
        assert_eq!(history.upper_mib, 16);
        assert_eq!(history.plot.samples().len(), HISTORY_SLOTS);
        assert!(history.plot.samples().all(|sample| sample.is_none()));
    }

    #[test]
    fn narrow_scaled_monitor_scrolls_metrics_without_repainting_the_status_strip() {
        let mut app = DiagnosticsApp::new();
        app.last_os_metrics.working_set_bytes = Some(128 * MIB);
        app.last_os_metrics.peak_working_set_bytes = Some(256 * MIB);
        app.last_os_metrics.private_usage_bytes = Some(128 * MIB);
        let client = Rect::new(1, 28, 478, 391);
        let theme = Theme::dark().with_scale(1.35);
        let layout = app.prepare_metrics(client, &theme);
        assert!(
            !layout.beside,
            "the regression must exercise the stacked chart"
        );
        assert!(app.metrics.needs_v_bar());
        assert_eq!(
            app.metrics.bounds.bottom_i32(),
            client.bottom_i32() - STATUS_HEIGHT as i32
        );

        let mut focus = FocusManager::new();
        let render = |app: &mut DiagnosticsApp, focus: &FocusManager| {
            let mut fb = Framebuffer::new(480, 420).unwrap();
            app.render(
                &mut Renderer::new(&mut fb),
                client,
                &theme,
                focus,
                CacheStats::default(),
                CacheStats::default(),
                RenderEfficiencyStats::default(),
            );
            fb
        };
        let before = render(&mut app, &focus);
        let mut ctx = WidgetContext::new(&theme, &mut focus);
        let wheel = Event::MouseWheel {
            pos: Point::new(client.x + 20, client.y + METRICS_TOP as i32 + 10),
            delta_x: 0.0,
            delta_y: -100.0,
            modifiers: Modifiers::default(),
        };
        assert!(app.handle_event(&wheel, client, &mut ctx).consumed);
        let offset = app.metrics.scroll_y() as u32;
        assert!(offset > 0);
        // Even the last metrics row can scroll fully above the pinned footer.
        assert_eq!(layout.height() - offset, app.metrics.viewport_rect().height);

        let after = render(&mut app, &focus);
        for y in app.metrics.bounds.bottom_i32()..client.bottom_i32() {
            for x in client.x..client.right_i32() {
                assert_eq!(before.get_pixel(x, y), after.get_pixel(x, y));
            }
        }

        app.prepare_metrics(Rect::new(1, 28, 800, 700), &theme);
        assert!(!app.metrics.needs_v_bar());
        assert_eq!(app.metrics.scroll_y(), 0.0);
    }

    #[test]
    fn dashboard_samples_once_per_second_even_after_manual_refresh() {
        let mut app = DiagnosticsApp::new();
        assert!(!app.maybe_periodic_refresh(999));
        assert!(app.maybe_periodic_refresh(1000));
        app.refresh_os_metrics();
        assert!(!app.maybe_periodic_refresh(1999));
        assert!(app.maybe_periodic_refresh(3000));
        assert_eq!(app.working_set.samples.len(), 3);
        assert_eq!(app.working_set.samples[1], None);
    }
}
