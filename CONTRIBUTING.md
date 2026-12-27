# Contributing

Start from the current main branch and use a Windows x64 Rust toolchain. Run the formatting, lint and test commands in the README before opening a pull request. Include a regression test for changes to contact tracking, geometry, gesture state or configuration persistence.

For hardware changes, document the touchpad VID/PID, descriptor fields used, supported report layout and what you tested on a physical device. Keep simulation results separate from physical observations. Exercise standard cursor movement, click-drag, scrolling and pinch-to-zoom alongside new gesture handling.

For UI changes, check the dashboard on a high-DPI display and after minimizing and restoring it. Include an updated screenshot when the visible behavior changes.
