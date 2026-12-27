# Hardware investigation

## G14 GA403UU

The probe identified a digitizer touchpad collection with VID 093A and PID 3011. Input report 84 declares five finger collections. Each has a contact ID, absolute X and Y, a tip switch and a confidence bit. The report also carries contact count and scan time.

| Axis | Logical range | HID physical range | Reported span |
| --- | --- | --- | --- |
| X | 0–3911 | 0–1242 | 124.2 mm |
| Y | 0–2382 | 0–756 | 75.6 mm |

Both axes use HID unit 0x11 (centimeters) and signed decimal exponent -2. The descriptor exposes no standard pressure, contact width or contact height input field. Vendor-defined fields have unknown semantics.

## Input path

The probe registers only digitizer page 0x0D, usage 0x05, using a message-only window with RIDEV_INPUTSINK. The Windows HID parser decodes reports with the device’s own preparsed data. Tip and confidence states are read separately. Report fields stay associated with the originating collection and device. Listening does not request exclusive input, suppress the pointer or override system gestures.

The newer Windows touchpad-capable window API delivers gesture-targeted pointer events and is relevant for controls inside a foreground window. Physical background edge recognition needs the initial contact even for a one-finger movement. EdgeSlide documents background digitizer Raw Input for this purpose. The probe uses an independent Rust implementation. [Microsoft touchpad input](https://learn.microsoft.com/en-us/windows/win32/input-precisiontouchpad/precision-touchpad-portal) · [EdgeSlide](https://github.com/puttingpixelstogether-ops/edgeslide)

## Physical acceptance

Use a local interactive session. For each edge, check the normalized starting position and motion, then start in the center and cross the edge. Verify that contact IDs persist through a stroke, that separate fingers have distinct IDs and that lifting each finger clears its tip. Exercise clicking, dragging, scrolling, pinching and Windows three- and four-finger gestures during capture. Descriptor inspection and synthetic normalization tests do not establish these outcomes.

## Distribution

Rustyard accepts registry entries for open-source Rust projects and reads release information from GitHub. Its official instructions specify a TOML entry under registry/apps. A listing needs the actual repository, an approved open-source license and a usable published release before installation can be tested. [Rustyard contribution guide](https://github.com/rustyardorg/rustyard/blob/main/CONTRIBUTING.md)

## Local validation for the 0.2 desktop build

The G14 user capture contained 2,537 reports, including 2,528 with a tip down. An active contact was decoded near normalized (0.379, 0.728). This validates absolute single-finger input.

One local x64 desktop smoke run used isolated settings with gestures disabled, the tray disabled and the editor visible. Time to editor window discovery was 0.14 s. Working set and private memory were 107.20 / 109.17 MiB open and 107.55 / 99.46 MiB minimized. Process CPU time increased by 0.016 s during a three-second minimized idle sample. Closing minimized the editor and restoring the same window succeeded. A short idle sample cannot establish sustained CPU or battery use. Memory currently exceeds the background target. Active gesture CPU and full physical action latency have yet to be measured.

