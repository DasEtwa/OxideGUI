//! Functional Calculator application supporting buttons and keyboard arithmetic.

use oxide_gui::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
}

impl Op {
    fn symbol(self) -> &'static str {
        match self {
            Op::Add => "+",
            Op::Sub => "-",
            Op::Mul => "\u{00D7}",
            Op::Div => "\u{00F7}",
        }
    }
}

pub struct CalculatorApp {
    display: String,
    expression: String,
    accumulator: Option<f64>,
    pending_op: Option<Op>,
    reset_on_digit: bool,
    error_state: bool,
    buttons: Vec<(&'static str, Button)>,
    last_bounds: Rect,
}

impl CalculatorApp {
    pub fn new() -> Self {
        let specs: [(&'static str, ButtonVariant); 20] = [
            ("C", ButtonVariant::Danger),
            ("CE", ButtonVariant::Secondary),
            ("<-", ButtonVariant::Secondary),
            ("/", ButtonVariant::Primary),
            ("7", ButtonVariant::Secondary),
            ("8", ButtonVariant::Secondary),
            ("9", ButtonVariant::Secondary),
            ("*", ButtonVariant::Primary),
            ("4", ButtonVariant::Secondary),
            ("5", ButtonVariant::Secondary),
            ("6", ButtonVariant::Secondary),
            ("-", ButtonVariant::Primary),
            ("1", ButtonVariant::Secondary),
            ("2", ButtonVariant::Secondary),
            ("3", ButtonVariant::Secondary),
            ("+", ButtonVariant::Primary),
            ("+/-", ButtonVariant::Secondary),
            ("0", ButtonVariant::Secondary),
            (".", ButtonVariant::Secondary),
            ("=", ButtonVariant::Success),
        ];

        let buttons = specs
            .into_iter()
            .map(|(key, variant)| {
                let label = match key {
                    "*" => "\u{00D7}",
                    "/" => "\u{00F7}",
                    "<-" => "\u{2190}",
                    other => other,
                };
                (key, Button::new(label).with_variant(variant))
            })
            .collect();

        Self {
            display: String::from("0"),
            expression: String::new(),
            accumulator: None,
            pending_op: None,
            reset_on_digit: false,
            error_state: false,
            buttons,
            last_bounds: Rect::ZERO,
        }
    }

    #[cfg(test)]
    pub fn display_value(&self) -> &str {
        &self.display
    }

    fn format_number(val: f64) -> String {
        if !val.is_finite() {
            return String::from("Error");
        }
        let rounded = if val.abs() < 1e-12 { 0.0 } else { val };
        if rounded.fract().abs() < 1e-10 && rounded.abs() < 1e14 {
            format!("{}", rounded as i64)
        } else {
            let s = format!("{:.10}", rounded);
            let trimmed = s.trim_end_matches('0').trim_end_matches('.');
            if trimmed.is_empty() || trimmed == "-0" {
                String::from("0")
            } else {
                trimmed.to_string()
            }
        }
    }

    fn current_value(&self) -> f64 {
        self.display.parse::<f64>().unwrap_or(0.0)
    }

    pub fn press_key(&mut self, token: &str) {
        if self.error_state && token != "C" && token != "CE" {
            self.clear_all();
        }
        match token {
            "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => {
                if self.reset_on_digit || self.display == "0" {
                    self.display = token.to_string();
                    self.reset_on_digit = false;
                } else if self.display.len() < 16 {
                    self.display.push_str(token);
                }
            }
            "." => {
                if self.reset_on_digit {
                    self.display = String::from("0.");
                    self.reset_on_digit = false;
                } else if !self.display.contains('.') && self.display.len() < 16 {
                    self.display.push('.');
                }
            }
            "+/-" => {
                if self.display != "0" {
                    if self.display.starts_with('-') {
                        self.display.remove(0);
                    } else {
                        self.display.insert(0, '-');
                    }
                }
            }
            "<-" => {
                if !self.reset_on_digit {
                    self.display.pop();
                    if self.display.is_empty() || self.display == "-" {
                        self.display = String::from("0");
                    }
                }
            }
            "CE" => {
                self.display = String::from("0");
                self.error_state = false;
            }
            "C" => self.clear_all(),
            "+" => self.apply_operator(Op::Add),
            "-" => self.apply_operator(Op::Sub),
            "*" => self.apply_operator(Op::Mul),
            "/" => self.apply_operator(Op::Div),
            "=" => self.evaluate(),
            _ => {}
        }
    }

    fn clear_all(&mut self) {
        self.display = String::from("0");
        self.expression.clear();
        self.accumulator = None;
        self.pending_op = None;
        self.reset_on_digit = false;
        self.error_state = false;
    }

    fn apply_operator(&mut self, op: Op) {
        let cur = self.current_value();
        if let (Some(acc), Some(prev_op)) = (self.accumulator, self.pending_op) {
            if !self.reset_on_digit {
                match Self::compute(acc, cur, prev_op) {
                    Some(res) => {
                        self.accumulator = Some(res);
                        self.display = Self::format_number(res);
                    }
                    None => {
                        self.display = String::from("Cannot divide by 0");
                        self.expression.clear();
                        self.accumulator = None;
                        self.pending_op = None;
                        self.error_state = true;
                        return;
                    }
                }
            }
        } else {
            self.accumulator = Some(cur);
        }
        self.pending_op = Some(op);
        let acc_val = self.accumulator.unwrap_or(0.0);
        self.expression = format!("{} {}", Self::format_number(acc_val), op.symbol());
        self.reset_on_digit = true;
    }

