#![cfg(windows)]

use oxide_gui::prelude::*;
use std::ffi::c_void;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

type Hwnd = *mut c_void;
const WM_SYSCOMMAND: u32 = 0x0112;
const WM_CLOSE: u32 = 0x0010;
const SC_MAXIMIZE: usize = 0xf030;
const SC_RESTORE: usize = 0xf120;
const INITIAL: Size = Size::new(640, 360);
const WAIT: Duration = Duration::from_secs(3);

#[link(name = "user32")]
extern "system" {
    fn FindWindowW(class_name: *const u16, title: *const u16) -> Hwnd;
    fn PostMessageW(hwnd: Hwnd, message: u32, wparam: usize, lparam: isize) -> i32;
}

struct Probe(Sender<Size>);

impl AppHandler for Probe {
    fn on_event(&mut self, event: &Event, control: &mut AppControl<'_>) {
        if matches!(event, Event::Tick { elapsed_ms } if *elapsed_ms >= 9000) {
            control.request_exit();
        }
    }

    fn on_render(&mut self, renderer: &mut Renderer<'_>, control: &mut AppControl<'_>) {
        renderer.clear(Color::WHITE);
        let _ = self.0.send(control.window_size());
    }
}

fn wait_for_frame(rx: &Receiver<Size>, matches: impl Fn(Size) -> bool) -> Result<(), String> {
    let deadline = Instant::now() + WAIT;
    loop {
        let frame = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|error| error.to_string())?;
        if matches(frame) {
            return Ok(());
        }
    }
}

#[test]
fn title_bar_maximize_and_restore_render_at_the_new_client_size() {
    let title = format!("OxideGUI native resize probe ({})", std::process::id());
    let wide: Vec<_> = title.encode_utf16().chain([0]).collect();
    let (tx, rx) = mpsc::channel();
    let controller = thread::spawn(move || {
        wait_for_frame(&rx, |size| size == INITIAL).map_err(|e| format!("initial frame: {e}"))?;
        // SAFETY: Null class means any class; title is NUL-terminated and unique to this probe.
        let hwnd = unsafe { FindWindowW(std::ptr::null(), wide.as_ptr()) };
        if hwnd.is_null() {
            return Err("could not find the probe window".into());
        }
        let post = |message, command| {
            // SAFETY: The handle targets our probe window. The commands contain no pointers.
            if unsafe { PostMessageW(hwnd, message, command, 0) } == 0 {
                Err(format!("could not post message {message:#x}"))
            } else {
                Ok(())
            }
        };
        let result = (|| {
            // Use the same Win32 system commands as the title-bar buttons.
            post(WM_SYSCOMMAND, SC_MAXIMIZE)?;
            wait_for_frame(&rx, |size| size.width > INITIAL.width)
                .map_err(|e| format!("maximized frame: {e}"))?;
            post(WM_SYSCOMMAND, SC_RESTORE)?;
            wait_for_frame(&rx, |size| size == INITIAL).map_err(|e| format!("restored frame: {e}"))
        })();
        let _ = post(WM_CLOSE, 0);
        result
    });

    run_app(
        WindowConfig {
            title,
            width: INITIAL.width,
            height: INITIAL.height,
            min_width: 320,
            min_height: 240,
            resizable: true,
            tick_interval_ms: 50,
        },
        Probe(tx),
    )
    .unwrap();
    controller.join().unwrap().unwrap();
}
