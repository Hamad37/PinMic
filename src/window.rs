//! Native Win32 UI, no embedded browser. The message loop sleeps between changes.
use crate::{preferences, UI};
use std::{
    net::Ipv4Addr,
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        NetworkManagement::IpHelper::*,
        Networking::WinSock::{AF_INET, SOCKADDR_IN},
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};
const WIDTH: i32 = 456;
const HEIGHT: i32 = 672;
const BG: u32 = 0x10171C;
const PANEL: u32 = 0x1D2A31;
const WHITE: u32 = 0xF5FAF9;
const DIM: u32 = 0xA3B7BC;
const MINT: u32 = 0x6DEFCA;
const WARN: u32 = 0xFFB595;
static MINIMIZED: AtomicBool = AtomicBool::new(false);
static DRAG: AtomicUsize = AtomicUsize::new(0);
use std::sync::atomic::AtomicUsize;
pub fn changed(hwnd: usize) {
    unsafe {
        PostMessageW(hwnd as HWND, WM_APP + 2, 0, 0);
    }
}
fn apply(hwnd: HWND, word: u16) {
    if preferences::update(word) {
        changed(hwnd as usize)
    }
}
fn position(hwnd: HWND, l: LPARAM) -> (i32, i32) {
    let dpi = unsafe { GetDpiForWindow(hwnd) } as i32;
    (
        (l as i16 as i32) * 96 / dpi,
        ((l >> 16) as i16 as i32) * 96 / dpi,
    )
}
fn slide(hwnd: HWND, x: i32, which: usize) {
    let word = preferences::voice();
    let x = (x - 34).clamp(0, 388);
    if which == 1 {
        apply(hwnd, (word & !31) | ((x * 30 + 194) / 388) as u16)
    }
    if which == 2 {
        apply(
            hwnd,
            (word & !0xfe0) | ((((x * 100 + 194) / 388) as u16) << 5),
        )
    }
}
pub fn minimized() -> bool {
    MINIMIZED.load(Ordering::Relaxed)
}
pub fn bars(peak: u16) -> i32 {
    ((peak as f32 / 32768.).sqrt() * 30.).ceil() as i32
}

