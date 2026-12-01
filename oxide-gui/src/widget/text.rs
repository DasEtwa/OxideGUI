//! Single-line text input, masked password input, and scrollable multi-line text area widgets.

use crate::event::{CursorIcon, Event, EventOutcome, KeyCode, MouseButton};
use crate::font::{char_index_at_x, measure_text, x_offset_at_char, TextAlign, VerticalAlign};
use crate::math::{Point, Rect, Size};
use crate::renderer::Renderer;
use crate::theme::Theme;
use crate::widget::inputs::ScrollContainer;
use crate::widget::{draw_focus_ring, Widget, WidgetContext, WidgetId};

/// Converts a character index (`0..=char_count`) safely into a UTF-8 byte index.
#[inline]
fn char_to_byte(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

#[inline]
fn char_len(s: &str) -> usize {
    s.chars().count()
}

/// Reusable single-line text input field with cursor, selection, horizontal scrolling,
/// clipboard copy/cut/paste, placeholder text, and keyboard navigation.
#[derive(Debug, Clone)]
pub struct TextInput {
    id: WidgetId,
    pub text: String,
    pub placeholder: String,
    pub bounds: Rect,
    pub enabled: bool,
    pub read_only: bool,
    pub max_chars: Option<usize>,
    pub monospace: bool,
    cursor: usize,
    selection_anchor: Option<usize>,
    scroll_x: f32,
    dragging: bool,
    hovered: bool,
    changed: bool,
    submitted: bool,
    caret_visible: bool,
}

impl TextInput {
    pub fn new(placeholder: impl Into<String>) -> Self {
        Self {
            id: WidgetId::next(),
            text: String::new(),
            placeholder: placeholder.into(),
            bounds: Rect::new(0, 0, 220, 32),
            enabled: true,
            read_only: false,
            max_chars: None,
            monospace: false,
            cursor: 0,
            selection_anchor: None,
            scroll_x: 0.0,
            dragging: false,
            hovered: false,
            changed: false,
            submitted: false,
            caret_visible: true,
        }
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.set_text(text);
        self
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn with_monospace(mut self, mono: bool) -> Self {
        self.monospace = mono;
        self
    }

    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into().replace(['\r', '\n'], "");
        self.cursor = char_len(&self.text);
        self.selection_anchor = None;
        self.scroll_x = 0.0;
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn selection_range(&self) -> Option<(usize, usize)> {
        self.selection_anchor.and_then(|a| {
            if a == self.cursor {
                None
            } else if a < self.cursor {
                Some((a, self.cursor))
            } else {
                Some((self.cursor, a))
            }
        })
    }

    pub fn selected_text(&self) -> Option<&str> {
        let (a, b) = self.selection_range()?;
        let ba = char_to_byte(&self.text, a);
        let bb = char_to_byte(&self.text, b);
        Some(&self.text[ba..bb])
    }

    pub fn select_all(&mut self) {
        self.selection_anchor = Some(0);
        self.cursor = char_len(&self.text);
    }

    pub fn clear_selection(&mut self) {
        self.selection_anchor = None;
    }

    pub fn take_changed(&mut self) -> bool {
        let c = self.changed;
        self.changed = false;
        c
    }

    pub fn take_submitted(&mut self) -> bool {
        let s = self.submitted;
        self.submitted = false;
        s
    }

    fn delete_selection(&mut self) -> bool {
        if let Some((a, b)) = self.selection_range() {
            let ba = char_to_byte(&self.text, a);
            let bb = char_to_byte(&self.text, b);
            self.text.replace_range(ba..bb, "");
            self.cursor = a;
            self.selection_anchor = None;
            self.changed = true;
            true
        } else {
            false
        }
    }

    pub fn insert_str(&mut self, s: &str) {
        if self.read_only {
            return;
        }
        let clean: String = s.chars().filter(|&c| c != '\r' && c != '\n').collect();
        if clean.is_empty() && self.selection_range().is_none() {
            return;
        }
        self.delete_selection();
        let current_len = char_len(&self.text);
        let insert_slice: String = if let Some(max) = self.max_chars {
            let allow = max.saturating_sub(current_len);
            clean.chars().take(allow).collect()
        } else {
            clean
        };
        if insert_slice.is_empty() {
            return;
        }
        let added = char_len(&insert_slice);
        let byte_pos = char_to_byte(&self.text, self.cursor);
        self.text.insert_str(byte_pos, &insert_slice);
        self.cursor += added;
        self.changed = true;
    }

    fn move_cursor(&mut self, new_pos: usize, extend_selection: bool) {
        let clamped = new_pos.min(char_len(&self.text));
        if extend_selection {
            if self.selection_anchor.is_none() {
                self.selection_anchor = Some(self.cursor);
            }
        } else {
            self.selection_anchor = None;
        }
        self.cursor = clamped;
    }

    fn prev_word_index(&self) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = self.cursor.min(chars.len());
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !chars[i - 1].is_whitespace() {
            i -= 1;
        }
        i
    }

    fn next_word_index(&self) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let len = chars.len();
        let mut i = self.cursor.min(len);
        while i < len && !chars[i].is_whitespace() {
            i += 1;
        }
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        i
    }

    fn text_inner_rect(&self) -> Rect {
        Rect::new(
            self.bounds.x + 8,
            self.bounds.y + 2,
            self.bounds.width.saturating_sub(16),
            self.bounds.height.saturating_sub(4),
        )
    }

    fn ensure_caret_visible(&mut self, display: &str, theme: &Theme) {
        let inner_w = self.text_inner_rect().width as f32;
        if inner_w <= 4.0 {
            return;
        }
        let font = if self.monospace {
            theme.font_mono()
        } else {
            theme.font_regular()
        };
        let caret_x = x_offset_at_char(display, self.cursor, font);
        if caret_x - self.scroll_x > inner_w - 6.0 {
            self.scroll_x = (caret_x - inner_w + 10.0).max(0.0);
        } else if caret_x - self.scroll_x < 2.0 {
            self.scroll_x = (caret_x - 6.0).max(0.0);
        }
    }

    fn handle_event_inner(
        &mut self,
        event: &Event,
        ctx: &mut WidgetContext<'_>,
        display_text: &str,
        allow_copy: bool,
        hit_bounds: Rect,
    ) -> EventOutcome {
        if !self.enabled {
            self.hovered = false;
            self.dragging = false;
            return EventOutcome::IGNORED;
        }
        let font = if self.monospace {
            ctx.theme.font_mono()
        } else {
            ctx.theme.font_regular()
        };
        let inner = self.text_inner_rect();

        match event {
            Event::Tick { elapsed_ms } => {
                if ctx.is_focused(self.id) {
                    let vis = (elapsed_ms / 500) % 2 == 0;
                    if vis != self.caret_visible {
                        self.caret_visible = vis;
                        return EventOutcome::REDRAW;
                    }
                }
                EventOutcome::IGNORED
            }
            Event::MouseMove { pos, .. } => {
                if self.dragging {
                    let rel_x = (pos.x - inner.x) as f32 + self.scroll_x;
                    let idx = char_index_at_x(display_text, rel_x, font);
                    self.cursor = idx.min(char_len(&self.text));
                    self.ensure_caret_visible(display_text, ctx.theme);
                    return EventOutcome::CONSUMED.with_cursor(CursorIcon::Text);
                }
                let inside = hit_bounds.contains_point(*pos);
                let diff = inside != self.hovered;
                self.hovered = inside;
                if inside {
                    EventOutcome {
                        consumed: false,
                        redraw: diff,
                        cursor: Some(CursorIcon::Text),
                    }
                } else if diff {
                    EventOutcome::REDRAW
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::MouseDown {
                pos,
                button: MouseButton::Left,
                clicks,
                modifiers,
            } => {
                if hit_bounds.contains_point(*pos) {
                    ctx.request_focus(self.id);
                    self.caret_visible = true;
                    if *clicks >= 2 {
                        self.select_all();
                        self.dragging = false;
                    } else {
                        let rel_x = (pos.x - inner.x) as f32 + self.scroll_x;
                        let idx =
                            char_index_at_x(display_text, rel_x, font).min(char_len(&self.text));
                        if modifiers.shift {
                            self.move_cursor(idx, true);
                        } else {
                            self.cursor = idx;
                            self.selection_anchor = Some(idx);
                            self.dragging = true;
                        }
                    }
                    self.ensure_caret_visible(display_text, ctx.theme);
                    EventOutcome::CONSUMED.with_cursor(CursorIcon::Text)
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::MouseUp {
                button: MouseButton::Left,
                ..
            } => {
                if self.dragging {
                    self.dragging = false;
                    if self.selection_anchor == Some(self.cursor) {
                        self.selection_anchor = None;
                    }
                    EventOutcome::CONSUMED
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id) => {
                self.caret_visible = true;
                match *key {
                    KeyCode::Left => {
                        let target = if modifiers.ctrl {
                            self.prev_word_index()
                        } else if !modifiers.shift {
                            if let Some((a, _)) = self.selection_range() {
                                a
                            } else {
                                self.cursor.saturating_sub(1)
                            }
                        } else {
                            self.cursor.saturating_sub(1)
                        };
                        self.move_cursor(target, modifiers.shift);
                        self.ensure_caret_visible(display_text, ctx.theme);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Right => {
                        let target = if modifiers.ctrl {
                            self.next_word_index()
                        } else if !modifiers.shift {
                            if let Some((_, b)) = self.selection_range() {
                                b
                            } else {
                                (self.cursor + 1).min(char_len(&self.text))
                            }
                        } else {
                            (self.cursor + 1).min(char_len(&self.text))
                        };
                        self.move_cursor(target, modifiers.shift);
                        self.ensure_caret_visible(display_text, ctx.theme);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Home => {
                        self.move_cursor(0, modifiers.shift);
                        self.ensure_caret_visible(display_text, ctx.theme);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::End => {
                        self.move_cursor(char_len(&self.text), modifiers.shift);
                        self.ensure_caret_visible(display_text, ctx.theme);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Backspace if !self.read_only => {
                        if !self.delete_selection() && self.cursor > 0 {
                            let start = char_to_byte(&self.text, self.cursor - 1);
                            let end = char_to_byte(&self.text, self.cursor);
                            self.text.replace_range(start..end, "");
                            self.cursor -= 1;
                            self.changed = true;
                        }
                        self.ensure_caret_visible(&self.text.clone(), ctx.theme);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Delete if !self.read_only => {
                        if !self.delete_selection() && self.cursor < char_len(&self.text) {
                            let start = char_to_byte(&self.text, self.cursor);
                            let end = char_to_byte(&self.text, self.cursor + 1);
                            self.text.replace_range(start..end, "");
                            self.changed = true;
                        }
                        self.ensure_caret_visible(&self.text.clone(), ctx.theme);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Enter => {
                        self.submitted = true;
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Char('a') if modifiers.ctrl => {
                        self.select_all();
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Char('c') if modifiers.ctrl && allow_copy => {
                        if let Some(sel) = self.selected_text() {
                            let copy = sel.to_string();
                            ctx.clipboard_set(&copy);
                        }
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Char('x') if modifiers.ctrl && allow_copy && !self.read_only => {
                        if let Some(sel) = self.selected_text() {
                            let copy = sel.to_string();
                            ctx.clipboard_set(&copy);
                            self.delete_selection();
                        }
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Char('v') if modifiers.ctrl && !self.read_only => {
                        if let Some(paste) = ctx.clipboard_get() {
                            self.insert_str(&paste);
                        }
                        EventOutcome::CONSUMED
                    }
                    _ => EventOutcome::IGNORED,
                }
            }
            Event::CharInput { ch, modifiers } if ctx.is_focused(self.id) => {
                if modifiers.ctrl || modifiers.alt || self.read_only {
                    return EventOutcome::IGNORED;
                }
                if !ch.is_control() {
                    let mut buf = [0u8; 4];
                    let s = ch.encode_utf8(&mut buf);
                    self.insert_str(s);
                    self.caret_visible = true;
                    EventOutcome::CONSUMED
                } else {
                    EventOutcome::IGNORED
                }
            }
            _ => EventOutcome::IGNORED,
        }
    }

    fn render_with_display(
        &self,
        renderer: &mut Renderer<'_>,
        theme: &Theme,
        focused: bool,
        display_text: &str,
        text_area_rect: Rect,
    ) {
        let bg = if !self.enabled {
            theme.surface_alt
        } else {
            theme.input_bg
        };
        let border = if !self.enabled {
            theme.border
        } else if focused {
            theme.border_focused
        } else if self.hovered {
            theme.border_strong
        } else {
            theme.border
        };

        renderer.fill_rounded_rect(self.bounds, theme.border_radius, bg);
        renderer.stroke_rounded_rect(
            self.bounds,
            theme.border_radius,
            border,
            if focused { 1.8 } else { 1.0 },
        );

        let font = if self.monospace {
            theme.font_mono()
        } else {
            theme.font_regular()
        };
        let line_h = font.line_height() as i32;
        let text_y = text_area_rect.y + (text_area_rect.height as i32 - line_h) / 2;

        renderer.with_clip(text_area_rect, |r| {
            if display_text.is_empty() && !self.placeholder.is_empty() {
                r.draw_text(
                    Point::new(text_area_rect.x, text_y),
                    &self.placeholder,
                    font,
                    theme.text_disabled,
                );
            } else {
                // Draw selection highlight behind text.
                if focused {
                    if let Some((a, b)) = self.selection_range() {
                        let x0 = x_offset_at_char(display_text, a, font) - self.scroll_x;
                        let x1 = x_offset_at_char(display_text, b, font) - self.scroll_x;
                        let sel_rect = Rect::new(
                            text_area_rect.x + x0.round() as i32,
                            text_y,
                            (x1 - x0).round().max(2.0) as u32,
                            line_h.max(1) as u32,
                        );
                        r.fill_rect(sel_rect, theme.selection_bg);
                    }
                }
                let txt_col = if self.enabled {
                    theme.text_primary
                } else {
                    theme.text_disabled
                };
                r.draw_text(
                    Point::new(text_area_rect.x - self.scroll_x.round() as i32, text_y),
                    display_text,
                    font,
                    txt_col,
                );
            }

            if focused && self.enabled && self.caret_visible {
                let cx = x_offset_at_char(display_text, self.cursor, font) - self.scroll_x;
                let caret_rect = Rect::new(
                    text_area_rect.x + cx.round() as i32,
                    text_y,
                    2,
                    line_h.max(1) as u32,
                );
                r.fill_rect(caret_rect, theme.accent);
            }
        });
    }
}

impl Widget for TextInput {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn bounds(&self) -> Rect {
        self.bounds
    }

    fn set_bounds(&mut self, rect: Rect) {
        self.bounds = rect;
    }

    fn is_enabled(&self) -> bool {
        self.enabled
    }

    fn is_focusable(&self) -> bool {
        self.enabled
    }

    fn handle_event(&mut self, event: &Event, ctx: &mut WidgetContext<'_>) -> EventOutcome {
        let display = self.text.clone();
        let bounds = self.bounds;
        let res = self.handle_event_inner(event, ctx, &display, true, bounds);
        let updated = self.text.clone();
        self.ensure_caret_visible(&updated, ctx.theme);
        res
    }

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, focused: bool) {
        if self.bounds.is_empty() {
            return;
        }
        self.render_with_display(renderer, theme, focused, &self.text, self.text_inner_rect());
    }
}

/// Masked password input widget with optional reveal toggle button and copy protection when masked.
#[derive(Debug, Clone)]
pub struct PasswordInput {
    inner: TextInput,
    pub mask_char: char,
    pub revealed: bool,
    pub show_reveal_button: bool,
    reveal_hovered: bool,
}

impl PasswordInput {
    pub fn new(placeholder: impl Into<String>) -> Self {
        Self {
            inner: TextInput::new(placeholder),
            mask_char: '\u{2022}', // •
            revealed: false,
            show_reveal_button: true,
            reveal_hovered: false,
        }
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.inner.set_text(text);
        self
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.inner.enabled = enabled;
        self
    }

    pub fn text(&self) -> &str {
        &self.inner.text
    }

    pub fn set_text(&mut self, text: impl Into<String>) {
        self.inner.set_text(text);
    }

    pub fn take_changed(&mut self) -> bool {
        self.inner.take_changed()
    }

    pub fn take_submitted(&mut self) -> bool {
        self.inner.take_submitted()
    }

    fn display_string(&self) -> String {
        if self.revealed {
            self.inner.text.clone()
        } else {
            std::iter::repeat_n(self.mask_char, char_len(&self.inner.text)).collect()
        }
    }

    fn reveal_button_rect(&self) -> Rect {
        if !self.show_reveal_button || self.inner.bounds.width < 60 {
            return Rect::ZERO;
        }
        let bw = 46u32;
        Rect::new(
            self.inner.bounds.right_i32() - bw as i32 - 3,
            self.inner.bounds.y + 3,
            bw,
            self.inner.bounds.height.saturating_sub(6),
        )
    }

    fn text_clip_rect(&self) -> Rect {
        let mut r = self.inner.text_inner_rect();
        if self.show_reveal_button && self.inner.bounds.width >= 60 {
            r.width = r.width.saturating_sub(50);
        }
        r
    }
}

impl Widget for PasswordInput {
    fn id(&self) -> WidgetId {
        self.inner.id()
    }

    fn bounds(&self) -> Rect {
        self.inner.bounds()
    }

    fn set_bounds(&mut self, rect: Rect) {
        self.inner.set_bounds(rect);
    }

    fn is_enabled(&self) -> bool {
        self.inner.enabled
    }

    fn is_focusable(&self) -> bool {
        self.inner.enabled
    }

    fn handle_event(&mut self, event: &Event, ctx: &mut WidgetContext<'_>) -> EventOutcome {
        if !self.inner.enabled {
            self.reveal_hovered = false;
            return EventOutcome::IGNORED;
        }
        let rev_rect = self.reveal_button_rect();
        match *event {
            Event::MouseMove { pos, .. }
                if !rev_rect.is_empty() && rev_rect.contains_point(pos) =>
            {
                let diff = !self.reveal_hovered;
                self.reveal_hovered = true;
                return EventOutcome {
                    consumed: false,
                    redraw: diff,
                    cursor: Some(CursorIcon::Pointer),
                };
            }
            Event::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } if !rev_rect.is_empty() && rev_rect.contains_point(pos) => {
                self.revealed = !self.revealed;
                ctx.request_focus(self.inner.id());
                return EventOutcome::CONSUMED.with_cursor(CursorIcon::Pointer);
            }
            _ => {
                if self.reveal_hovered {
                    if let Event::MouseMove { pos, .. } = *event {
                        if !rev_rect.contains_point(pos) {
                            self.reveal_hovered = false;
                        }
                    }
                }
            }
        }
        let display = self.display_string();
        let hit_w = if rev_rect.is_empty() {
            self.inner.bounds.width
        } else {
            self.inner.bounds.width.saturating_sub(rev_rect.width + 6)
        };
        let hit_rect = Rect::new(
            self.inner.bounds.x,
            self.inner.bounds.y,
            hit_w,
            self.inner.bounds.height,
        );
        let res = self
            .inner
            .handle_event_inner(event, ctx, &display, self.revealed, hit_rect);
        let updated_display = self.display_string();
        self.inner.ensure_caret_visible(&updated_display, ctx.theme);
        res
    }

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, focused: bool) {
        if self.inner.bounds.is_empty() {
            return;
        }
        let display = self.display_string();
        self.inner
            .render_with_display(renderer, theme, focused, &display, self.text_clip_rect());

        let rev = self.reveal_button_rect();
        if !rev.is_empty() {
            let bg = if self.reveal_hovered {
                theme.surface_hover
            } else {
                theme.surface_elevated
            };
            renderer.fill_rounded_rect(rev, 4.0, bg);
            renderer.draw_text_in_rect(
                rev,
                if self.revealed { "Hide" } else { "Show" },
                TextAlign::Center,
                VerticalAlign::Center,
                theme.font_small(),
                if self.inner.enabled {
                    theme.text_secondary
                } else {
                    theme.text_disabled
                },
            );
        }
    }
}

/// Multi-line scrollable text editor widget supporting cursor movement, text selection,
/// clipboard copy/cut/paste, optional line numbers, and keyboard/mouse interaction.
#[derive(Debug, Clone)]
pub struct TextArea {
    id: WidgetId,
    pub text: String,
    pub bounds: Rect,
    pub enabled: bool,
    pub read_only: bool,
    pub show_line_numbers: bool,
    pub scroll: ScrollContainer,
    cursor: usize,
    selection_anchor: Option<usize>,
    dragging: bool,
    changed: bool,
    caret_visible: bool,
}

impl TextArea {
    pub fn new(initial: impl Into<String>) -> Self {
        let text = initial.into().replace("\r\n", "\n");
        let len = char_len(&text);
        Self {
            id: WidgetId::next(),
            text,
            bounds: Rect::new(0, 0, 400, 260),
            enabled: true,
            read_only: false,
            show_line_numbers: true,
            scroll: ScrollContainer::new(Rect::new(0, 0, 400, 260), Size::new(400, 260)),
            cursor: len,
            selection_anchor: None,
            dragging: false,
            changed: false,
            caret_visible: true,
        }
    }

    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into().replace("\r\n", "\n");
        self.cursor = 0;
        self.selection_anchor = None;
        self.scroll.set_scroll(0.0, 0.0);
        self.changed = false;
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn take_changed(&mut self) -> bool {
        let c = self.changed;
        self.changed = false;
        c
    }

    pub fn line_count(&self) -> usize {
        self.text.split('\n').count()
    }

    pub fn word_count(&self) -> usize {
        self.text.split_whitespace().count()
    }

    pub fn char_count(&self) -> usize {
        char_len(&self.text)
    }

    /// Returns 1-based `(line, column)` of the caret.
    pub fn cursor_line_col(&self) -> (usize, usize) {
        let mut line = 1usize;
        let mut col = 1usize;
        for (i, ch) in self.text.chars().enumerate() {
            if i == self.cursor {
                break;
            }
            if ch == '\n' {
                line += 1;
                col = 1;
            } else {
                col += 1;
            }
        }
        (line, col)
    }

    pub fn selection_range(&self) -> Option<(usize, usize)> {
        self.selection_anchor.and_then(|a| {
            if a == self.cursor {
                None
            } else if a < self.cursor {
                Some((a, self.cursor))
            } else {
                Some((self.cursor, a))
            }
        })
    }

    pub fn selected_text(&self) -> Option<&str> {
        let (a, b) = self.selection_range()?;
        let ba = char_to_byte(&self.text, a);
        let bb = char_to_byte(&self.text, b);
        Some(&self.text[ba..bb])
    }

    fn delete_selection(&mut self) -> bool {
        if let Some((a, b)) = self.selection_range() {
            let ba = char_to_byte(&self.text, a);
            let bb = char_to_byte(&self.text, b);
            self.text.replace_range(ba..bb, "");
            self.cursor = a;
            self.selection_anchor = None;
            self.changed = true;
            true
        } else {
            false
        }
    }

    pub fn insert_str(&mut self, s: &str) {
        if self.read_only {
            return;
        }
        let clean = s.replace("\r\n", "\n").replace('\r', "\n");
        self.delete_selection();
        let added = char_len(&clean);
        let bp = char_to_byte(&self.text, self.cursor);
        self.text.insert_str(bp, &clean);
        self.cursor += added;
        self.changed = true;
    }

    fn gutter_width(&self) -> i32 {
        if self.show_line_numbers {
            42
        } else {
            6
        }
    }

    /// Returns `(line_start_char_idx, line_str)` for each line.
    fn line_spans(&self) -> Vec<(usize, &str)> {
        let mut out = Vec::new();
        let mut start = 0usize;
        for part in self.text.split('\n') {
            out.push((start, part));
            start += char_len(part) + 1;
        }
        out
    }

    fn sync_content_metrics(&mut self, theme: &Theme) {
        let font = theme.font_mono();
        let line_h = font.line_height() + 4;
        let mut max_w = 0u32;
        let mut count = 0u32;
        for line in self.text.split('\n') {
            count += 1;
            max_w = max_w.max(measure_text(line, font).width);
        }
        let content_w = max_w + (self.gutter_width() as u32) + 28;
        let content_h = count.saturating_mul(line_h) + 20;
        self.scroll.set_bounds(self.bounds);
        self.scroll
            .set_content_size(Size::new(content_w, content_h));
    }

    fn ensure_caret_visible(&mut self, theme: &Theme) {
        self.sync_content_metrics(theme);
        let font = theme.font_mono();
        let line_h = (font.line_height() + 4) as f32;
        let (line_1, col_1) = self.cursor_line_col();
        let caret_y = ((line_1 - 1) as f32) * line_h + 6.0;
        let vp = self.scroll.viewport_rect();
        let vp_h = vp.height as f32;
        if caret_y < self.scroll.scroll_y() {
            self.scroll.v_bar.set_offset(caret_y);
        } else if caret_y + line_h > self.scroll.scroll_y() + vp_h {
            self.scroll.v_bar.set_offset(caret_y + line_h - vp_h + 8.0);
        }

        let spans = self.line_spans();
        let cur_line_str = spans.get(line_1 - 1).map(|s| s.1).unwrap_or("");
        let caret_x = x_offset_at_char(cur_line_str, col_1 - 1, font);
        let text_vp_w = (vp.width as i32 - self.gutter_width() - 12).max(20) as f32;
        if caret_x < self.scroll.scroll_x() {
            self.scroll.h_bar.set_offset(caret_x);
        } else if caret_x > self.scroll.scroll_x() + text_vp_w {
            self.scroll.h_bar.set_offset(caret_x - text_vp_w + 16.0);
        }
    }

    fn point_to_char_idx(&self, pos: Point, theme: &Theme) -> usize {
        let font = theme.font_mono();
        let line_h = (font.line_height() + 4) as i32;
        let origin = self.scroll.content_origin();
        let rel_y = (pos.y - origin.y - 6).max(0);
        let spans = self.line_spans();
        if spans.is_empty() {
            return 0;
        }
        let line_idx = ((rel_y / line_h.max(1)) as usize).min(spans.len() - 1);
        let (start_char, line_str) = spans[line_idx];
        let rel_x = (pos.x - (origin.x + self.gutter_width() + 6)) as f32;
        let col = char_index_at_x(line_str, rel_x, font);
        start_char + col
    }

    fn move_cursor(&mut self, new_pos: usize, extend: bool) {
        let clamped = new_pos.min(char_len(&self.text));
        if extend {
            if self.selection_anchor.is_none() {
                self.selection_anchor = Some(self.cursor);
            }
        } else {
            self.selection_anchor = None;
        }
        self.cursor = clamped;
    }

    fn move_vertical(&mut self, delta_lines: isize, extend: bool) {
        let spans = self.line_spans();
        if spans.is_empty() {
            return;
        }
        let (line_1, col_1) = self.cursor_line_col();
        let cur_idx = (line_1 - 1) as isize;
        let target_idx = (cur_idx + delta_lines).clamp(0, (spans.len() - 1) as isize) as usize;
        let (start_c, line_str) = spans[target_idx];
        let target_col = (col_1 - 1).min(char_len(line_str));
        self.move_cursor(start_c + target_col, extend);
    }
}

impl Widget for TextArea {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn bounds(&self) -> Rect {
        self.bounds
    }

    fn set_bounds(&mut self, rect: Rect) {
        self.bounds = rect;
        self.scroll.set_bounds(rect);
    }

    fn is_enabled(&self) -> bool {
        self.enabled
    }

    fn is_focusable(&self) -> bool {
        self.enabled
    }

    fn handle_event(&mut self, event: &Event, ctx: &mut WidgetContext<'_>) -> EventOutcome {
        if !self.enabled {
            self.dragging = false;
            return EventOutcome::IGNORED;
        }
        self.sync_content_metrics(ctx.theme);

        // Give scrollbars and wheel first chance.
        let scroll_res = self.scroll.handle_event(event, ctx);
        if scroll_res.consumed {
            return scroll_res;
        }

        let vp = self.scroll.viewport_rect();
        match event {
            Event::Tick { elapsed_ms } => {
                if ctx.is_focused(self.id) {
                    let vis = (elapsed_ms / 500) % 2 == 0;
                    if vis != self.caret_visible {
                        self.caret_visible = vis;
                        return EventOutcome::REDRAW;
                    }
                }
                scroll_res
            }
            Event::MouseMove { pos, .. } => {
                if self.dragging {
                    self.cursor = self.point_to_char_idx(*pos, ctx.theme);
                    self.ensure_caret_visible(ctx.theme);
                    return EventOutcome::CONSUMED.with_cursor(CursorIcon::Text);
                }
                if vp.contains_point(*pos) {
                    EventOutcome {
                        consumed: false,
                        redraw: scroll_res.redraw,
                        cursor: Some(CursorIcon::Text),
                    }
                } else {
                    scroll_res
                }
            }
            Event::MouseDown {
                pos,
                button: MouseButton::Left,
                clicks,
                modifiers,
            } => {
                if vp.contains_point(*pos) {
                    ctx.request_focus(self.id);
                    self.caret_visible = true;
                    if *clicks >= 3 {
                        self.selection_anchor = Some(0);
                        self.cursor = char_len(&self.text);
                    } else {
                        let idx = self.point_to_char_idx(*pos, ctx.theme);
                        if modifiers.shift {
                            self.move_cursor(idx, true);
                        } else {
                            self.cursor = idx;
                            self.selection_anchor = Some(idx);
                            self.dragging = true;
                        }
                    }
                    self.ensure_caret_visible(ctx.theme);
                    EventOutcome::CONSUMED.with_cursor(CursorIcon::Text)
                } else {
                    scroll_res
                }
            }
            Event::MouseUp {
                button: MouseButton::Left,
                ..
            } => {
                if self.dragging {
                    self.dragging = false;
                    if self.selection_anchor == Some(self.cursor) {
                        self.selection_anchor = None;
                    }
                    EventOutcome::CONSUMED
                } else {
                    scroll_res
                }
            }
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id) => {
                self.caret_visible = true;
                match *key {
                    KeyCode::Left => {
                        let target = if !modifiers.shift {
                            self.selection_range()
                                .map(|(a, _)| a)
                                .unwrap_or_else(|| self.cursor.saturating_sub(1))
                        } else {
                            self.cursor.saturating_sub(1)
                        };
                        self.move_cursor(target, modifiers.shift);
                        self.ensure_caret_visible(ctx.theme);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Right => {
                        let target = if !modifiers.shift {
                            self.selection_range()
                                .map(|(_, b)| b)
                                .unwrap_or_else(|| (self.cursor + 1).min(char_len(&self.text)))
                        } else {
                            (self.cursor + 1).min(char_len(&self.text))
                        };
                        self.move_cursor(target, modifiers.shift);
                        self.ensure_caret_visible(ctx.theme);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Up => {
                        self.move_vertical(-1, modifiers.shift);
                        self.ensure_caret_visible(ctx.theme);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Down => {
                        self.move_vertical(1, modifiers.shift);
                        self.ensure_caret_visible(ctx.theme);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::PageUp => {
                        self.move_vertical(-10, modifiers.shift);
                        self.ensure_caret_visible(ctx.theme);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::PageDown => {
                        self.move_vertical(10, modifiers.shift);
                        self.ensure_caret_visible(ctx.theme);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Home => {
                        let spans = self.line_spans();
                        let (l1, _) = self.cursor_line_col();
                        let start = if modifiers.ctrl {
                            0
                        } else {
                            spans.get(l1 - 1).map(|s| s.0).unwrap_or(0)
                        };
                        self.move_cursor(start, modifiers.shift);
                        self.ensure_caret_visible(ctx.theme);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::End => {
                        let spans = self.line_spans();
                        let (l1, _) = self.cursor_line_col();
                        let end = if modifiers.ctrl {
                            char_len(&self.text)
                        } else {
                            spans
                                .get(l1 - 1)
                                .map(|s| s.0 + char_len(s.1))
                                .unwrap_or(char_len(&self.text))
                        };
                        self.move_cursor(end, modifiers.shift);
                        self.ensure_caret_visible(ctx.theme);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Enter if !self.read_only => {
                        self.insert_str("\n");
                        self.ensure_caret_visible(ctx.theme);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Tab if !self.read_only && !modifiers.ctrl => {
                        self.insert_str("    ");
                        self.ensure_caret_visible(ctx.theme);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Backspace if !self.read_only => {
                        if !self.delete_selection() && self.cursor > 0 {
                            let s = char_to_byte(&self.text, self.cursor - 1);
                            let e = char_to_byte(&self.text, self.cursor);
                            self.text.replace_range(s..e, "");
                            self.cursor -= 1;
                            self.changed = true;
                        }
                        self.ensure_caret_visible(ctx.theme);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Delete if !self.read_only => {
                        if !self.delete_selection() && self.cursor < char_len(&self.text) {
                            let s = char_to_byte(&self.text, self.cursor);
                            let e = char_to_byte(&self.text, self.cursor + 1);
                            self.text.replace_range(s..e, "");
                            self.changed = true;
                        }
                        self.ensure_caret_visible(ctx.theme);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Char('a') if modifiers.ctrl => {
                        self.selection_anchor = Some(0);
                        self.cursor = char_len(&self.text);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Char('c') if modifiers.ctrl => {
                        if let Some(sel) = self.selected_text() {
                            let copy = sel.to_string();
                            ctx.clipboard_set(&copy);
                        }
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Char('x') if modifiers.ctrl && !self.read_only => {
                        if let Some(sel) = self.selected_text() {
                            let copy = sel.to_string();
                            ctx.clipboard_set(&copy);
                            self.delete_selection();
                            self.ensure_caret_visible(ctx.theme);
                        }
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Char('v') if modifiers.ctrl && !self.read_only => {
                        if let Some(paste) = ctx.clipboard_get() {
                            self.insert_str(&paste);
                            self.ensure_caret_visible(ctx.theme);
                        }
                        EventOutcome::CONSUMED
                    }
                    _ => EventOutcome::IGNORED,
                }
            }
            Event::CharInput { ch, modifiers } if ctx.is_focused(self.id) => {
                if modifiers.ctrl || modifiers.alt || self.read_only || ch.is_control() {
                    return EventOutcome::IGNORED;
                }
                let mut buf = [0u8; 4];
                self.insert_str(ch.encode_utf8(&mut buf));
                self.caret_visible = true;
                self.ensure_caret_visible(ctx.theme);
                EventOutcome::CONSUMED
            }
            _ => scroll_res,
        }
    }

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, focused: bool) {
        if self.bounds.is_empty() {
            return;
        }
        let font = theme.font_mono();
        let line_h = (font.line_height() + 4) as i32;
        let gutter_w = self.gutter_width();
        let sel = self.selection_range();
        let (cur_line_1, cur_col_1) = self.cursor_line_col();
        let spans = self.line_spans();

        self.scroll.render_with(renderer, theme, |r, origin, vp| {
            // Editor background
            r.fill_rect(vp, theme.input_bg);

            // Line-number gutter background
            if self.show_line_numbers {
                let gutter_rect = Rect::new(vp.x, vp.y, gutter_w as u32, vp.height);
                r.fill_rect(gutter_rect, theme.surface_alt);
                r.fill_rect(
                    Rect::new(vp.x + gutter_w - 1, vp.y, 1, vp.height),
                    theme.border,
                );
            }

            let text_x = origin.x + gutter_w + 6;
            for (idx, &(line_start, line_str)) in spans.iter().enumerate() {
                let y = origin.y + 6 + (idx as i32) * line_h;
                if y + line_h < vp.y {
                    continue;
                }
                if y > vp.bottom_i32() {
                    break;
                }

                // Subtle highlight on active line.
                if focused && idx + 1 == cur_line_1 {
                    r.fill_rect(
                        Rect::new(
                            vp.x + gutter_w,
                            y - 1,
                            vp.width.saturating_sub(gutter_w as u32),
                            line_h as u32,
                        ),
                        theme.accent.with_alpha(22),
                    );
                }

                // Selection highlight on this line.
                if let Some((sa, sb)) = sel {
                    let line_end = line_start + char_len(line_str);
                    if sb > line_start && sa <= line_end {
                        let local_a = sa.saturating_sub(line_start).min(char_len(line_str));
                        let local_b = sb.saturating_sub(line_start).min(char_len(line_str));
                        let x0 = x_offset_at_char(line_str, local_a, font);
                        let mut x1 = x_offset_at_char(line_str, local_b, font);
                        if sb > line_end {
                            x1 += 8.0; // Highlight trailing newline selection
                        }
                        let sel_r = Rect::new(
                            text_x + x0.round() as i32,
                            y,
                            (x1 - x0).round().max(3.0) as u32,
                            (line_h - 2).max(1) as u32,
                        );
                        r.fill_rect(sel_r, theme.selection_bg);
                    }
                }

                // Text clipped to right of gutter.
                let text_clip = Rect::new(
                    vp.x + gutter_w,
                    vp.y,
                    vp.width.saturating_sub(gutter_w as u32),
                    vp.height,
                );
                r.with_clip(text_clip, |r2| {
                    r2.draw_text(
                        Point::new(text_x, y + 1),
                        line_str,
                        font,
                        if self.enabled {
                            theme.text_primary
                        } else {
                            theme.text_disabled
                        },
                    );
                });

                // Line number in fixed gutter.
                if self.show_line_numbers {
                    let num = format!("{}", idx + 1);
                    let num_rect =
                        Rect::new(vp.x + 2, y, (gutter_w - 8).max(0) as u32, line_h as u32);
                    let num_col = if focused && idx + 1 == cur_line_1 {
                        theme.accent
                    } else {
                        theme.text_disabled
                    };
                    r.draw_text_in_rect(
                        num_rect,
                        &num,
                        TextAlign::Right,
                        VerticalAlign::Center,
                        theme.font_small().with_monospace(true),
                        num_col,
                    );
                }

                // Caret
                if focused && self.enabled && self.caret_visible && idx + 1 == cur_line_1 {
                    let cx = x_offset_at_char(line_str, cur_col_1 - 1, font);
                    let caret_r =
                        Rect::new(text_x + cx.round() as i32, y, 2, (line_h - 2).max(1) as u32);
                    r.with_clip(text_clip, |r2| {
                        r2.fill_rect(caret_r, theme.accent);
                    });
                }
            }
        });

        if focused && self.enabled {
            draw_focus_ring(renderer, self.bounds, 2.0, theme);
        }
    }
}
