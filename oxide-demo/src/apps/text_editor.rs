//! Functional Text Editor application supporting typing, deleting, selection,
//! clipboard operations, and real plain-text file loading & saving.

use std::fs;
use std::path::PathBuf;

use oxide_gui::prelude::*;

pub struct TextEditorApp {
    pub path_input: TextInput,
    pub btn_new: Button,
    pub btn_open: Button,
    pub btn_save: Button,
    pub editor: TextArea,
    pub status: String,
    pub dirty: bool,
    pub request_discard_modal: bool,
}

impl TextEditorApp {
    pub fn new(initial_file: PathBuf) -> Self {
        let path_str = initial_file.to_string_lossy().to_string();
        let (initial_text, status) = match fs::read_to_string(&initial_file) {
            Ok(content) => (
                content,
                format!(
                    "Loaded {}",
                    initial_file
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                ),
            ),
            Err(err) => (
                String::new(),
                format!("Ready (could not read initial file: {})", err),
            ),
        };

        Self {
            path_input: TextInput::new("Path to plain text file...")
                .with_text(path_str)
                .with_monospace(true),
            btn_new: Button::new("New")
                .with_variant(ButtonVariant::Secondary)
                .with_tooltip("Clear document buffer"),
            btn_open: Button::new("Open")
                .with_variant(ButtonVariant::Secondary)
                .with_tooltip("Load text file from path"),
            btn_save: Button::new("Save")
                .with_variant(ButtonVariant::Primary)
                .with_tooltip("Save document to path (Ctrl+S)"),
            editor: TextArea::new(initial_text),
            status,
            dirty: false,
            request_discard_modal: false,
        }
    }

    pub fn open_file(&mut self) {
        let path = self.path_input.text.trim().to_string();
        if path.is_empty() {
            self.status = String::from("Error: enter a file path to open.");
            return;
        }
        match fs::read_to_string(&path) {
            Ok(content) => {
                let bytes = content.len();
                self.editor.set_text(content);
                self.dirty = false;
                self.status = format!("Opened {} ({} bytes)", path, bytes);
            }
            Err(err) => {
                self.status = format!("Open failed: {}", err);
            }
        }
    }

    pub fn save_file(&mut self) {
        let path = self.path_input.text.trim().to_string();
        if path.is_empty() {
            self.status = String::from("Error: enter a file path to save.");
            return;
        }
        match fs::write(&path, self.editor.text()) {
            Ok(()) => {
                let bytes = self.editor.text().len();
                self.dirty = false;
                self.status = format!("Saved {} bytes to {}", bytes, path);
            }
            Err(err) => {
                self.status = format!("Save failed: {}", err);
            }
        }
    }

    pub fn clear_document(&mut self) {
        self.editor.set_text("");
        self.dirty = false;
        self.status = String::from("New empty document");
    }

    fn layout(&mut self, client: Rect) {
        let pad = 8i32;
        let toolbar_h = 32u32;
        let status_h = 24u32;

        let toolbar_r = Rect::new(
            client.x + pad,
            client.y + pad,
            client.width.saturating_sub((pad * 2) as u32),
            toolbar_h,
        );
        let row = FlexLayout::horizontal().spacing(6).compute(
            toolbar_r,
            &[
                SizeConstraint::flex(1.0).height(toolbar_h),
                SizeConstraint::fixed(58, toolbar_h),
                SizeConstraint::fixed(64, toolbar_h),
                SizeConstraint::fixed(64, toolbar_h),
            ],
        );
        self.path_input.set_bounds(row[0]);
        self.btn_new.set_bounds(row[1]);
        self.btn_open.set_bounds(row[2]);
        self.btn_save.set_bounds(row[3]);

        let editor_y = client.y + pad + toolbar_h as i32 + 8;
        let editor_h = client
            .height
            .saturating_sub((pad * 2) as u32 + toolbar_h + 8 + status_h + 6);
        self.editor.set_bounds(Rect::new(
            client.x + pad,
            editor_y,
            client.width.saturating_sub((pad * 2) as u32),
            editor_h,
        ));
    }

