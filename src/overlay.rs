use crate::actions::wide;
use std::{
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
};
use tactrix::model::Config;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};
pub struct Overlay {
    window: HWND,
    level: i32,
    title: String,
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_NCHITTEST {
        return HTTRANSPARENT as LRESULT;
    }
    if m == WM_PAINT {
        let mut ps = zeroed();
        let dc = BeginPaint(h, &mut ps);
        let mut r = zeroed();
        GetClientRect(h, &mut r);
        let paint = |r: &RECT, color: u32| {
            let brush = CreateSolidBrush(color);
            FillRect(dc, r, brush);
            DeleteObject(brush);
        };
        paint(&r, 0x241b1c);
        let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Overlay;
        if let Some(osd) = p.as_ref() {
            let dpi = GetDpiForWindow(h).max(96) as i32;
            let s = |v: i32| v * dpi / 96;
            let font = CreateFontW(
                -s(15),
                0,
                0,
                0,
                500,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide("Segoe UI").as_ptr(),
            );
            let old = SelectObject(dc, font);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0xf7eff1);
            let mut text = RECT {
                left: s(18),
                top: s(8),
                right: r.right - s(18),
                bottom: r.bottom - s(15),
            };
            let t = wide(&osd.title);
            DrawTextW(
                dc,
                t.as_ptr(),
                -1,
                &mut text,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            let percent = wide(&format!("{}%", osd.level));
            DrawTextW(
                dc,
                percent.as_ptr(),
                -1,
                &mut text,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
            );
            let mut bar = RECT {
                left: text.left,
                top: r.bottom - s(13),
                right: text.right,
                bottom: r.bottom - s(9),
            };
            paint(&bar, 0x493e40);
            bar.right = bar.left + (bar.right - bar.left) * osd.level / 100;
            paint(&bar, 0xff94ad);
            SelectObject(dc, old);
            DeleteObject(font);
        }
        EndPaint(h, &ps);
        return 0;
    }
    DefWindowProcW(h, m, w, l)
}
impl Overlay {
    pub unsafe fn new(inst: HINSTANCE) -> Box<Self> {
        let class = wide("Tactrix.Overlay");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: inst,
            lpszClassName: class.as_ptr(),
            ..zeroed()
        };
        RegisterClassW(&wc);
        let window = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        let mut state = Box::new(Self {
            window,
            level: 0,
            title: String::new(),
        });
        SetWindowLongPtrW(window, GWLP_USERDATA, &mut *state as *mut Self as isize);
        state
    }
    pub unsafe fn show(&mut self, c: &Config, title: &str, level: i32, host: HWND) {
        self.level = level;
        self.title = title.into();
        let target = GetForegroundWindow();
        let dpi = GetDpiForWindow(target).max(96) as i32;
        let s = |v: i32| v * dpi / 96;
        let mut m: MONITORINFO = zeroed();
        m.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromWindow(target, MONITOR_DEFAULTTONEAREST), &mut m) == 0 {
            return;
        }
        let r = m.rcWork;
        let width = s(c.overlay_width);
        let height = s(58);
        let x = (r.left + r.right - width) / 2;
        let y = if c.overlay_top {
            r.top + s(34)
        } else {
            r.bottom - s(34) - height
        };
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, s(18), s(18));
        if SetWindowRgn(self.window, region, 0) == 0 {
            DeleteObject(region);
        }
        SetLayeredWindowAttributes(self.window, 0, c.opacity, LWA_ALPHA);
        SetWindowPos(
            self.window,
            HWND_TOPMOST,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        InvalidateRect(self.window, null(), 0);
        SetTimer(host, 2, c.duration, None);
    }
    pub unsafe fn hide(&self) {
        ShowWindow(self.window, SW_HIDE);
    }
    pub unsafe fn close(&self) {
        DestroyWindow(self.window);
    }
}
