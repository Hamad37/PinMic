//! Native Windows UI. The render and network loops run on worker threads.
use crate::{
    convert::{Patch, PRESETS},
    preferences, Mode, HOT, MUTE,
};
use std::{
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};
const WIDTH: i32 = 506;
const HEIGHT: i32 = 640;
const BG: u32 = 0x13131D;
const PANEL: u32 = 0x21212F;
const WHITE: u32 = 0xF9F8FF;
const DIM: u32 = 0xB6B5CB;
const ACCENT: u32 = 0xC1A6FF;
const MINT: u32 = 0x6CEDC3;
const WARN: u32 = 0xFFAD9D;
static MINIMIZED: AtomicBool = AtomicBool::new(false);
static DRAG: AtomicUsize = AtomicUsize::new(0);
pub fn changed(hwnd: usize) {
    unsafe {
        PostMessageW(hwnd as HWND, WM_APP + 2, 0, 0);
    }
}
pub fn minimized() -> bool {
    MINIMIZED.load(Ordering::Relaxed)
}
pub fn bars(peak: u16) -> i32 {
    ((peak as f32 / 32768.).sqrt() * 33.).ceil() as i32
}
fn position(hwnd: HWND, l: LPARAM) -> (i32, i32) {
    let dpi = unsafe { GetDpiForWindow(hwnd) } as i32;
    (
        (l as i16 as i32) * 96 / dpi,
        ((l >> 16) as i16 as i32) * 96 / dpi,
    )
}

