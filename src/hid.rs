use crate::engine::{Finger, Frame};
use std::{
    io,
    mem::{size_of, zeroed},
    ptr::null_mut,
};
use windows_sys::Win32::{Devices::HumanInterfaceDevice::*, Foundation::*, UI::Input::*};

const PAGE_DIGITIZER: u16 = 0x0d;
const USAGE_TOUCHPAD: u16 = 5;

pub struct Descriptor {
    // Owned, aligned copy of the opaque preparsed data returned by user32.
    data: Vec<usize>,
    fields: Vec<HIDP_VALUE_CAPS>,
    switches: Vec<HIDP_BUTTON_CAPS>,
}

pub fn storage(bytes: u32) -> Vec<usize> {
    vec![0; (bytes as usize).div_ceil(size_of::<usize>())]
}

impl Descriptor {
    // SAFETY: handle is supplied by Raw Input. All parser calls borrow the owned
    // descriptor and bound output buffers by the lengths requested by Windows.
    /// # Safety
    /// The handle must be a live device supplied by Windows Raw Input.
    pub unsafe fn read(device: HANDLE) -> Result<Self, String> {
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

    /// # Safety
    /// The stored capabilities must originate from a successful HID parser call.
    pub unsafe fn describe(&self) {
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

    /// # Safety
    /// Supply a complete input report from the device owning this descriptor.
    pub unsafe fn decode(&self, report: &[u8], verbose: bool) -> Option<Frame> {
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
        let mut frame = Frame::default();
        let mut slots = 0;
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
            slots += 1;
            let (Some(x), Some(y)) = (value(1, link, 0x30), value(1, link, 0x31)) else {
                frame.invalid = true;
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
                    .and_then(|f| crate::normalize(raw, f.BitSize, f.LogicalMin, f.LogicalMax))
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
            let id = value(PAGE_DIGITIZER, link, 0x51);
            if verbose {
                println!("collection={link} id={:?} tip={tips:?} x={x} y={y} count={:?} confidence={confidence:?} nx={:?} ny={:?}", value(PAGE_DIGITIZER,link,0x51), value(PAGE_DIGITIZER,0,0x54),axis(0x30,x),axis(0x31,y));
            }
            if tips.is_none() {
                frame.invalid = true;
            }
            if tips == Some(true) {
                match (id, axis(0x30, x), axis(0x31, y)) {
                    (Some(id), Some(nx), Some(ny))
                        if frame.n < 5
                            && confidence != Some(false)
                            && !frame.fingers[..frame.n].iter().any(|f| f.id == id) =>
                    {
                        frame.fingers[frame.n] = Finger {
                            id,
                            x: nx as f32,
                            y: ny as f32,
                        };
                        frame.n += 1;
                    }
                    _ => frame.invalid = true,
                }
            }
        }
        // Contact Count includes records with Tip Switch clear (lift-off).
        // Counts above the available slots indicate an incomplete hybrid frame.
        if let Some(count) = value(PAGE_DIGITIZER, 0, 0x54) {
            frame.invalid |= !complete_report(slots, count, frame.n);
        }
        (slots > 0).then_some(frame)
    }
    /// # Safety
    /// The axis capabilities must originate from the associated HID descriptor.
    pub unsafe fn aspect(&self) -> Option<f32> {
        let a = |u| {
            self.fields.iter().find(|f| {
                f.UsagePage == 1
                    && f.Anonymous.NotRange.Usage == u
                    && f.PhysicalMax > f.PhysicalMin
                    && f.Units != 0
            })
        };
        let (x, y) = (a(0x30)?, a(0x31)?);
        if x.Units != y.Units || x.UnitsExp != y.UnitsExp {
            return None;
        }
        Some((x.PhysicalMax - x.PhysicalMin) as f32 / (y.PhysicalMax - y.PhysicalMin) as f32)
    }
}

fn complete_report(slots: u32, records: u32, tips_down: usize) -> bool {
    records <= slots && tips_down <= records as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        engine::{Engine, Finger},
        model::Profile,
    };

    #[test]
    fn lift_rearms_after_a_center_contact() {
        let mut engine = Engine::default();
        let profile = Profile::default();
        let mut sample = Frame {
            n: 1,
            ..Default::default()
        };
        sample.fingers[0] = Finger {
            id: 0,
            x: 0.5,
            y: 0.5,
        };
        assert!(engine.update(&profile, &sample, 0).is_none());
        let lifted = Frame {
            invalid: !complete_report(5, 1, 0),
            ..Default::default()
        };
        engine.update(&profile, &lifted, 50);
        sample.fingers[0].x = 0.96;
        engine.update(&profile, &sample, 100);
        sample.fingers[0].y = 0.25;
        assert_eq!(engine.update(&profile, &sample, 200).unwrap().zone, 5);
    }

    #[test]
    fn partial_lifts_and_hybrid_reports_are_distinct() {
        assert!(complete_report(5, 2, 1));
        assert!(!complete_report(1, 2, 1));
        assert!(!complete_report(1, 0, 1));
    }
}
