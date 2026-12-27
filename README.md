# Tactrix

Your trackpad. Your rules.

Tactrix is a native Windows x64 desktop utility for configuring physical touchpad edges and corners. This development build includes the gesture engine, interactive editor and a separate hardware probe.

![Tactrix dashboard showing the editable right edge](docs/dashboard.png)

## Run Tactrix

Download [tactrix.exe](dist/tactrix.exe?raw=true) and double-click it. A Windows Precision Touchpad exposing parallel contact reports through Raw Input is required for gestures. The app runs under your Windows account. Rust is needed only to build from source.

Select an edge or corner to edit its assignment. Drag the highlighted boundary or edit its percentage. Changes apply immediately and save under `%LOCALAPPDATA%\Tactrix\settings.json`. Use **Live preview** to see physical contacts and test recognition with actions suspended.

| Region | Initial assignment |
| --- | --- |
| Left edge | Swipe up or down for internal panel brightness |
| Right edge | Swipe up or down for system volume |
| Top edge | Swipe horizontally to switch applications |
| Bottom edge | Swipe horizontally for the previous or next track |
| Corners and main area | Custom actions disabled |

One-finger edge sliders hold the Windows pointer after activation and release it on lift. A small initial movement is possible before recognition. This briefly holds an external mouse too. Disable **Settings → Hold cursor during one-finger edge sliders** to allow unrestricted motion. Live preview leaves the pointer free. A stroke must begin inside the assigned region. Disabled corners reserve their space. At an overlap, the region drawn on top wins.

## Controls

- Select **Gestures** to review assignments. Each zone supports a horizontal or vertical gesture, tap, double tap or hold. Advanced settings control finger count, direction, activation, cooldown and velocity scaling.
- Use **Actions** to assign volume, brightness, microphone or speaker mute, media keys, window management, desktop shortcuts or an explicit file or website target. Keyboard sequences accept comma-separated chords such as `Ctrl+Shift+P, Enter`. Sensitive assignments ask for confirmation.
- Use **Profiles** to duplicate and name profiles, match foreground executable names and set exclusions. Gaming mode suspends gestures. Automatic profiles return to Default when nothing matches.
- Press **Ctrl+Alt+F12** to pause or resume. **Settings** also provides a pause control. The status bar reports a shortcut conflict if Windows cannot register the global shortcut.
- Closing the window hides it in the Windows notification area while gestures stay active. Open the hidden-icons arrow and click the purple Tactrix icon to restore the editor. Windows may also show the icon directly on the taskbar. Use **Settings → Exit application** or the tray menu to quit.
- **Settings** includes optional launch at sign-in, import/export and battery-saving preview updates. **Appearance** controls overlays. **Diagnostics** exports a local report.

To uninstall, turn off launch at sign-in, exit Tactrix and remove the executable. The settings directory can be removed separately. Keep a copy first if you want to retain your profiles.

## Compatibility and validation

The Zephyrus G14 GA403UU exposed five contact collections. A user capture confirmed real single-finger coordinates. Local checks exercised settings persistence, synthetic recognition, desktop startup, minimize/restore, and reading the default speaker and internal brightness endpoints. Physical edge-to-action, multi-finger behavior, sleep/resume and additional laptop models still need acceptance testing.

This build provides internal-panel WMI brightness. External DDC/CI brightness, vendor keyboard lighting, radio controls and changing the system audio output are unavailable. Hybrid input reports with incomplete per-frame contact sets are rejected. See [hardware findings and measurements](docs/hardware.md).

## Build and test

On Windows x64, install stable Rust and its matching native linker. The CI workflow uses the MSVC target.

~~~powershell
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release --locked
~~~

The build produces `target/release/tactrix.exe` and `target/release/tactrix-probe.exe`. To check audio and display endpoint availability on a laptop, run `cargo test --bin tactrix physical_audio_and_brightness_endpoints -- --ignored`. This check reads the current levels.

## Troubleshooting

- **No contacts in preview** — Check the touchpad is enabled and run the [probe](dist/tactrix-probe.exe?raw=true) in the local Windows session. Use `.\tactrix-probe.exe 30` in PowerShell and touch the pad during capture. The final line reports whether a physical tip was down.
- **Gesture appears in preview but no action runs** — Turn off Live preview to execute actions. Check enabled state, selected profile, exclusions, gaming mode and the global pause control.
- **Brightness or a shortcut fails** — Check the status bar for the Windows error. Firmware must expose WMI brightness. Windows can restrict input sent to elevated applications.
- **Settings became unreadable** — On startup Tactrix attempts to preserve the invalid file next to settings.json and loads defaults. Use Settings to import a known-good export.
