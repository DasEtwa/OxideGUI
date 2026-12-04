//! Native Win32 platform backend implemented via direct FFI to `user32`, `gdi32`, and `kernel32`.
//!
//! All `unsafe` operations in OxideGUI are confined to this file and individually documented.

#![allow(non_snake_case, non_camel_case_types, clippy::upper_case_acronyms)]

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr;
use std::time::Instant;

use crate::event::{CursorIcon, Event, KeyCode, LocalTime, Modifiers, MouseButton};
use crate::framebuffer::Framebuffer;
use crate::math::{validate_dimensions, Point, Rect, Size, MAX_LONG_EDGE, MAX_SHORT_EDGE};
use crate::platform::{
    AppControl, AppHandler, PlatformBackend, PlatformError, PlatformServices, WindowConfig,
};
use crate::queue::BoundedEventQueue;
use crate::resource::ProcessMetrics;

// ---- Win32 FFI types & constants ----

type HWND = *mut c_void;
type HANDLE = *mut c_void;
type HINSTANCE = *mut c_void;
type HMODULE = *mut c_void;
type FARPROC = *const c_void;
type HICON = *mut c_void;
type HCURSOR = *mut c_void;
type HBRUSH = *mut c_void;
type HDC = *mut c_void;
type HGLOBAL = *mut c_void;
type HMENU = *mut c_void;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;
type BOOL = i32;
type UINT = u32;
type DWORD = u32;
type WORD = u16;
type LONG = i32;
type ATOM = u16;

type WNDPROC = unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT;

const CS_VREDRAW: UINT = 0x0001;
const CS_HREDRAW: UINT = 0x0002;
const CS_OWNDC: UINT = 0x0020;

const WS_OVERLAPPED: DWORD = 0x0000_0000;
const WS_CAPTION: DWORD = 0x00C0_0000;
const WS_SYSMENU: DWORD = 0x0008_0000;
const WS_THICKFRAME: DWORD = 0x0004_0000;
const WS_MINIMIZEBOX: DWORD = 0x0002_0000;
const WS_MAXIMIZEBOX: DWORD = 0x0001_0000;
const WS_OVERLAPPEDWINDOW: DWORD =
    WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
const WS_FIXEDWINDOW: DWORD = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;

const CW_USEDEFAULT: i32 = -2147483648i32;
const SW_SHOW: i32 = 5;
const GWLP_USERDATA: i32 = -21;
const SWP_NOMOVE: UINT = 0x0002;
const SWP_NOZORDER: UINT = 0x0004;
const SWP_NOACTIVATE: UINT = 0x0010;

const WM_NCCREATE: UINT = 0x0081;
const WM_NCDESTROY: UINT = 0x0082;
const WM_DESTROY: UINT = 0x0002;
const WM_SIZE: UINT = 0x0005;
const WM_SETFOCUS: UINT = 0x0007;
const WM_KILLFOCUS: UINT = 0x0008;
const WM_PAINT: UINT = 0x000F;
const WM_CLOSE: UINT = 0x0010;
const WM_ERASEBKGND: UINT = 0x0014;
const WM_SHOWWINDOW: UINT = 0x0018;
const WM_SETCURSOR: UINT = 0x0020;
const WM_GETMINMAXINFO: UINT = 0x0024;
const WM_KEYDOWN: UINT = 0x0100;
const WM_KEYUP: UINT = 0x0101;
const WM_CHAR: UINT = 0x0102;
const WM_SYSKEYDOWN: UINT = 0x0104;
const WM_SYSKEYUP: UINT = 0x0105;
const WM_TIMER: UINT = 0x0113;
const WM_MOUSEMOVE: UINT = 0x0200;
const WM_LBUTTONDOWN: UINT = 0x0201;
const WM_LBUTTONUP: UINT = 0x0202;
const WM_RBUTTONDOWN: UINT = 0x0204;
const WM_RBUTTONUP: UINT = 0x0205;
const WM_MBUTTONDOWN: UINT = 0x0207;
const WM_MBUTTONUP: UINT = 0x0208;
const WM_MOUSEWHEEL: UINT = 0x020A;
const WM_MOUSEHWHEEL: UINT = 0x020E;
const WM_CAPTURECHANGED: UINT = 0x0215;

const HTCLIENT: isize = 1;
const SIZE_MINIMIZED: usize = 1;
const TIMER_ID: usize = 1;
const ANIMATION_TICK_INTERVAL_MS: u32 = 16;
const GR_GDIOBJECTS: DWORD = 0;
const GR_USEROBJECTS: DWORD = 1;
const TH32CS_SNAPPROCESS: DWORD = 0x0000_0002;
const INVALID_HANDLE_VALUE: HANDLE = (-1isize) as HANDLE;

const BI_RGB: DWORD = 0;
const DIB_RGB_COLORS: UINT = 0;

const CF_UNICODETEXT: UINT = 13;
const GMEM_MOVEABLE: UINT = 0x0002;

const IDC_ARROW: usize = 32512;
const IDC_IBEAM: usize = 32513;
const IDC_SIZENWSE: usize = 32642;
const IDC_SIZENESW: usize = 32643;
const IDC_SIZEWE: usize = 32644;
const IDC_SIZENS: usize = 32645;
const IDC_SIZEALL: usize = 32646;
const IDC_NO: usize = 32648;
const IDC_HAND: usize = 32649;

const VK_BACK: u32 = 0x08;
const VK_TAB: u32 = 0x09;
const VK_RETURN: u32 = 0x0D;
const VK_SHIFT: u32 = 0x10;
const VK_CONTROL: u32 = 0x11;
const VK_MENU: u32 = 0x12;
const VK_ESCAPE: u32 = 0x1B;
const VK_SPACE: u32 = 0x20;
const VK_PRIOR: u32 = 0x21;
const VK_NEXT: u32 = 0x22;
const VK_END: u32 = 0x23;
const VK_HOME: u32 = 0x24;
const VK_LEFT: u32 = 0x25;
const VK_UP: u32 = 0x26;
const VK_RIGHT: u32 = 0x27;
const VK_DOWN: u32 = 0x28;
const VK_DELETE: u32 = 0x2E;
const VK_NUMPAD0: u32 = 0x60;
const VK_NUMPAD9: u32 = 0x69;
const VK_MULTIPLY: u32 = 0x6A;
const VK_ADD: u32 = 0x6B;
const VK_SUBTRACT: u32 = 0x6D;
const VK_DECIMAL: u32 = 0x6E;
const VK_DIVIDE: u32 = 0x6F;
const VK_F1: u32 = 0x70;
const VK_F12: u32 = 0x7B;
const VK_OEM_PLUS: u32 = 0xBB;
const VK_OEM_COMMA: u32 = 0xBC;
const VK_OEM_MINUS: u32 = 0xBD;
const VK_OEM_PERIOD: u32 = 0xBE;
const VK_OEM_2: u32 = 0xBF;