    pub fn focusable_ids(&self) -> Vec<WidgetId> {
        vec![
            self.path_input.id(),
            self.btn_new.id(),
            self.btn_open.id(),
            self.btn_save.id(),
            self.editor.id(),
        ]
    }

    pub fn handle_event(
        &mut self,
        event: &Event,
        client: Rect,
        ctx: &mut WidgetContext<'_>,
        window_active: bool,
    ) -> EventOutcome {
        self.layout(client);
        let mut out = EventOutcome::IGNORED;

        // Ctrl+S shortcut to save directly.
        if window_active {
            if let Event::KeyDown {
                key: KeyCode::Char('s'),
                modifiers,
                ..
            } = event
            {
                if modifiers.ctrl {
                    self.save_file();
                    return EventOutcome::CONSUMED;
                }
            }
        }

        out.merge(self.path_input.handle_event(event, ctx));
        if self.path_input.take_submitted() {
            self.open_file();
            out.consumed = true;
            out.redraw = true;
        }

        out.merge(self.btn_new.handle_event(event, ctx));
        if self.btn_new.take_clicked() {
            if self.dirty {
                self.request_discard_modal = true;
            } else {
                self.clear_document();
            }
            out.consumed = true;
            out.redraw = true;
        }

        out.merge(self.btn_open.handle_event(event, ctx));
        if self.btn_open.take_clicked() {
            self.open_file();
            out.consumed = true;
            out.redraw = true;
        }

        out.merge(self.btn_save.handle_event(event, ctx));
        if self.btn_save.take_clicked() {
            self.save_file();
            out.consumed = true;
            out.redraw = true;
        }

        if !out.consumed {
            out.merge(self.editor.handle_event(event, ctx));
            if self.editor.take_changed() {
                self.dirty = true;
            }
        }

        out
    }

    pub fn render(
        &mut self,
        renderer: &mut Renderer<'_>,
        client: Rect,
        theme: &Theme,
        focus: &FocusManager,
    ) {
        self.layout(client);
        self.path_input
            .render(renderer, theme, focus.is_focused(self.path_input.id()));
        self.btn_new
            .render(renderer, theme, focus.is_focused(self.btn_new.id()));
        self.btn_open
            .render(renderer, theme, focus.is_focused(self.btn_open.id()));
        self.btn_save
            .render(renderer, theme, focus.is_focused(self.btn_save.id()));
        self.editor
            .render(renderer, theme, focus.is_focused(self.editor.id()));

        // Status bar at bottom
        let status_h = 24u32;
        let status_r = Rect::new(
            client.x,
            client.bottom_i32() - status_h as i32,
            client.width,
            status_h,
        );
        renderer.fill_rect(status_r, theme.surface_alt);
        renderer.fill_rect(
            Rect::new(status_r.x, status_r.y, status_r.width, 1),
            theme.border,
        );

        let left_status = if self.dirty {
            format!("* {}", self.status)
        } else {
            self.status.clone()
        };
        let (ln, col) = self.editor.cursor_line_col();
        let right_stats = format!(
            "Ln {}, Col {}  |  {} lines  |  {} words  |  {} chars",
            ln,
            col,
            self.editor.line_count(),
            self.editor.word_count(),
            self.editor.char_count()
        );
        renderer.draw_text_in_rect(
            Rect::new(
                status_r.x + 10,
                status_r.y,
                status_r.width / 2,
                status_r.height,
            ),
            &left_status,
            TextAlign::Left,
            VerticalAlign::Center,
            theme.font_small(),
            if self.dirty {
                theme.warning
            } else {
                theme.text_secondary
            },
        );
        renderer.draw_text_in_rect(
            Rect::new(
                status_r.x + (status_r.width / 2) as i32,
                status_r.y,
                (status_r.width / 2).saturating_sub(10),
                status_r.height,
            ),
            &right_stats,
            TextAlign::Right,
            VerticalAlign::Center,
            theme.font_small().with_monospace(true),
            theme.text_secondary,
        );
    }
}
