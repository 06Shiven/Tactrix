use std::{
    collections::HashMap,
    io,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Devices::HumanInterfaceDevice::*,
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::*, WindowsAndMessaging::*},
};

const PAGE_DIGITIZER: u16 = 0x0d;
const USAGE_TOUCHPAD: u16 = 5;

struct Descriptor {
    // Owned, aligned copy of the opaque preparsed data returned by user32.
    data: Vec<usize>,
    fields: Vec<HIDP_VALUE_CAPS>,
    switches: Vec<HIDP_BUTTON_CAPS>,
}

fn storage(bytes: u32) -> Vec<usize> {
    vec![0; (bytes as usize).div_ceil(size_of::<usize>())]
}

impl Descriptor {
    // SAFETY: handle is supplied by Raw Input. All parser calls borrow the owned
    // descriptor and bound output buffers by the lengths requested by Windows.
    unsafe fn read(device: HANDLE) -> Result<Self, String> {
        let mut bytes = 0;
        if GetRawInputDeviceInfoW(device, RIDI_PREPARSEDDATA, null_mut(), &mut bytes) == u32::MAX
            || bytes == 0
        {
            return Err(io::Error::last_os_error().to_string());
        }
        let mut data = storage(bytes);
        if GetRawInputDeviceInfoW(
            device,
            RIDI_PREPARSEDDATA,
            data.as_mut_ptr().cast(),
            &mut bytes,
        ) == u32::MAX
        {
            return Err(io::Error::last_os_error().to_string());
        }
        let pp = data.as_ptr() as isize;
        let mut caps = zeroed::<HIDP_CAPS>();
        if HidP_GetCaps(pp, &mut caps) != HIDP_STATUS_SUCCESS
            || (caps.UsagePage, caps.Usage) != (PAGE_DIGITIZER, USAGE_TOUCHPAD)
        {
            return Err("Not a precision touchpad collection".into());
        }
        let mut n = caps.NumberInputValueCaps;
        let mut fields = vec![zeroed(); n as usize];
        if n > 0
            && HidP_GetValueCaps(HidP_Input, fields.as_mut_ptr(), &mut n, pp) != HIDP_STATUS_SUCCESS
        {
            return Err("Unable to read input value capabilities".into());
        }
        fields.truncate(n as usize);
        n = caps.NumberInputButtonCaps;
        let mut switches = vec![zeroed(); n as usize];
        if n > 0
            && HidP_GetButtonCaps(HidP_Input, switches.as_mut_ptr(), &mut n, pp)
                != HIDP_STATUS_SUCCESS
        {
            return Err("Unable to read input button capabilities".into());
        }
        switches.truncate(n as usize);
        Ok(Self {
            data,
            fields,
            switches,
        })
    }

    unsafe fn describe(&self) {
        for c in &self.fields {
            println!("value report={} collection={} page={:02x} usage={:02x}..{:02x} logical={}..{} physical={}..{} units={:x} exp={:x}",
                c.ReportID, c.LinkCollection, c.UsagePage, c.Anonymous.Range.UsageMin,
                if c.IsRange != 0 { c.Anonymous.Range.UsageMax } else { c.Anonymous.NotRange.Usage },
                c.LogicalMin,c.LogicalMax,c.PhysicalMin,c.PhysicalMax,c.Units,c.UnitsExp);
        }
        for c in &self.switches {
            println!(
                "switch report={} collection={} page={:02x} usage={:02x}..{:02x}",
                c.ReportID,
                c.LinkCollection,
                c.UsagePage,
                c.Anonymous.Range.UsageMin,
                if c.IsRange != 0 {
                    c.Anonymous.Range.UsageMax
                } else {
                    c.Anonymous.NotRange.Usage
                }
            );
        }
    }

    unsafe fn report(&self, report: &[u8]) -> bool {
        let pp = self.data.as_ptr() as isize;
        let value = |page, link, usage| {
            let mut v = 0;
            (HidP_GetUsageValue(
                HidP_Input,
                page,
                link,
                usage,
                &mut v,
                pp,
                report.as_ptr(),
                report.len() as u32,
            ) == HIDP_STATUS_SUCCESS)
                .then_some(v)
        };
        let mut physical_contact = false;
        for c in &self.fields {
            let usage = c.Anonymous.Range.UsageMin;
            if c.UsagePage != 1
                || !(usage == 0x30
                    || (c.IsRange != 0 && usage < 0x30 && c.Anonymous.Range.UsageMax >= 0x30))
                || (c.ReportID != 0 && Some(&c.ReportID) != report.first())
            {
                continue;
            }
            let link = c.LinkCollection;
            let (Some(x), Some(y)) = (value(1, link, 0x30), value(1, link, 0x31)) else {
                continue;
            };
            let mut pressed = [0u16; 32];
            let mut n = pressed.len() as u32;
            let status = HidP_GetUsages(
                HidP_Input,
                PAGE_DIGITIZER,
                link,
                pressed.as_mut_ptr(),
                &mut n,
                pp,
                report.as_ptr().cast_mut(),
                report.len() as u32,
            );
            let tips =
                (status == HIDP_STATUS_SUCCESS).then(|| pressed[..n as usize].contains(&0x42));
            if tips == Some(true) {
                physical_contact = true;
            }
            let axis = |usage, raw| {
                self.fields
                    .iter()
                    .find(|f| {
                        f.ReportID == c.ReportID
                            && f.LinkCollection == link
                            && f.UsagePage == 1
                            && f.Anonymous.Range.UsageMin <= usage
                            && usage
                                <= if f.IsRange != 0 {
                                    f.Anonymous.Range.UsageMax
                                } else {
                                    f.Anonymous.NotRange.Usage
                                }
                    })
                    .and_then(|f| tactrix::normalize(raw, f.BitSize, f.LogicalMin, f.LogicalMax))
            };
            let confidence = (status == HIDP_STATUS_SUCCESS
                && self.switches.iter().any(|s| {
                    s.LinkCollection == link
                        && s.UsagePage == PAGE_DIGITIZER
                        && s.Anonymous.Range.UsageMin <= 0x47
                        && (if s.IsRange != 0 {
                            s.Anonymous.Range.UsageMax
                        } else {
                            s.Anonymous.NotRange.Usage
                        }) >= 0x47
                }))
            .then(|| pressed[..n as usize].contains(&0x47));
            println!("collection={link} id={:?} tip={tips:?} x={x} y={y} count={:?} confidence={confidence:?} nx={:?} ny={:?}", value(PAGE_DIGITIZER,link,0x51), value(PAGE_DIGITIZER,0,0x54),axis(0x30,x),axis(0x31,y));
        }
        physical_contact
    }
}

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
            self.active_reports += u64::from(descriptor.report(report));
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