#[repr(C)]
struct WNDCLASSEXW {
    cbSize: UINT,
    style: UINT,
    lpfnWndProc: Option<WNDPROC>,
    cbClsExtra: i32,
    cbWndExtra: i32,
    hInstance: HINSTANCE,
    hIcon: HICON,
    hCursor: HCURSOR,
    hbrBackground: HBRUSH,
    lpszMenuName: *const u16,
    lpszClassName: *const u16,
    hIconSm: HICON,
}

#[repr(C)]
struct RECT {
    left: LONG,
    top: LONG,
    right: LONG,
    bottom: LONG,
}

#[repr(C)]
struct POINT {
    x: LONG,
    y: LONG,
}

#[repr(C)]
struct MINMAXINFO {
    ptReserved: POINT,
    ptMaxSize: POINT,
    ptMaxPosition: POINT,
    ptMinTrackSize: POINT,
    ptMaxTrackSize: POINT,
}

#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: UINT,
    wParam: WPARAM,
    lParam: LPARAM,
    time: DWORD,
    pt: POINT,
}

#[repr(C)]
struct PAINTSTRUCT {
    hdc: HDC,
    fErase: BOOL,
    rcPaint: RECT,
    fRestore: BOOL,
    fIncUpdate: BOOL,
    rgbReserved: [u8; 32],
}

#[repr(C)]
struct CREATESTRUCTW {
    lpCreateParams: *mut c_void,
    hInstance: HINSTANCE,
    hMenu: HMENU,
    hwndParent: HWND,
    cy: i32,
    cx: i32,
    y: i32,
    x: i32,
    style: LONG,
    lpszName: *const u16,
    lpszClass: *const u16,
    dwExStyle: DWORD,
}

#[repr(C)]
struct BITMAPINFOHEADER {
    biSize: DWORD,
    biWidth: LONG,
    biHeight: LONG,
    biPlanes: WORD,
    biBitCount: WORD,
    biCompression: DWORD,
    biSizeImage: DWORD,
    biXPelsPerMeter: LONG,
    biYPelsPerMeter: LONG,
    biClrUsed: DWORD,
    biClrImportant: DWORD,
}

#[repr(C)]
struct RGBQUAD {
    rgbBlue: u8,
    rgbGreen: u8,
    rgbRed: u8,
    rgbReserved: u8,
}

#[repr(C)]
struct BITMAPINFO {
    bmiHeader: BITMAPINFOHEADER,
    bmiColors: [RGBQUAD; 1],
}

#[repr(C)]
struct SYSTEMTIME {
    wYear: WORD,
    wMonth: WORD,
    wDayOfWeek: WORD,
    wDay: WORD,
    wHour: WORD,
    wMinute: WORD,
    wSecond: WORD,
    wMilliseconds: WORD,
}

#[repr(C)]
struct PROCESS_MEMORY_COUNTERS_EX {
    cb: DWORD,
    PageFaultCount: DWORD,
    PeakWorkingSetSize: usize,
    WorkingSetSize: usize,
    QuotaPeakPagedPoolUsage: usize,
    QuotaPagedPoolUsage: usize,
    QuotaPeakNonPagedPoolUsage: usize,
    QuotaNonPagedPoolUsage: usize,
    PagefileUsage: usize,
    PeakPagefileUsage: usize,
    PrivateUsage: usize,
}

#[repr(C)]
struct PROCESSENTRY32W {
    dwSize: DWORD,
    cntUsage: DWORD,
    th32ProcessID: DWORD,
    th32DefaultHeapID: usize,
    th32ModuleID: DWORD,
    cntThreads: DWORD,
    th32ParentProcessID: DWORD,
    pcPriClassBase: LONG,
    dwFlags: DWORD,
    szExeFile: [u16; 260],
}

type GetProcessMemoryInfoFn =
    unsafe extern "system" fn(HANDLE, *mut PROCESS_MEMORY_COUNTERS_EX, DWORD) -> BOOL;

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(lpModuleName: *const u16) -> HMODULE;
    fn GetProcAddress(hModule: HMODULE, lpProcName: *const u8) -> FARPROC;
    fn GetCurrentProcess() -> HANDLE;
    fn GetCurrentProcessId() -> DWORD;
    fn GetProcessHandleCount(hProcess: HANDLE, pdwHandleCount: *mut DWORD) -> BOOL;
    fn CreateToolhelp32Snapshot(dwFlags: DWORD, th32ProcessID: DWORD) -> HANDLE;
    fn Process32FirstW(hSnapshot: HANDLE, lppe: *mut PROCESSENTRY32W) -> BOOL;
    fn Process32NextW(hSnapshot: HANDLE, lppe: *mut PROCESSENTRY32W) -> BOOL;
    fn CloseHandle(hObject: HANDLE) -> BOOL;
    fn GetLocalTime(lpSystemTime: *mut SYSTEMTIME);
    fn GlobalAlloc(uFlags: UINT, dwBytes: usize) -> HGLOBAL;
    fn GlobalLock(hMem: HGLOBAL) -> *mut c_void;
    fn GlobalUnlock(hMem: HGLOBAL) -> BOOL;
    fn GlobalFree(hMem: HGLOBAL) -> HGLOBAL;
    fn GlobalSize(hMem: HGLOBAL) -> usize;
}