pub fn refresh(hwnd: usize) {
    unsafe {
        PostMessageW(hwnd as HWND, WM_APP + 1, 0, 0);
    }
}
fn rgb(n: u32) -> u32 {
    (n & 255) << 16 | (n & 65280) | (n >> 16)
}
struct Canvas {
    dc: HDC,
    dpi: i32,
}
impl Canvas {
    fn px(&self, n: i32) -> i32 {
        (n * self.dpi + 48) / 96
    }
    unsafe fn rect(&self, x: i32, y: i32, r: i32, b: i32, radius: i32, col: u32) {
        let brush = CreateSolidBrush(rgb(col));
        let orig = SelectObject(self.dc, brush);
        RoundRect(
            self.dc,
            self.px(x),
            self.px(y),
            self.px(r),
            self.px(b),
            self.px(radius * 2),
            self.px(radius * 2),
        );
        SelectObject(self.dc, orig);
        DeleteObject(brush);
    }
    unsafe fn label(&self, x: i32, y: i32, size: i32, weight: i32, color: u32, text: &str) {
        let s: Vec<u16> = text.encode_utf16().collect();
        let f = CreateFontW(
            -self.px(size),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            w!("Segoe UI"),
        );
        let orig = SelectObject(self.dc, f);
        SetTextColor(self.dc, rgb(color));
        let mut r = RECT {
            left: self.px(x),
            top: self.px(y),
            right: self.px(WIDTH - 22),
            bottom: self.px(HEIGHT - 12),
        };
        DrawTextW(
            self.dc,
            s.as_ptr(),
            s.len() as i32,
            &mut r,
            DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        SelectObject(self.dc, orig);
        DeleteObject(f);
    }

    unsafe fn slider(&self, left: i32, right: i32, y: i32, v: i32, max: i32) {
        let x = left + (right - left) * v / max;
        self.rect(left, y - 3, right, y + 4, 3, 0x404057);
        if x > left {
            self.rect(left, y - 3, x, y + 4, 3, ACCENT);
        }
        self.rect(x - 8, y - 8, x + 9, y + 9, 9, ACCENT);
        self.rect(x - 3, y - 3, x + 4, y + 4, 4, BG);
    }
    unsafe fn paint(&self) {
        SetBkMode(self.dc, TRANSPARENT as i32);
        let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
        self.rect(-1, -1, WIDTH + 1, HEIGHT + 1, 0, BG);
        let s = crate::state();
        let m = s.mode;
        let patch = preferences::patch();
        let muted = MUTE.load(Ordering::Relaxed);
        let active = matches!(m, Mode::Live | Mode::Ready);
        let (badge, hue) = match m {
            Mode::Live if muted => ("MUTED", WARN),
            Mode::Live => ("LIVE", MINT),
            Mode::Ready => ("READY", MINT),
            Mode::Starting => ("LOADING", DIM),
            Mode::Stopping => ("ENDING", DIM),
            Mode::Demo => ("PREVIEW", ACCENT),
            Mode::Idle if s.err.is_some() => ("CHECK", WARN),
            _ => ("STUDIO", ACCENT),
        };
        self.rect(24, 18, 65, 59, 12, ACCENT);
        for (i, h) in [9, 21, 29, 17, 9].iter().enumerate() {
            let x = 31 + i as i32 * 6;
            self.rect(x, 38 - h / 2, x + 4, 39 + h / 2, 2, BG);
        }
        self.label(77, 18, 28, 700, WHITE, "PinMic");
        self.label(176, 18, 28, 700, ACCENT, "AI");
        self.rect(373, 21, 482, 55, 17, PANEL);
        self.rect(386, 34, 395, 43, 5, hue);
        self.label(405, 29, 13, 700, hue, badge);
        self.rect(24, 77, 482, 170, 16, PANEL);
        if m == Mode::Live {
            self.label(
                42,
                87,
                17,
                600,
                WHITE,
                if muted {
                    "Virtual mic muted"
                } else {
                    "AI voice live"
                },
            );
            let lit = if muted { 0 } else { bars(s.peak) };
            for i in 0..33 {
                let x = 43 + 8 * i;
                self.rect(x, 117, x + 6, 133, 2, if i < lit { MINT } else { 0x424158 });
            }
            self.label(
                42,
                139,
                13,
                400,
                DIM,
                &format!(
                    "{} lost packets   /   {} buffer warnings",
                    s.missed, s.warnings
                ),
            );
        } else {
            let (title, desc) = match m {
                Mode::Ready => (
                    "Waiting for your phone",
                    "Open PinMic on your paired phone.",
                ),
                Mode::Starting => ("Loading AI voices", "Checking the local voice model…"),
                Mode::Stopping => ("Stopping the mic", "Releasing the virtual microphone…"),
                Mode::Demo => ("Playing a sample", "On your speakers or headphones only."),
                _ if s.err.is_some() => ("Couldn’t start", s.err.as_deref().unwrap()),
                _ => ("Phone microphone", "Close regular PinMic before starting."),
            };
            self.label(42, 95, 19, 600, WHITE, title);
            if s.err.is_some() {
                self.label(
                    42,
                    127,
                    13,
                    500,
                    WARN,
                    &desc.chars().take(43).collect::<String>(),
                );
            } else {
                self.label(42, 126, 14, 400, DIM, desc);
            }
        }
        let enabled = active || m == Mode::Idle;
        self.rect(
            332,
            101,
            465,
            146,
            12,
            if !enabled {
                0x38384B
            } else if active {
                0x453037
            } else {
                ACCENT
            },
        );
        self.label(
            if active { 367 } else { 351 },
            112,
            16,
            600,
            if !enabled {
                DIM
            } else if active {
                WARN
            } else {
                BG
            },
            if active { "Stop mic" } else { "Start AI mic" },
        );
        self.label(24, 188, 19, 600, WHITE, "Voice presets");
        self.label(323, 193, 13, 400, DIM, "Press 1–8 to switch");
        let colors = [
            0xFFB480, 0x96BFFF, 0x72E7CF, 0xFE9EC6, 0xCFB2FF, 0xEDD877, 0xFFB3A9, 0xE0A8F8,
        ];
        for (i, (name, p)) in PRESETS.iter().enumerate() {
            let x = 24 + 116 * (i % 4) as i32;
            let y = 224 + 60 * (i / 4) as i32;
            let sel = patch == *p;
            if sel {
                self.rect(x, y, x + 110, y + 51, 12, ACCENT);
            }
            let pad = if sel { 2 } else { 0 };
            self.rect(
                x + pad,
                y + pad,
                x + 110 - pad,
                y + 51 - pad,
                11,
                if sel { 0x3C305B } else { PANEL },
            );
            self.rect(x + 9, y + 14, x + 33, y + 38, 12, colors[i]);
            self.label(x + 17, y + 16, 14, 700, BG, &(i + 1).to_string());
            self.label(x + 40, y + 15, 16, 600, WHITE, name);
        }
        self.label(24, 355, 16, 600, WHITE, "AI voice");
        self.label(102, 357, 14, 500, DIM, "100 voices");
        self.rect(337, 349, 373, 380, 9, PANEL);
        self.rect(446, 349, 482, 380, 9, PANEL);
        self.label(348, 351, 19, 600, ACCENT, "−");
        self.label(458, 351, 19, 600, ACCENT, "+");
        self.label(
            386,
            354,
            16,
            600,
            ACCENT,
            &format!("#{:03}", patch.speaker + 1),
        );
        self.slider(33, 473, 400, patch.speaker as i32, 99);
        self.label(24, 427, 16, 600, WHITE, "Pitch");
        self.label(174, 428, 15, 600, ACCENT, &format!("{:+} st", patch.shift));
        self.label(267, 427, 16, 600, WHITE, "Formant");
        self.label(
            438,
            428,
            15,
            600,
            ACCENT,
            &format!("{:+.1}", patch.tone as f32 / 2.),
        );
        self.slider(33, 230, 468, patch.shift as i32 + 12, 24);
        self.slider(276, 473, 468, patch.tone as i32 + 4, 8);
        self.rect(24, 495, 482, 497, 1, 0x313143);
        self.label(24, 510, 16, 600, WHITE, "Game shortcuts");
        self.label(
            24,
            534,
            13,
            400,
            DIM,
            "Ctrl + Alt + 1–8 for presets     /     Ctrl + Alt + M to mute",
        );
        let on = HOT.load(Ordering::Relaxed);
        self.rect(431, 517, 482, 544, 14, if on { ACCENT } else { 0x49495C });
        let x = if on { 458 } else { 435 };
        self.rect(x, 521, x + 20, 541, 10, if on { BG } else { WHITE });
        let mute = m == Mode::Live || m == Mode::Ready;
        self.rect(
            24,
            569,
            313,
            616,
            12,
            if m == Mode::Idle { ACCENT } else { PANEL },
        );
        let text = match m {
            Mode::Idle => "Preview voice",
            Mode::Demo => "Playing sample…",
            Mode::Live => "Adjust mic gain on phone",
            Mode::Ready => "Open PinMic on Android",
            _ => "Please wait…",
        };
        self.label(
            if m == Mode::Idle {
                111
            } else if active {
                74
            } else {
                105
            },
            581,
            16,
            600,
            if m == Mode::Idle { BG } else { DIM },
            text,
        );
        self.rect(
            323,
            569,
            482,
            616,
            12,
            if mute && muted { WARN } else { PANEL },
        );
        self.label(
            if muted { 373 } else { 382 },
            581,
            16,
            600,
            if mute && muted {
                BG
            } else if mute {
                WHITE
            } else {
                DIM
            },
            if muted { "Unmute" } else { "Mute" },
        );
        SelectObject(self.dc, pen);
    }
}

fn apply(hwnd: HWND, p: Patch) {
    if crate::state().mode == Mode::Demo {
        return;
    }
    preferences::select(p);
    changed(hwnd as usize);
}
fn slide(hwnd: HWND, x: i32, which: usize) {
    let mut p = preferences::patch();
    let pos = |left: i32, len: i32, n: i32| ((x - left).clamp(0, len) * n + len / 2) / len;
    match which {
        1 => p.speaker = pos(33, 440, 99) as usize,
        2 => p.shift = pos(33, 197, 24) as i8 - 12,
        _ => p.tone = pos(276, 197, 8) as i8 - 4,
    }
    apply(hwnd, p);
}
fn mute(hwnd: HWND) {
    if matches!(crate::state().mode, Mode::Live | Mode::Ready) {
        MUTE.fetch_xor(true, Ordering::Relaxed);
        refresh(hwnd as usize);
    }
}
const MUTE_ID: i32 = PRESETS.len() as i32 + 1;
unsafe fn keys(hwnd: HWND, enable: bool) {
    if HOT.swap(false, Ordering::Relaxed) {
        for id in 1..=MUTE_ID {
            UnregisterHotKey(hwnd, id);
        }
    }
    if enable {
        for id in 1..=MUTE_ID {
            if RegisterHotKey(
                hwnd,
                id,
                MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                if id == MUTE_ID { 77 } else { 48 + id as u32 },
            ) == 0
            {
                for j in 1..id {
                    UnregisterHotKey(hwnd, j);
                }
                MessageBoxW(hwnd,w!("One of these shortcuts is already in use. The number keys still work in this window."),w!("PinMic AI"),MB_ICONINFORMATION);
                return;
            }
        }
        HOT.store(true, Ordering::Relaxed);
    }
    refresh(hwnd as usize);
}
unsafe extern "system" fn wnd(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_DESTROY => {
            keys(hwnd, false);
            crate::RUN.store(false, Ordering::Release);
            let _ = preferences::save();
            PostQuitMessage(0);
            0
        }
        WM_ERASEBKGND => 1,
        WM_KEYDOWN if (l & (1 << 30)) == 0 => {
            if (49..49 + PRESETS.len()).contains(&w) {
                apply(hwnd, PRESETS[w - 49].1);
            }
            if w == 77 {
                mute(hwnd);
            }
            0
        }
        WM_HOTKEY => {
            if (1..=PRESETS.len()).contains(&w) {
                apply(hwnd, PRESETS[w - 1].1);
            } else if w == MUTE_ID as usize {
                mute(hwnd);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = position(hwnd, l);
            if !(24..=482).contains(&x) {
                return 0;
            }
            if (101..147).contains(&y) && x >= 332 {
                crate::activate(hwnd as usize);
            } else if (224..335).contains(&y) && (y - 224) % 60 < 51 && (x - 24) % 116 < 110 {
                let i = ((y - 224) / 60 * 4 + (x - 24) / 116) as usize;
                if let Some(item) = PRESETS.get(i) {
                    apply(hwnd, item.1);
                }
            } else if (349..380).contains(&y) && ((337..373).contains(&x) || x >= 446) {
                let mut p = preferences::patch();
                p.speaker = if x >= 446 {
                    (p.speaker + 1) % 100
                } else {
                    (p.speaker + 99) % 100
                };
                apply(hwnd, p);
            } else if (383..418).contains(&y) || (451..486).contains(&y) {
                let which = if y < 418 {
                    1
                } else if x < 253 {
                    2
                } else {
                    3
                };
                DRAG.store(which, Ordering::Relaxed);
                SetCapture(hwnd);
                slide(hwnd, x, which);
            } else if (509..553).contains(&y) && x >= 415 {
                keys(hwnd, !HOT.load(Ordering::Relaxed));
            } else if (569..616).contains(&y) {
                if x < 313 {
                    crate::preview(hwnd as usize);
                } else if x >= 323 {
                    mute(hwnd);
                }
            }
            0
        }
        WM_MOUSEMOVE if DRAG.load(Ordering::Relaxed) != 0 => {
            slide(hwnd, position(hwnd, l).0, DRAG.load(Ordering::Relaxed));
            0
        }
        WM_LBUTTONUP if DRAG.swap(0, Ordering::Relaxed) != 0 => {
            ReleaseCapture();
            0
        }
        WM_CAPTURECHANGED => {
            DRAG.store(0, Ordering::Relaxed);
            0
        }
        m if m == WM_APP + 2 => {
            SetTimer(hwnd, 1, 450, None);
            if !minimized() {
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_TIMER if w == 1 => {
            KillTimer(hwnd, 1);
            let _ = preferences::save();
            0
        }
        WM_SIZE => {
            MINIMIZED.store(w == SIZE_MINIMIZED as usize, Ordering::Relaxed);
            DefWindowProcW(hwnd, msg, w, l)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut r = RECT::default();
            GetClientRect(hwnd, &mut r);
            if r.right > 0 && r.bottom > 0 {
                let dc = CreateCompatibleDC(hdc);
                let bitmap = CreateCompatibleBitmap(hdc, r.right, r.bottom);
                let old = SelectObject(dc, bitmap);
                Canvas {
                    dc,
                    dpi: GetDpiForWindow(hwnd) as i32,
                }
                .paint();
                BitBlt(hdc, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
                SelectObject(dc, old);
                DeleteObject(bitmap);
                DeleteDC(dc);
            }
            EndPaint(hwnd, &ps);
            0
        }
        m if m == WM_APP + 1 => {
            if IsIconic(hwnd) == 0 {
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}
pub fn show() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        let inst = GetModuleHandleW(null());
        let name = w!("PinMicAIStudio");
        let class = WNDCLASSW {
            hInstance: inst,
            lpfnWndProc: Some(wnd),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hIcon: LoadIconW(inst, std::ptr::without_provenance::<u16>(1)),
            lpszClassName: name,
            ..Default::default()
        };
        if !FindWindowW(name, null()).is_null() {
            let h = FindWindowW(name, null());
            ShowWindow(h, SW_RESTORE);
            SetForegroundWindow(h);
            return;
        }
        RegisterClassW(&class);
        let dpi = GetDpiForSystem() as i32;
        let mut r = RECT {
            left: 0,
            top: 0,
            right: (WIDTH * dpi + 48) / 96,
            bottom: (HEIGHT * dpi + 48) / 96,
        };
        let style = WS_CAPTION | WS_MINIMIZEBOX | WS_SYSMENU;
        AdjustWindowRectExForDpi(&mut r, style, 0, 0, dpi as u32);
        let hwnd = CreateWindowExW(
            0,
            name,
            w!("PinMic AI  |  Live voice changer"),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            r.right - r.left,
            r.bottom - r.top,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        if hwnd.is_null() {
            return;
        }

        ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
