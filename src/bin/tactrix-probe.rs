use std::{
    collections::HashMap,
    io,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::*, WindowsAndMessaging::*},
};

use tactrix::hid::{storage, Descriptor};
const PAGE_DIGITIZER: u16 = 0x0d;
const USAGE_TOUCHPAD: u16 = 5;

#[derive(Default)]
struct Capture {
    devices: HashMap<usize, Descriptor>,
    reports: u64,
    active_reports: u64,
}

impl Capture {
    unsafe fn packet(&mut self, input: HRAWINPUT) {
        let header = size_of::<RAWINPUTHEADER>() as u32;
        let mut bytes = 0;
        if GetRawInputData(input, RID_INPUT, null_mut(), &mut bytes, header) != 0
            || bytes < header + 8
        {
            return;
        }
        let mut buffer = storage(bytes);
        if GetRawInputData(
            input,
            RID_INPUT,
            buffer.as_mut_ptr().cast(),
            &mut bytes,
            header,
        ) != bytes
        {
            return;
        }
        let raw = &*buffer.as_ptr().cast::<RAWINPUTHEADER>();
        if raw.dwType != RIM_TYPEHID {
            return;
        }
        let Some(descriptor) = self.devices.get(&(raw.hDevice as usize)) else {
            return;
        };
        let data = std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), bytes as usize);
        let payload = &data[header as usize..];
        let width = u32::from_ne_bytes(payload[..4].try_into().unwrap()) as usize;
        let count = u32::from_ne_bytes(payload[4..8].try_into().unwrap()) as usize;
        if width == 0 || count > (payload.len() - 8) / width {
            return;
        }
        for report in payload[8..].chunks_exact(width).take(count) {
            self.reports += 1;
            self.active_reports +=
                u64::from(descriptor.decode(report, true).is_some_and(|f| f.n > 0));
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_INPUT {
        // All dispatch occurs on the owning thread. The state outlives the window.
        let capture = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Capture;
        if let Some(state) = capture.as_mut() {
            state.packet(l as HRAWINPUT);
        }
    } else if msg == WM_TIMER {
        PostQuitMessage(0);
    }
    DefWindowProcW(hwnd, msg, w, l)
}

unsafe fn run(seconds: u32) -> Result<(), String> {
    let err = || io::Error::last_os_error().to_string();
    let mut count = 0;
    let stride = size_of::<RAWINPUTDEVICELIST>() as u32;
    if GetRawInputDeviceList(null_mut(), &mut count, stride) == u32::MAX {
        return Err(err());
    }
    let mut list = vec![zeroed::<RAWINPUTDEVICELIST>(); count as usize];
    let got = GetRawInputDeviceList(list.as_mut_ptr(), &mut count, stride);
    if got == u32::MAX {
        return Err(err());
    }
    let mut capture = Capture::default();
    for dev in list
        .into_iter()
        .take(got as usize)
        .filter(|d| d.dwType == RIM_TYPEHID)
    {
        if let Ok(desc) = Descriptor::read(dev.hDevice) {
            let mut info = zeroed::<RID_DEVICE_INFO>();
            info.cbSize = size_of::<RID_DEVICE_INFO>() as u32;
            let mut len = info.cbSize;
            if GetRawInputDeviceInfoW(
                dev.hDevice,
                RIDI_DEVICEINFO,
                (&mut info as *mut RID_DEVICE_INFO).cast(),
                &mut len,
            ) != u32::MAX
            {
                println!(
                    "Touchpad VID={:04x} PID={:04x}",
                    info.Anonymous.hid.dwVendorId, info.Anonymous.hid.dwProductId
                );
            }
            desc.describe();
            capture.devices.insert(dev.hDevice as usize, desc);
        }
    }
    if capture.devices.is_empty() {
        return Err("No readable Precision Touchpad HID collection in this Windows session".into());
    }
    let class: Vec<u16> = "TactrixHardwareProbe\0".encode_utf16().collect();
    let instance = GetModuleHandleW(null());
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        ..zeroed()
    };
    if RegisterClassW(&wc) == 0 {
        return Err(err());
    }
    let hwnd = CreateWindowExW(
        0,
        class.as_ptr(),
        class.as_ptr(),
        0,
        0,
        0,
        0,
        0,
        HWND_MESSAGE,
        null_mut(),
        instance,
        null(),
    );
    if hwnd.is_null() {
        return Err(err());
    }
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, &mut capture as *mut Capture as isize);
    let device = RAWINPUTDEVICE {
        usUsagePage: PAGE_DIGITIZER,
        usUsage: USAGE_TOUCHPAD,
        dwFlags: RIDEV_INPUTSINK,
        hwndTarget: hwnd,
    };
    if RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) == 0
        || SetTimer(hwnd, 1, seconds * 1000, None) == 0
    {
        return Err(err());
    }
    println!("Listening for {seconds}s. Slide along each edge, then use two fingers together.");
    let mut message = zeroed();
    loop {
        match GetMessageW(&mut message, null_mut(), 0, 0) {
            0 => break,
            -1 => return Err(err()),
            _ => {
                DispatchMessageW(&message);
            }
        }
    }
    DestroyWindow(hwnd);
    println!(
        "Received {} touchpad reports, {} with a tip switch down.",
        capture.reports, capture.active_reports
    );
    Ok(())
}

fn main() {
    let seconds = std::env::args().nth(1).map_or(Ok(15), |s| s.parse::<u32>());
    let result = match seconds {
        Ok(s @ 1..=300) => unsafe { run(s) },
        _ => Err("Usage: tactrix-probe [seconds: 1 through 300]".into()),
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1)
    }
}