#[link(name = "user32")]
extern "system" {
    fn SetProcessDPIAware() -> BOOL;
    fn RegisterClassExW(lpwcx: *const WNDCLASSEXW) -> ATOM;
    fn UnregisterClassW(lpClassName: *const u16, hInstance: HINSTANCE) -> BOOL;
    fn AdjustWindowRectEx(lpRect: *mut RECT, dwStyle: DWORD, bMenu: BOOL, dwExStyle: DWORD)
        -> BOOL;
    fn CreateWindowExW(
        dwExStyle: DWORD,
        lpClassName: *const u16,
        lpWindowName: *const u16,
        dwStyle: DWORD,
        X: i32,
        Y: i32,
        nWidth: i32,
        nHeight: i32,
        hWndParent: HWND,
        hMenu: HMENU,
        hInstance: HINSTANCE,
        lpParam: *mut c_void,
    ) -> HWND;
    fn ShowWindow(hWnd: HWND, nCmdShow: i32) -> BOOL;
    fn UpdateWindow(hWnd: HWND) -> BOOL;
    fn SetWindowPos(
        hWnd: HWND,
        hWndInsertAfter: HWND,
        X: i32,
        Y: i32,
        cx: i32,
        cy: i32,
        uFlags: UINT,
    ) -> BOOL;
    fn DestroyWindow(hWnd: HWND) -> BOOL;
    fn PostQuitMessage(nExitCode: i32);
    fn DefWindowProcW(hWnd: HWND, Msg: UINT, wParam: WPARAM, lParam: LPARAM) -> LRESULT;
    fn GetMessageW(lpMsg: *mut MSG, hWnd: HWND, wMsgFilterMin: UINT, wMsgFilterMax: UINT) -> BOOL;
    fn TranslateMessage(lpMsg: *const MSG) -> BOOL;
    fn DispatchMessageW(lpMsg: *const MSG) -> LRESULT;
    fn BeginPaint(hWnd: HWND, lpPaint: *mut PAINTSTRUCT) -> HDC;
    fn EndPaint(hWnd: HWND, lpPaint: *const PAINTSTRUCT) -> BOOL;
    fn InvalidateRect(hWnd: HWND, lpRect: *const RECT, bErase: BOOL) -> BOOL;
    fn SetWindowTextW(hWnd: HWND, lpString: *const u16) -> BOOL;
    fn LoadCursorW(hInstance: HINSTANCE, lpCursorName: *const u16) -> HCURSOR;
    fn SetCursor(hCursor: HCURSOR) -> HCURSOR;
    fn SetCapture(hWnd: HWND) -> HWND;
    fn ReleaseCapture() -> BOOL;
    fn SetTimer(hWnd: HWND, nIDEvent: usize, uElapse: UINT, lpTimerFunc: *const c_void) -> usize;
    fn KillTimer(hWnd: HWND, uIDEvent: usize) -> BOOL;
    fn GetKeyState(nVirtKey: i32) -> i16;
    fn GetDoubleClickTime() -> UINT;
    fn GetGuiResources(hProcess: HANDLE, uiFlags: DWORD) -> DWORD;
    fn ScreenToClient(hWnd: HWND, lpPoint: *mut POINT) -> BOOL;
    fn OpenClipboard(hWndNewOwner: HWND) -> BOOL;
    fn CloseClipboard() -> BOOL;
    fn EmptyClipboard() -> BOOL;
    fn GetClipboardData(uFormat: UINT) -> HGLOBAL;
    fn SetClipboardData(uFormat: UINT, hMem: HGLOBAL) -> HGLOBAL;
    #[cfg(target_pointer_width = "64")]
    fn SetWindowLongPtrW(hWnd: HWND, nIndex: i32, dwNewLong: isize) -> isize;
    #[cfg(target_pointer_width = "64")]
    fn GetWindowLongPtrW(hWnd: HWND, nIndex: i32) -> isize;
    #[cfg(target_pointer_width = "32")]
    fn SetWindowLongW(hWnd: HWND, nIndex: i32, dwNewLong: i32) -> i32;
    #[cfg(target_pointer_width = "32")]
    fn GetWindowLongW(hWnd: HWND, nIndex: i32) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn SetDIBitsToDevice(
        hdc: HDC,
        xDest: i32,
        yDest: i32,
        w: DWORD,
        h: DWORD,
        xSrc: i32,
        ySrc: i32,
        StartScan: UINT,
        cLines: UINT,
        lpvBits: *const c_void,
        lpbmi: *const BITMAPINFO,
        ColorUse: UINT,
    ) -> i32;
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn set_user_data(hwnd: HWND, data: isize) {
    // SAFETY: Caller passes a valid HWND and properly aligned pointer/integer for GWLP_USERDATA.
    #[cfg(target_pointer_width = "64")]
    {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, data);
    }
    #[cfg(target_pointer_width = "32")]
    {
        SetWindowLongW(hwnd, GWLP_USERDATA, data as i32);
    }
}

unsafe fn get_user_data(hwnd: HWND) -> isize {
    // SAFETY: Caller passes a valid HWND obtained from Win32 window procedure.
    #[cfg(target_pointer_width = "64")]
    {
        GetWindowLongPtrW(hwnd, GWLP_USERDATA)
    }
    #[cfg(target_pointer_width = "32")]
    {
        GetWindowLongW(hwnd, GWLP_USERDATA) as isize
    }
}