pub fn addresses() -> Vec<Ipv4Addr> {
    let mut len = 16384u32;
    let mut out = Vec::new();
    unsafe {
        for _ in 0..3 {
            let mut storage = vec![0u64; (len as usize).div_ceil(8)];
            let mut a = storage.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
            let rc = GetAdaptersAddresses(
                AF_INET as u32,
                GAA_FLAG_INCLUDE_GATEWAYS,
                null(),
                a,
                &mut len,
            );
            if rc == ERROR_BUFFER_OVERFLOW {
                continue;
            }
            if rc != 0 {
                break;
            }
            while let Some(info) = a.as_ref() {
                if info.OperStatus == 1 {
                    let mut unicast = info.FirstUnicastAddress;
                    while let Some(u) = unicast.as_ref() {
                        let s = u.Address.lpSockaddr;
                        if !s.is_null() && (*s).sa_family == AF_INET {
                            let ip = Ipv4Addr::from(
                                (*s.cast::<SOCKADDR_IN>())
                                    .sin_addr
                                    .S_un
                                    .S_addr
                                    .to_ne_bytes(),
                            );
                            if ip.is_private() {
                                out.push((info.FirstGatewayAddress.is_null(), info.Ipv4Metric, ip));
                            }
                        }
                        unicast = u.Next;
                    }
                }
                a = info.Next;
            }
            break;
        }
    }
    out.sort();
    out.into_iter().map(|a| a.2).collect()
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
            DT_WORDBREAK | DT_NOPREFIX,
        );
        SelectObject(self.dc, orig);
        DeleteObject(f);
    }
    unsafe fn slider(&self, y: i32, value: i32, max: i32) {
        let x = 34 + 388 * value / max;
        self.rect(34, y - 3, 423, y + 4, 3, 0x384951);
        if x > 34 {
            self.rect(34, y - 3, x, y + 4, 3, MINT)
        }
        self.rect(x - 8, y - 8, x + 9, y + 9, 9, MINT);
        self.rect(x - 3, y - 3, x + 4, y + 4, 4, BG);
    }
    unsafe fn controls(&self, state: &crate::State) {
        let word = preferences::voice();
        let gain = (word & 31) as i32 - 12;
        let noise = ((word >> 5) & 127) as i32;
        let clarity = word & 4096 != 0;
        self.rect(26, 379, 430, 381, 0, 0x304047);
        self.label(26, 391, 17, 600, WHITE, "Mic gain");
        self.label(354, 391, 16, 600, MINT, &format!("{gain:+} dB"));
        self.slider(436, gain + 12, 30);
        for (i, (g, title)) in [(-6, "Low"), (3, "Medium"), (10, "High")]
            .iter()
            .enumerate()
        {
            let x = 26 + 138 * i as i32;
            let selected = gain == *g;
            self.rect(
                x,
                455,
                x + 128,
                489,
                10,
                if selected { MINT } else { PANEL },
            );
            self.label(
                x + [50, 35, 47][i],
                461,
                15,
                600,
                if selected { BG } else { WHITE },
                title,
            );
        }
        self.label(26, 505, 17, 600, WHITE, "Noise suppression");
        self.label(
            366,
            505,
            16,
            600,
            MINT,
            &if noise == 0 {
                "Off".into()
            } else {
                format!("{noise}%")
            },
        );
        self.slider(549, noise, 100);
        self.label(26, 574, 17, 600, WHITE, "Voice clarity");
        self.label(
            26,
            598,
            13,
            400,
            DIM,
            "Reduce rumble and smooth loud speech.",
        );
        self.rect(
            378,
            582,
            430,
            611,
            15,
            if clarity { MINT } else { 0x405058 },
        );
        let x = if clarity { 404 } else { 382 };
        self.rect(x, 586, x + 22, 608, 11, if clarity { BG } else { WHITE });
        if state.remembered {
            self.label(26, 635, 14, 500, DIM, "Phone remembered");
            if state.phone.is_none() {
                self.rect(296, 627, 430, 659, 10, PANEL);
                self.label(318, 633, 14, 600, WARN, "Forget phone");
            } else {
                self.label(289, 635, 14, 500, MINT, "Settings synced");
            }
        } else {
            self.label(
                26,
                635,
                14,
                400,
                DIM,
                "Pair once with PinMic 1.2 on Android.",
            );
        }
    }
    unsafe fn paint(&self) {
        SetBkMode(self.dc, TRANSPARENT as i32);
        let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
        self.rect(-2, -2, WIDTH + 2, HEIGHT + 2, 0, BG);
        // Release the audio state mutex before any text or graphics work.
        let state = UI.get().unwrap().lock().unwrap().clone();
        self.rect(26, 24, 68, 66, 12, MINT);
        for (i, h) in [10, 20, 29, 16, 9].iter().enumerate() {
            let x = 33 + 6 * i as i32;
            self.rect(x, 45 - h / 2, x + 4, 45 + h / 2 + 1, 2, BG);
        }
        self.label(80, 25, 27, 700, WHITE, "PinMic");
        self.label(180, 36, 13, 500, DIM, "1.2.1");
        let error = state.err.is_some() || state.ips.is_empty();
        let live = state.phone.is_some();
        let (badge, color) = if error {
            ("OFFLINE", WARN)
        } else if live {
            ("LIVE", MINT)
        } else {
            ("READY", MINT)
        };
        self.rect(323, 29, 430, 61, 16, PANEL);
        self.rect(337, 41, 346, 50, 5, color);
        self.label(355, 35, 14, 650, color, badge);
        if error {
            self.label(26, 105, 25, 600, WHITE, "Setup needed");
            self.label(
                26,
                155,
                17,
                400,
                WARN,
                state
                    .err
                    .as_deref()
                    .unwrap_or("Join the same private network as your phone, then reopen PinMic."),
            );
            self.label(
                26,
                330,
                16,
                400,
                DIM,
                "Close this window and try again after the change.",
            );
        } else {
            if let Some(addr) = state.phone {
                self.label(26, 96, 23, 600, WHITE, "Microphone connected");
                self.label(
                    26,
                    135,
                    16,
                    400,
                    DIM,
                    &format!("Android   /   {}   /   48 kHz mono", addr.ip()),
                );
                self.rect(26, 184, 430, 306, 16, PANEL);
                self.label(46, 201, 14, 600, DIM, "INPUT LEVEL");
                let level = bars(state.peak);
                for i in 0..30 {
                    let x = 47 + i * 12;
                    self.rect(
                        x,
                        237,
                        x + 9,
                        269,
                        3,
                        if i < level { MINT } else { 0x36474F },
                    );
                }
                self.label(
                    46,
                    276,
                    13,
                    400,
                    DIM,
                    &format!(
                        "{} missed packets   /   {} buffer warnings",
                        state.missed, state.warnings
                    ),
                );
            } else {
                self.label(
                    26,
                    92,
                    23,
                    600,
                    WHITE,
                    if state.remembered {
                        "Ready for your phone"
                    } else {
                        "Connect your phone"
                    },
                );
                self.label(
                    26,
                    129,
                    16,
                    400,
                    DIM,
                    if state.remembered {
                        "Open PinMic on Android to reconnect."
                    } else {
                        "Enter these details in PinMic on Android."
                    },
                );
                self.rect(26, 173, 430, 298, 16, PANEL);
                self.label(45, 194, 16, 500, DIM, "PC address");
                self.label(185, 187, 24, 600, WHITE, &state.ips[0].to_string());
                self.rect(45, 231, 410, 233, 0, 0x35464E);
                self.label(45, 253, 16, 500, DIM, "Pairing code");
                self.label(185, 243, 30, 650, MINT, &state.pin);
                if state.ips.len() > 1 {
                    let others = state
                        .ips
                        .iter()
                        .skip(1)
                        .take(2)
                        .map(|x| x.to_string())
                        .collect::<Vec<_>>()
                        .join("   /   ");
                    self.label(
                        28,
                        305,
                        13,
                        400,
                        DIM,
                        &format!("Other adapters    {others}"),
                    );
                }
            }
            self.label(26, 329, 13, 600, DIM, "WINDOWS MICROPHONE");
            self.label(
                26,
                347,
                17,
                600,
                WHITE,
                "Virtual Mic (Virtual Mic for AudioRelay)",
            );
            self.controls(&state);
        }
        SelectObject(self.dc, pen);
    }
}
unsafe extern "system" fn wnd(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_DESTROY => {
            let _ = preferences::save_voice();
            PostQuitMessage(0);
            0
        }
        WM_ERASEBKGND => 1,
        WM_LBUTTONDOWN => {
            let (x, y) = position(hwnd, l);
            let word = preferences::voice();
            let state = UI.get().unwrap().lock().unwrap().clone();
            if state.err.is_some() || state.ips.is_empty() || !(20..=436).contains(&x) {
                return 0;
            }
            if (419..=452).contains(&y) || (532..=566).contains(&y) {
                let which = if y < 500 { 1 } else { 2 };
                DRAG.store(which, Ordering::Relaxed);
                SetCapture(hwnd);
                slide(hwnd, x, which);
            } else if (455..=489).contains(&y) && (26..430).contains(&x) && (x - 26) % 138 < 128 {
                apply(hwnd, (word & !31) | [6, 15, 22][((x - 26) / 138) as usize]);
            } else if (571..=618).contains(&y) {
                apply(hwnd, word ^ 4096)
            } else if x >= 296
                && (627..=659).contains(&y)
                && state.remembered
                && state.phone.is_none()
                && MessageBoxW(
                    hwnd,
                    w!("Remove the saved pairing? Your phone will need a new code."),
                    w!("Forget phone"),
                    MB_OKCANCEL | MB_ICONQUESTION,
                ) == IDOK
            {
                if preferences::forget().is_ok() {
                    UI.get().unwrap().lock().unwrap().remembered = false;
                    InvalidateRect(hwnd, null(), 0);
                } else {
                    MessageBoxW(
                        hwnd,
                        w!("Could not remove the saved pairing."),
                        w!("PinMic"),
                        MB_ICONERROR,
                    );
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
            let _ = preferences::save_voice();
            0
        }
        WM_SIZE => {
            MINIMIZED.store(w == SIZE_MINIMIZED as usize, Ordering::Relaxed);
            DefWindowProcW(hwnd, msg, w, l)
        }
        WM_ACTIVATE if w & 0xffff != WA_INACTIVE as usize => {
            let ips = addresses();
            let mut s = UI.get().unwrap().lock().unwrap();
            if s.ips != ips {
                s.ips = ips;
                InvalidateRect(hwnd, null(), 0);
            }
            drop(s);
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
pub fn show(ready: impl FnOnce(usize)) {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        let inst = GetModuleHandleW(null());
        let name = w!("PinMicReceiver");
        let class = WNDCLASSW {
            hInstance: inst,
            lpfnWndProc: Some(wnd),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hIcon: LoadIconW(inst, std::ptr::without_provenance::<u16>(1)),
            lpszClassName: name,
            ..Default::default()
        };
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
            w!("PinMic  |  Phone microphone"),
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
        ready(hwnd as usize);
        ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
