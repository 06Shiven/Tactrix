# Tactrix

Your trackpad. Your rules.

Tactrix is a Windows Precision Touchpad customization project in hardware validation. The current executable is a passive diagnostic for Windows x64. It enumerates touchpad HID descriptors and listens for physical contact reports while other applications have focus.

## Run the diagnostic

Open PowerShell in the folder containing the portable executable. Run the following command, then slide one finger along each physical edge, lift it and place two fingers near the center.

~~~powershell
.\tactrix-probe.exe 30
~~~

The optional duration is 1–300 seconds. The probe closes automatically. Each collection row includes the HID contact identifier, tip state, logical coordinates, contact count, confidence flag when available and normalized positions. Use coordinates only from active tips. The count field comes directly from the report and can describe a frame spanning several reports. The summary counts reports containing a pressed tip, rather than counting individual fingers.

To keep a local diagnostic report, append `> touchpad-report.txt` to the command. The probe collects touchpad data only. Removing the executable uninstalls the probe.

## Build and test

On Windows with a Rust x64 toolchain and its linker installed:

~~~powershell
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo build --release --locked --bin tactrix-probe
~~~

The executable is written to `target/release`. End users can run it directly. See [hardware findings](docs/hardware.md) for the G14 descriptor and validation criteria.

## Troubleshooting

If discovery finds no readable precision touchpad collection, check that the touchpad is enabled in Windows and run the probe in the laptop’s local desktop session. If a device is listed but no contacts arrive, touch the pad during the timed capture. Mouse movement cannot validate this path. Capture again after reconnecting a device, since this diagnostic enumerates devices at launch.