fn current_modifiers() -> Modifiers {
    // SAFETY: GetKeyState is a pure query of Win32 thread keyboard state taking virtual-key constants.
    unsafe {
        Modifiers {
            shift: (GetKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0,
            ctrl: (GetKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0,
            alt: (GetKeyState(VK_MENU as i32) as u16 & 0x8000) != 0,
        }
    }
}

fn map_virtual_key(vk: u32) -> KeyCode {
    match vk {
        VK_BACK => KeyCode::Backspace,
        VK_TAB => KeyCode::Tab,
        VK_RETURN => KeyCode::Enter,
        VK_SHIFT => KeyCode::Shift,
        VK_CONTROL => KeyCode::Control,
        VK_MENU => KeyCode::Alt,
        VK_ESCAPE => KeyCode::Escape,
        VK_SPACE => KeyCode::Space,
        VK_PRIOR => KeyCode::PageUp,
        VK_NEXT => KeyCode::PageDown,
        VK_END => KeyCode::End,
        VK_HOME => KeyCode::Home,
        VK_LEFT => KeyCode::Left,
        VK_UP => KeyCode::Up,
        VK_RIGHT => KeyCode::Right,
        VK_DOWN => KeyCode::Down,
        VK_DELETE => KeyCode::Delete,
        0x30..=0x39 => KeyCode::Digit((vk - 0x30) as u8),
        0x41..=0x5A => KeyCode::Char(((vk - 0x41) as u8 + b'a') as char),
        VK_NUMPAD0..=VK_NUMPAD9 => KeyCode::Numpad((vk - VK_NUMPAD0) as u8),
        VK_MULTIPLY => KeyCode::Multiply,
        VK_ADD => KeyCode::Plus,
        VK_SUBTRACT => KeyCode::Minus,
        VK_DECIMAL => KeyCode::Period,
        VK_DIVIDE => KeyCode::Divide,
        VK_F1..=VK_F12 => KeyCode::F((vk - VK_F1 + 1) as u8),
        VK_OEM_PLUS => KeyCode::Equals,
        VK_OEM_COMMA => KeyCode::Comma,
        VK_OEM_MINUS => KeyCode::Minus,
        VK_OEM_PERIOD => KeyCode::Period,
        VK_OEM_2 => KeyCode::Slash,
        other => KeyCode::Unknown(other),
    }
}

fn load_system_cursor(icon: CursorIcon) -> HCURSOR {
    let id = match icon {
        CursorIcon::Default => IDC_ARROW,
        CursorIcon::Pointer => IDC_HAND,
        CursorIcon::Text => IDC_IBEAM,
        CursorIcon::Move => IDC_SIZEALL,
        CursorIcon::ResizeNS => IDC_SIZENS,
        CursorIcon::ResizeEW => IDC_SIZEWE,
        CursorIcon::ResizeNWSE => IDC_SIZENWSE,
        CursorIcon::ResizeNESW => IDC_SIZENESW,
        CursorIcon::NotAllowed => IDC_NO,
    };
    // SAFETY: LoadCursorW with NULL hInstance and a predefined IDC_* resource ID is defined by Win32.
    unsafe { LoadCursorW(ptr::null_mut(), id as *const u16) }
}

fn extract_mouse_pos(lparam: LPARAM) -> Point {
    let x = (lparam & 0xFFFF) as i16 as i32;
    let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
    Point::new(x, y)
}

/// Win32 platform services providing native clipboard and real local wall-clock time.
struct Win32Services {
    hwnd: HWND,
}

impl PlatformServices for Win32Services {
    fn get_clipboard_text(&self) -> Option<String> {
        // SAFETY: Clipboard is opened, locked, copied into an owned Rust String, unlocked,
        // and closed cleanly on every code path without retaining any raw pointer.
        unsafe {
            if OpenClipboard(self.hwnd) == 0 {
                return None;
            }
            let result = (|| {
                let handle = GetClipboardData(CF_UNICODETEXT);
                if handle.is_null() {
                    return None;
                }
                let ptr = GlobalLock(handle) as *const u16;
                if ptr.is_null() {
                    return None;
                }
                // Bound UTF-16 scan both by GlobalSize(handle) and a 1 MiB safety cap so a
                // non-NUL-terminated clipboard block can never be read out of bounds.
                let max_units = (GlobalSize(handle) / std::mem::size_of::<u16>()).min(524_288);
                let mut len = 0usize;
                while len < max_units && *ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                let text = String::from_utf16_lossy(slice);
                GlobalUnlock(handle);
                Some(text)
            })();
            CloseClipboard();
            result
        }
    }

    fn set_clipboard_text(&mut self, text: &str) {
        let wide = to_wide_null(text);
        let Some(byte_len) = wide.len().checked_mul(std::mem::size_of::<u16>()) else {
            return;
        };
        // SAFETY: Allocates GMEM_MOVEABLE memory sized for UTF-16 + NUL, copies into it,
        // hands ownership to Win32 via SetClipboardData, and frees on failure.
        unsafe {
            if OpenClipboard(self.hwnd) == 0 {
                return;
            }
            if EmptyClipboard() != 0 {
                let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
                if !hmem.is_null() {
                    let dst = GlobalLock(hmem) as *mut u16;
                    if !dst.is_null() {
                        ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
                        GlobalUnlock(hmem);
                        if SetClipboardData(CF_UNICODETEXT, hmem).is_null() {
                            GlobalFree(hmem);
                        }
                    } else {
                        GlobalFree(hmem);
                    }
                }
            }
            CloseClipboard();
        }
    }

    fn local_time(&self) -> LocalTime {
        let mut st = SYSTEMTIME {
            wYear: 0,
            wMonth: 0,
            wDayOfWeek: 0,
            wDay: 0,
            wHour: 0,
            wMinute: 0,
            wSecond: 0,
            wMilliseconds: 0,
        };
        // SAFETY: Passing a valid mutable pointer to stack-allocated SYSTEMTIME.
        unsafe {
            GetLocalTime(&mut st);
        }
        LocalTime {
            year: st.wYear,
            month: st.wMonth as u8,
            day: st.wDay as u8,
            hour: st.wHour as u8,
            minute: st.wMinute as u8,
            second: st.wSecond as u8,
        }
    }
}

/// Queries native Windows process memory, handle, GDI/USER object, and thread counts
/// using isolated Win32 FFI (`kernel32` + `user32`).
pub fn query_windows_process_metrics() -> ProcessMetrics {
    let mut metrics = ProcessMetrics::default();

    // SAFETY: GetCurrentProcess returns a pseudo-handle that never needs closing.
    let hproc = unsafe { GetCurrentProcess() };

    // 1. Memory counters via kernel32!K32GetProcessMemoryInfo (standard since Windows 7).
    let k32_name = to_wide_null("kernel32.dll");
    // SAFETY: Queries already-loaded kernel32.dll for K32GetProcessMemoryInfo, checks for
    // non-null function pointer, and invokes it with a stack-allocated PROCESS_MEMORY_COUNTERS_EX.
    unsafe {
        let hmod = GetModuleHandleW(k32_name.as_ptr());
        if !hmod.is_null() {
            let proc_addr = GetProcAddress(hmod, c"K32GetProcessMemoryInfo".as_ptr().cast::<u8>());
            if !proc_addr.is_null() {
                let func: GetProcessMemoryInfoFn = std::mem::transmute(proc_addr);
                let mut pmc = PROCESS_MEMORY_COUNTERS_EX {
                    cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as DWORD,
                    PageFaultCount: 0,
                    PeakWorkingSetSize: 0,
                    WorkingSetSize: 0,
                    QuotaPeakPagedPoolUsage: 0,
                    QuotaPagedPoolUsage: 0,
                    QuotaPeakNonPagedPoolUsage: 0,
                    QuotaNonPagedPoolUsage: 0,
                    PagefileUsage: 0,
                    PeakPagefileUsage: 0,
                    PrivateUsage: 0,
                };
                if func(hproc, &mut pmc, pmc.cb) != 0 {
                    metrics.working_set_bytes = Some(pmc.WorkingSetSize as u64);
                    metrics.peak_working_set_bytes = Some(pmc.PeakWorkingSetSize as u64);
                    metrics.private_usage_bytes = Some(pmc.PrivateUsage as u64);
                }
            }
        }
    }

    // 2. Kernel handle count.
    let mut handles: DWORD = 0;
    // SAFETY: Valid pseudo-handle and stack-allocated DWORD output pointer.
    if unsafe { GetProcessHandleCount(hproc, &mut handles) } != 0 {
        metrics.handle_count = Some(handles);
    }

    // 3. GDI & USER object counts.
    // SAFETY: GetGuiResources takes the current process pseudo-handle and documented GR_* flags.
    unsafe {
        metrics.gdi_object_count = Some(GetGuiResources(hproc, GR_GDIOBJECTS));
        metrics.user_object_count = Some(GetGuiResources(hproc, GR_USEROBJECTS));
    }

    // 4. Thread count via Toolhelp32 process snapshot.
    // SAFETY: Creates a Toolhelp32 snapshot, scans PROCESSENTRY32W entries matching our PID,
    // and unconditionally closes the snapshot handle before returning.
    unsafe {
        let pid = GetCurrentProcessId();
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if !snap.is_null() && snap != INVALID_HANDLE_VALUE {
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as DWORD,
                cntUsage: 0,
                th32ProcessID: 0,
                th32DefaultHeapID: 0,
                th32ModuleID: 0,
                cntThreads: 0,
                th32ParentProcessID: 0,
                pcPriClassBase: 0,
                dwFlags: 0,
                szExeFile: [0; 260],
            };
            if Process32FirstW(snap, &mut entry) != 0 {
                loop {
                    if entry.th32ProcessID == pid {
                        metrics.thread_count = Some(entry.cntThreads);
                        break;
                    }
                    if Process32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }
    }

    metrics
}

struct WindowState<'a> {
    hwnd: HWND,
    handler: &'a mut dyn AppHandler,
    framebuffer: Framebuffer,
    dirty: bool,
    pending_damage: Option<Rect>,
    minimized: bool,
    visible: bool,
    event_queue: BoundedEventQueue,
    cursor: CursorIcon,
    min_width: u32,
    min_height: u32,
    style: DWORD,
    requested_window_size: Option<Size>,
    idle_tick_interval_ms: u32,
    animation_active: bool,
    timer_update_pending: bool,
    start_instant: Instant,
    last_click_time: Option<Instant>,
    last_click_pos: Point,
    last_click_button: Option<MouseButton>,
    click_streak: u8,
    mouse_buttons_down: u8,
}

/// Native Windows GUI backend.
#[derive(Debug, Default)]
pub struct WindowsBackend;

impl WindowsBackend {
    pub fn new() -> Self {
        Self
    }
}

impl PlatformBackend for WindowsBackend {
    fn run(
        &mut self,
        config: WindowConfig,
        handler: &mut dyn AppHandler,
    ) -> Result<(), PlatformError> {
        validate_dimensions(config.width, config.height)?;

        let framebuffer = Framebuffer::new(config.width, config.height)?;

        // SAFETY: SetProcessDPIAware has no preconditions and prevents blurry bitmap upscaling on HiDPI.
        unsafe {
            SetProcessDPIAware();
        }

        // SAFETY: Passing null returns the module handle of the current executable.
        let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
        let class_name = to_wide_null("OxideGuiNativeWindowClass");
        let title_wide = to_wide_null(&config.title);

        let wnd_class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
            style: CS_HREDRAW | CS_VREDRAW | CS_OWNDC,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: ptr::null_mut(),
            hCursor: load_system_cursor(CursorIcon::Default),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: ptr::null_mut(),
        };

        // SAFETY: wnd_class contains valid pointers (class_name lives past RegisterClassExW).
        let atom = unsafe { RegisterClassExW(&wnd_class) };
        if atom == 0 {
            return Err(PlatformError::WindowCreationFailed(
                "RegisterClassExW failed".into(),
            ));
        }

        let style = if config.resizable {
            WS_OVERLAPPEDWINDOW
        } else {
            WS_FIXEDWINDOW
        };

        let mut wr = RECT {
            left: 0,
            top: 0,
            right: config.width as LONG,
            bottom: config.height as LONG,
        };
        // SAFETY: AdjustWindowRectEx operates on a valid local RECT.
        unsafe {
            AdjustWindowRectEx(&mut wr, style, 0, 0);
        }
        let win_w = wr.right - wr.left;
        let win_h = wr.bottom - wr.top;

        // State lives inside RefCell so nested synchronous Win32 callbacks never alias &mut.
        let state = Box::new(RefCell::new(WindowState {
            hwnd: ptr::null_mut(),
            handler,
            framebuffer,
            dirty: true,
            pending_damage: None,
            minimized: false,
            visible: true,
            event_queue: BoundedEventQueue::new(1024),
            cursor: CursorIcon::Default,
            min_width: config.min_width,
            min_height: config.min_height,
            style,
            requested_window_size: None,
            idle_tick_interval_ms: config.tick_interval_ms,
            animation_active: false,
            timer_update_pending: false,
            start_instant: Instant::now(),
            last_click_time: None,
            last_click_pos: Point::ZERO,
            last_click_button: None,
            click_streak: 0,
            mouse_buttons_down: 0,
        }));
        let state_ptr = &*state as *const RefCell<WindowState<'_>> as *mut c_void;

        // SAFETY: state_ptr points to the heap-allocated RefCell<WindowState> which outlives the
        // window and message loop; WM_NCDESTROY clears GWLP_USERDATA before state is dropped.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                title_wide.as_ptr(),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                win_w,
                win_h,
                ptr::null_mut(),
                ptr::null_mut(),
                hinstance,
                state_ptr,
            )
        };

        if hwnd.is_null() {
            // SAFETY: Unregistering class registered earlier in this function.
            unsafe {
                UnregisterClassW(class_name.as_ptr(), hinstance);
            }
            return Err(PlatformError::WindowCreationFailed(
                "CreateWindowExW returned null".into(),
            ));
        }

        if let Ok(mut st) = state.try_borrow_mut() {
            st.hwnd = hwnd;
        }

        // SAFETY: Valid HWND returned by CreateWindowExW.
        unsafe {
            if config.tick_interval_ms > 0 {
                SetTimer(hwnd, TIMER_ID, config.tick_interval_ms, ptr::null());
            }
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
        }

        // Standard Win32 blocking message loop (zero busy-wait CPU usage when idle).
        let mut msg = MSG {
            hwnd: ptr::null_mut(),
            message: 0,
            wParam: 0,
            lParam: 0,
            time: 0,
            pt: POINT { x: 0, y: 0 },
        };
        // SAFETY: Standard Win32 message loop; state remains alive until after loop terminates.
        unsafe {
            while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            UnregisterClassW(class_name.as_ptr(), hinstance);
        }
        drop(state);
        Ok(())
    }
}