    fn evaluate(&mut self) {
        let (Some(acc), Some(op)) = (self.accumulator, self.pending_op) else {
            return;
        };
        let rhs = self.current_value();
        self.expression = format!(
            "{} {} {} =",
            Self::format_number(acc),
            op.symbol(),
            Self::format_number(rhs)
        );
        match Self::compute(acc, rhs, op) {
            Some(res) => {
                self.display = Self::format_number(res);
                self.accumulator = None;
                self.pending_op = None;
                self.reset_on_digit = true;
            }
            None => {
                self.display = String::from("Cannot divide by 0");
                self.accumulator = None;
                self.pending_op = None;
                self.error_state = true;
                self.reset_on_digit = true;
            }
        }
    }

    fn compute(a: f64, b: f64, op: Op) -> Option<f64> {
        match op {
            Op::Add => Some(a + b),
            Op::Sub => Some(a - b),
            Op::Mul => Some(a * b),
            Op::Div => {
                if b.abs() < f64::EPSILON {
                    None
                } else {
                    Some(a / b)
                }
            }
        }
    }

    fn layout(&mut self, client: Rect) {
        if client == self.last_bounds {
            return;
        }
        self.last_bounds = client;
        let pad = 12i32;
        let display_h = 84i32;
        let grid_rect = Rect::new(
            client.x + pad,
            client.y + pad + display_h + 10,
            client.width.saturating_sub((pad * 2) as u32),
            client
                .height
                .saturating_sub((pad * 2 + display_h + 10) as u32),
        );
        let rects = GridLayout::new(4)
            .gap(8, 8)
            .compute(grid_rect, self.buttons.len());
        for ((_, btn), r) in self.buttons.iter_mut().zip(rects) {
            btn.set_bounds(r);
        }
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

        // Keyboard shortcuts when Calculator window is active.
        if window_active {
            match *event {
                Event::KeyDown { key, modifiers, .. } if !modifiers.ctrl && !modifiers.alt => {
                    let mapped = match key {
                        KeyCode::Digit(d) | KeyCode::Numpad(d) => {
                            let s = match d {
                                0 => "0",
                                1 => "1",
                                2 => "2",
                                3 => "3",
                                4 => "4",
                                5 => "5",
                                6 => "6",
                                7 => "7",
                                8 => "8",
                                _ => "9",
                            };
                            Some(s)
                        }
                        KeyCode::Plus => Some("+"),
                        KeyCode::Minus => Some("-"),
                        KeyCode::Multiply => Some("*"),
                        KeyCode::Divide | KeyCode::Slash => Some("/"),
                        KeyCode::Period => Some("."),
                        KeyCode::Enter | KeyCode::Equals => Some("="),
                        KeyCode::Backspace => Some("<-"),
                        KeyCode::Escape => Some("C"),
                        _ => None,
                    };
                    if let Some(tok) = mapped {
                        self.press_key(tok);
                        return EventOutcome::CONSUMED;
                    }
                }
                Event::CharInput { ch, modifiers } if !modifiers.ctrl && !modifiers.alt => {
                    let mapped = match ch {
                        '+' => Some("+"),
                        '*' => Some("*"),
                        '/' => Some("/"),
                        '-' => Some("-"),
                        '=' => Some("="),
                        '.' => Some("."),
                        _ => None,
                    };
                    if let Some(tok) = mapped {
                        self.press_key(tok);
                        return EventOutcome::CONSUMED;
                    }
                }
                _ => {}
            }
        }

        let mut clicked_tok: Option<&'static str> = None;
        for (tok, btn) in &mut self.buttons {
            let res = btn.handle_event(event, ctx);
            out.merge(res);
            if btn.take_clicked() {
                clicked_tok = Some(*tok);
            }
        }
        if let Some(tok) = clicked_tok {
            self.press_key(tok);
            out.consumed = true;
            out.redraw = true;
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
        let pad = 12i32;
        let disp_rect = Rect::new(
            client.x + pad,
            client.y + pad,
            client.width.saturating_sub((pad * 2) as u32),
            84,
        );
        renderer.fill_rounded_rect(disp_rect, theme.border_radius, theme.input_bg);
        renderer.stroke_rounded_rect(disp_rect, theme.border_radius, theme.border_strong, 1.0);

        // Expression line
        let expr_rect = Rect::new(
            disp_rect.x + 12,
            disp_rect.y + 8,
            disp_rect.width.saturating_sub(24),
            24,
        );
        renderer.draw_text_in_rect(
            expr_rect,
            &self.expression,
            TextAlign::Right,
            VerticalAlign::Center,
            theme.font_small().with_monospace(true),
            theme.text_secondary,
        );

        // Main numeric display
        let val_rect = Rect::new(
            disp_rect.x + 12,
            disp_rect.y + 32,
            disp_rect.width.saturating_sub(24),
            46,
        );
        let val_scale = if self.display.len() > 12 { 1.35 } else { 1.9 };
        renderer.draw_text_in_rect(
            val_rect,
            &self.display,
            TextAlign::Right,
            VerticalAlign::Center,
            FontStyle::bold().with_monospace(true).with_scale(val_scale),
            if self.error_state {
                theme.danger
            } else {
                theme.text_primary
            },
        );

        for (_, btn) in &self.buttons {
            btn.render(renderer, theme, focus.is_focused(btn.id()));
        }
    }
}