/// Dispatches an event through the bounded queue and returns `true` if the application
/// requested exit (caller MUST drop the `RefCell<WindowState>` borrow before calling
/// `DestroyWindow` so synchronous `WM_DESTROY` / `WM_NCDESTROY` re-entry cannot alias).
fn dispatch_event_to_state(state: &mut WindowState<'_>, event: &Event) -> bool {
    // Push through the bounded queue so bursts coalesce cleanly while preserving reliable events.
    let overflow_ev = match state.event_queue.push(event.clone()) {
        Ok(()) => None,
        Err(bp) => Some(bp.event),
    };

    let mut batch = state.event_queue.drain_bounded(64);
    if let Some(ev) = overflow_ev {
        batch.push(ev);
    }

    for ev in &batch {
        let mut services = Win32Services { hwnd: state.hwnd };
        let size = Size::new(state.framebuffer.width(), state.framebuffer.height());
        let mut control = AppControl::new(
            size,
            state.cursor,
            state.start_instant.elapsed().as_millis() as u64,
            &mut services,
        )
        .with_minimized(state.minimized);
        state.handler.on_event(ev, &mut control);

        if let Some(size) = control.take_requested_window_size() {
            state.requested_window_size = Some(size);
        }
        if let Some(active) = control.take_requested_animation_ticks() {
            if active != state.animation_active {
                state.animation_active = active;
                state.timer_update_pending = true;
            }
        }

        if let Some(title) = control.take_new_title() {
            let wide = to_wide_null(&title);
            // SAFETY: state.hwnd is valid and wide is null-terminated UTF-16.
            unsafe {
                SetWindowTextW(state.hwnd, wide.as_ptr());
            }
        }
        state.cursor = control.cursor();

        if control.exit_requested() {
            return true;
        }

        if control.redraw_requested() && !state.minimized && state.visible {
            state.pending_damage =
                super::merge_damage(state.dirty, state.pending_damage, control.dirty_rect());
            state.dirty = true;
            let dirty_win = control.dirty_rect().map(|r| RECT {
                left: r.x,
                top: r.y,
                right: r.right_i32(),
                bottom: r.bottom_i32(),
            });
            // SAFETY: Marks requested dirty rect (or whole client area) invalid without erasing background.
            unsafe {
                match dirty_win {
                    Some(rc) => InvalidateRect(state.hwnd, &rc, 0),
                    None => InvalidateRect(state.hwnd, ptr::null(), 0),
                };
            }
        }
    }
    false
}

/// Renders (if dirty) and blits the framebuffer. Returns `true` if the handler requested exit.
fn paint_state(state: &mut WindowState<'_>) -> bool {
    // Skip expensive software rendering entirely when host OS window is minimized or hidden.
    if state.minimized || !state.visible {
        let mut ps = PAINTSTRUCT {
            hdc: ptr::null_mut(),
            fErase: 0,
            rcPaint: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            fRestore: 0,
            fIncUpdate: 0,
            rgbReserved: [0; 32],
        };
        // SAFETY: Validates the paint region cleanly so Windows stops re-sending WM_PAINT.
        unsafe {
            let hdc = BeginPaint(state.hwnd, &mut ps);
            if !hdc.is_null() {
                EndPaint(state.hwnd, &ps);
            }
        }
        return false;
    }

    let mut rendered_dirty: Option<Rect> = None;
    let mut should_destroy = false;
    if state.dirty {
        let mut services = Win32Services { hwnd: state.hwnd };
        let size = Size::new(state.framebuffer.width(), state.framebuffer.height());
        let mut control = AppControl::new(
            size,
            state.cursor,
            state.start_instant.elapsed().as_millis() as u64,
            &mut services,
        )
        .with_minimized(state.minimized);
        {
            let mut renderer = crate::renderer::Renderer::new(&mut state.framebuffer);
            if let Some(damage) = state.pending_damage {
                renderer.with_clip(damage, |renderer| {
                    state.handler.on_render(renderer, &mut control)
                });
            } else {
                state.handler.on_render(&mut renderer, &mut control);
            }
        }
        state.cursor = control.cursor();
        if let Some(size) = control.take_requested_window_size() {
            state.requested_window_size = Some(size);
        }
        if let Some(active) = control.take_requested_animation_ticks() {
            if active != state.animation_active {
                state.animation_active = active;
                state.timer_update_pending = true;
            }
        }
        state.dirty = control.redraw_requested();
        state.pending_damage = control.dirty_rect();
        rendered_dirty = state.framebuffer.dirty_region().rect();
        state.framebuffer.clear_dirty();
        if let Some(title) = control.take_new_title() {
            let wide = to_wide_null(&title);
            // SAFETY: Valid HWND and null-terminated UTF-16 string.
            unsafe {
                SetWindowTextW(state.hwnd, wide.as_ptr());
            }
        }
        if control.exit_requested() {
            should_destroy = true;
        }
    }

    let width = state.framebuffer.width();
    let height = state.framebuffer.height();

    let mut ps = PAINTSTRUCT {
        hdc: ptr::null_mut(),
        fErase: 0,
        rcPaint: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        fRestore: 0,
        fIncUpdate: 0,
        rgbReserved: [0; 32],
    };

    // SAFETY: BeginPaint/EndPaint pair for WM_PAINT on valid HWND. EndPaint is called
    // unconditionally whenever BeginPaint returns a non-null HDC. We blit only the union of
    // OS-exposed rows (`ps.rcPaint`) and framebuffer dirty rows using a row-sliced top-down DIB
    // whose slice length is checked with overflow-safe arithmetic against `framebuffer.as_argb_slice()`.
    unsafe {
        let hdc = BeginPaint(state.hwnd, &mut ps);
        if !hdc.is_null() {
            if width > 0 && height > 0 {
                let os_rect = Rect::from_edges(
                    ps.rcPaint.left as i64,
                    ps.rcPaint.top as i64,
                    ps.rcPaint.right as i64,
                    ps.rcPaint.bottom as i64,
                );
                let combined = match (rendered_dirty, os_rect) {
                    (Some(a), Some(b)) => Some(a.union(b)),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    (None, None) => Some(Rect::new(0, 0, width, height)),
                };
                if let Some(blit_r) =
                    combined.and_then(|r| r.intersect(Rect::new(0, 0, width, height)))
                {
                    let start_row = blit_r.y as usize;
                    let band_h = blit_r.height;
                    let slice = state.framebuffer.as_argb_slice();
                    let row_offset = start_row.checked_mul(width as usize);
                    let band_pixels = (band_h as usize).checked_mul(width as usize);
                    if let (Some(off), Some(len)) = (row_offset, band_pixels) {
                        if off.checked_add(len).is_some_and(|end| end <= slice.len()) {
                            let bmi = BITMAPINFO {
                                bmiHeader: BITMAPINFOHEADER {
                                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as DWORD,
                                    biWidth: width as LONG,
                                    // Negative height specifies a top-down DIB matching framebuffer row order.
                                    biHeight: -(band_h as LONG),
                                    biPlanes: 1,
                                    biBitCount: 32,
                                    biCompression: BI_RGB,
                                    biSizeImage: 0,
                                    biXPelsPerMeter: 0,
                                    biYPelsPerMeter: 0,
                                    biClrUsed: 0,
                                    biClrImportant: 0,
                                },
                                bmiColors: [RGBQUAD {
                                    rgbBlue: 0,
                                    rgbGreen: 0,
                                    rgbRed: 0,
                                    rgbReserved: 0,
                                }],
                            };
                            let pixels_ptr = slice.as_ptr().add(off) as *const c_void;
                            SetDIBitsToDevice(
                                hdc,
                                0,
                                blit_r.y,
                                width,
                                band_h,
                                0,
                                0,
                                0,
                                band_h,
                                pixels_ptr,
                                &bmi,
                                DIB_RGB_COLORS,
                            );
                        }
                    }
                }
            }
            EndPaint(state.hwnd, &ps);
        }
    }

    if !should_destroy && state.dirty && !state.minimized && state.visible {
        // SAFETY: Schedules follow-up paint if app requested continuous redraw.
        unsafe {
            if let Some(r) = state.pending_damage {
                let rc = RECT {
                    left: r.x,
                    top: r.y,
                    right: r.right_i32(),
                    bottom: r.bottom_i32(),
                };
                InvalidateRect(state.hwnd, &rc, 0);
            } else {
                InvalidateRect(state.hwnd, ptr::null(), 0);
            }
        }
    }
    should_destroy
}

fn handle_mouse_down(state: &mut WindowState<'_>, button: MouseButton, pos: Point) -> bool {
    let now = Instant::now();
    // SAFETY: GetDoubleClickTime takes no arguments and returns system double-click window in ms.
    let dbl_ms = unsafe { GetDoubleClickTime() } as u128;
    let is_repeat = state.last_click_button == Some(button)
        && state
            .last_click_time
            .map(|t| now.duration_since(t).as_millis() <= dbl_ms)
            .unwrap_or(false)
        && state.last_click_pos.distance_sq(pos) <= 25;

    state.click_streak = if is_repeat {
        state.click_streak.saturating_add(1).min(3)
    } else {
        1
    };
    state.last_click_time = Some(now);
    state.last_click_pos = pos;
    state.last_click_button = Some(button);

    if state.mouse_buttons_down == 0 {
        // SAFETY: Captures mouse for smooth dragging while button is held.
        unsafe {
            SetCapture(state.hwnd);
        }
    }
    state.mouse_buttons_down = state.mouse_buttons_down.saturating_add(1);

    let event = Event::MouseDown {
        pos,
        button,
        clicks: state.click_streak,
        modifiers: current_modifiers(),
    };
    dispatch_event_to_state(state, &event)
}

fn handle_mouse_up(state: &mut WindowState<'_>, button: MouseButton, pos: Point) -> bool {
    state.mouse_buttons_down = state.mouse_buttons_down.saturating_sub(1);
    if state.mouse_buttons_down == 0 {
        // SAFETY: Releases mouse capture once all buttons are released.
        unsafe {
            ReleaseCapture();
        }
    }
    let event = Event::MouseUp {
        pos,
        button,
        modifiers: current_modifiers(),
    };
    dispatch_event_to_state(state, &event)
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        if lparam != 0 {
            // SAFETY: Win32 guarantees non-null lparam points to a valid CREATESTRUCTW during WM_NCCREATE.
            let cs = &*(lparam as *const CREATESTRUCTW);
            set_user_data(hwnd, cs.lpCreateParams as isize);
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    if msg == WM_DESTROY {
        // Handle teardown unconditionally before borrowing state so synchronous DestroyWindow
        // calls always stop the timer and post WM_QUIT to exit the message loop cleanly.
        KillTimer(hwnd, TIMER_ID);
        PostQuitMessage(0);
        return 0;
    }

    if msg == WM_NCDESTROY {
        set_user_data(hwnd, 0);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let ptr = get_user_data(hwnd) as *const RefCell<WindowState<'_>>;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    // SAFETY: Pointer was stored during WM_NCCREATE from Box<RefCell<WindowState>> that outlives
    // the window, and is cleared on WM_NCDESTROY. RefCell guards against nested aliasing.
    let cell = &*ptr;

    let mut should_destroy = false;
    let lresult = {
        let Ok(mut state) = cell.try_borrow_mut() else {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        };
        if state.hwnd.is_null() {
            state.hwnd = hwnd;
        }

        match msg {
            WM_ERASEBKGND => 1,
            WM_GETMINMAXINFO => {
                if lparam != 0 {
                    // SAFETY: Win32 guarantees non-null lparam points to a valid MINMAXINFO struct.
                    let mmi = &mut *(lparam as *mut MINMAXINFO);
                    mmi.ptMinTrackSize.x = state.min_width as LONG;
                    mmi.ptMinTrackSize.y = state.min_height as LONG;
                    // Enforce max 4K tracking limit safely.
                    mmi.ptMaxTrackSize.x = (MAX_LONG_EDGE + 64) as LONG;
                    mmi.ptMaxTrackSize.y = (MAX_LONG_EDGE + 64) as LONG;
                }
                0
            }
            WM_SHOWWINDOW => {
                let vis = wparam != 0;
                if vis != state.visible {
                    state.visible = vis;
                    let event = Event::VisibilityChanged {
                        visible: state.visible,
                        minimized: state.minimized,
                    };
                    should_destroy = dispatch_event_to_state(&mut state, &event);
                    if !should_destroy && state.visible && !state.minimized {
                        state.dirty = true;
                        state.pending_damage = None;
                        state.framebuffer.mark_all_dirty();
                        InvalidateRect(hwnd, ptr::null(), 0);
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_SIZE => {
                if wparam == SIZE_MINIMIZED {
                    if !state.minimized {
                        state.minimized = true;
                        let event = Event::VisibilityChanged {
                            visible: false,
                            minimized: true,
                        };
                        should_destroy = dispatch_event_to_state(&mut state, &event);
                    }
                } else {
                    let was_min = state.minimized;
                    state.minimized = false;
                    if was_min {
                        let event = Event::VisibilityChanged {
                            visible: state.visible,
                            minimized: false,
                        };
                        should_destroy = dispatch_event_to_state(&mut state, &event);
                    }
                    if !should_destroy {
                        let raw_w = (lparam & 0xFFFF) as u32;
                        let raw_h = ((lparam >> 16) & 0xFFFF) as u32;
                        if raw_w > 0 && raw_h > 0 {
                            // Clamp to orientation-aware 4K boundary.
                            let (w, h) = if raw_w >= raw_h {
                                (raw_w.min(MAX_LONG_EDGE), raw_h.min(MAX_SHORT_EDGE))
                            } else {
                                (raw_w.min(MAX_SHORT_EDGE), raw_h.min(MAX_LONG_EDGE))
                            };
                            let resize_result = if state.animation_active {
                                state.framebuffer.resize_preserving_capacity(w, h)
                            } else {
                                state.framebuffer.resize(w, h)
                            };
                            if resize_result.is_ok() {
                                state.dirty = true;
                                state.pending_damage = None;
                                let event = Event::Resize {
                                    size: Size::new(w, h),
                                };
                                should_destroy = dispatch_event_to_state(&mut state, &event);
                                if !should_destroy {
                                    InvalidateRect(hwnd, ptr::null(), 0);
                                }
                            }
                        } else if was_min {
                            state.dirty = true;
                            state.pending_damage = None;
                            state.framebuffer.mark_all_dirty();
                            InvalidateRect(hwnd, ptr::null(), 0);
                        }
                    }
                }
                0
            }
            WM_PAINT => {
                should_destroy = paint_state(&mut state);
                0
            }
            WM_SETCURSOR => {
                if (lparam & 0xFFFF) == HTCLIENT {
                    SetCursor(load_system_cursor(state.cursor));
                    1
                } else {
                    DefWindowProcW(hwnd, msg, wparam, lparam)
                }
            }
            WM_MOUSEMOVE => {
                let event = Event::MouseMove {
                    pos: extract_mouse_pos(lparam),
                    modifiers: current_modifiers(),
                };
                should_destroy = dispatch_event_to_state(&mut state, &event);
                0
            }
            WM_LBUTTONDOWN => {
                should_destroy =
                    handle_mouse_down(&mut state, MouseButton::Left, extract_mouse_pos(lparam));
                0
            }
            WM_LBUTTONUP => {
                should_destroy =
                    handle_mouse_up(&mut state, MouseButton::Left, extract_mouse_pos(lparam));
                0
            }
            WM_RBUTTONDOWN => {
                should_destroy =
                    handle_mouse_down(&mut state, MouseButton::Right, extract_mouse_pos(lparam));
                0
            }
            WM_RBUTTONUP => {
                should_destroy =
                    handle_mouse_up(&mut state, MouseButton::Right, extract_mouse_pos(lparam));
                0
            }
            WM_MBUTTONDOWN => {
                should_destroy =
                    handle_mouse_down(&mut state, MouseButton::Middle, extract_mouse_pos(lparam));
                0
            }
            WM_MBUTTONUP => {
                should_destroy =
                    handle_mouse_up(&mut state, MouseButton::Middle, extract_mouse_pos(lparam));
                0
            }
            WM_CAPTURECHANGED => {
                state.mouse_buttons_down = 0;
                0
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam >> 16) as u16 as i16) as f32 / 120.0;
                let mods = current_modifiers();
                let (dx, dy) = if mods.shift {
                    (delta, 0.0)
                } else {
                    (0.0, delta)
                };
                let mut pt = POINT {
                    x: (lparam & 0xFFFF) as i16 as LONG,
                    y: ((lparam >> 16) & 0xFFFF) as i16 as LONG,
                };
                // SAFETY: ScreenToClient converts valid stack POINT using valid HWND.
                ScreenToClient(hwnd, &mut pt);
                let event = Event::MouseWheel {
                    pos: Point::new(pt.x, pt.y),
                    delta_x: dx,
                    delta_y: dy,
                    modifiers: mods,
                };
                should_destroy = dispatch_event_to_state(&mut state, &event);
                0
            }
            WM_MOUSEHWHEEL => {
                let delta = ((wparam >> 16) as u16 as i16) as f32 / 120.0;
                let mut pt = POINT {
                    x: (lparam & 0xFFFF) as i16 as LONG,
                    y: ((lparam >> 16) & 0xFFFF) as i16 as LONG,
                };
                // SAFETY: ScreenToClient converts valid stack POINT using valid HWND.
                ScreenToClient(hwnd, &mut pt);
                let event = Event::MouseWheel {
                    pos: Point::new(pt.x, pt.y),
                    delta_x: -delta,
                    delta_y: 0.0,
                    modifiers: current_modifiers(),
                };
                should_destroy = dispatch_event_to_state(&mut state, &event);
                0
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let repeat = (lparam & (1 << 30)) != 0;
                let event = Event::KeyDown {
                    key: map_virtual_key(wparam as u32),
                    modifiers: current_modifiers(),
                    repeat,
                };
                should_destroy = dispatch_event_to_state(&mut state, &event);
                if msg == WM_SYSKEYDOWN && !should_destroy {
                    DefWindowProcW(hwnd, msg, wparam, lparam)
                } else {
                    0
                }
            }
            WM_KEYUP | WM_SYSKEYUP => {
                let event = Event::KeyUp {
                    key: map_virtual_key(wparam as u32),
                    modifiers: current_modifiers(),
                };
                should_destroy = dispatch_event_to_state(&mut state, &event);
                0
            }
            WM_CHAR => {
                let code = wparam as u32;
                if code >= 0x20 && code != 0x7F {
                    if let Some(ch) = char::from_u32(code) {
                        let event = Event::CharInput {
                            ch,
                            modifiers: current_modifiers(),
                        };
                        should_destroy = dispatch_event_to_state(&mut state, &event);
                    }
                }
                0
            }
            WM_SETFOCUS => {
                should_destroy =
                    dispatch_event_to_state(&mut state, &Event::FocusChanged { focused: true });
                0
            }
            WM_KILLFOCUS => {
                state.mouse_buttons_down = 0;
                should_destroy =
                    dispatch_event_to_state(&mut state, &Event::FocusChanged { focused: false });
                0
            }
            WM_TIMER => {
                if wparam == TIMER_ID {
                    let elapsed_ms = state.start_instant.elapsed().as_millis() as u64;
                    should_destroy =
                        dispatch_event_to_state(&mut state, &Event::Tick { elapsed_ms });
                }
                0
            }
            WM_CLOSE => {
                let _ = dispatch_event_to_state(&mut state, &Event::CloseRequested);
                should_destroy = true;
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    };

    // Apply application resize requests only after releasing the state borrow. SetWindowPos
    // synchronously emits WM_SIZE, which re-enters this procedure and resizes the framebuffer.
    let resize_request = cell.try_borrow_mut().ok().and_then(|mut state| {
        state
            .requested_window_size
            .take()
            .map(|size| (size, state.style))
    });
    if let Some((size, style)) = resize_request {
        let mut window_rect = RECT {
            left: 0,
            top: 0,
            right: size.width as LONG,
            bottom: size.height as LONG,
        };
        // SAFETY: AdjustWindowRectEx fills a local RECT for the same frame style as creation.
        let adjusted = unsafe { AdjustWindowRectEx(&mut window_rect, style, 0, 0) } != 0;
        if adjusted {
            // SAFETY: hwnd is the live native window; no state borrow is held, so the resulting
            // synchronous WM_SIZE can safely update the framebuffer and notify the application.
            unsafe {
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    0,
                    0,
                    window_rect.right - window_rect.left,
                    window_rect.bottom - window_rect.top,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }

    let timer_interval = cell.try_borrow_mut().ok().and_then(|mut state| {
        if state.timer_update_pending {
            state.timer_update_pending = false;
            Some(if state.animation_active {
                ANIMATION_TICK_INTERVAL_MS
            } else {
                state.idle_tick_interval_ms
            })
        } else {
            None
        }
    });
    if let Some(interval_ms) = timer_interval {
        // SAFETY: hwnd is live; SetTimer updates the existing timer without adding a busy loop.
        unsafe {
            if interval_ms == 0 {
                KillTimer(hwnd, TIMER_ID);
            } else {
                SetTimer(hwnd, TIMER_ID, interval_ms, ptr::null());
            }
        }
    }

    if should_destroy {
        // SAFETY: `RefCell<WindowState>` borrow was released above before calling DestroyWindow,
        // so synchronous WM_DESTROY / WM_NCDESTROY teardown executes cleanly without aliasing.
        DestroyWindow(hwnd);
    }
    lresult
}
