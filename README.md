<img src="assets/icon.png" alt="SmoothScroll icon" width="72" height="72" />

# SmoothScroll

Native Windows system tray utility in Rust that brings macOS Chrome style smooth scrolling with velocity inertia to Chromium browsers and selected Windows apps.

## Features
* Framerate independent exponential velocity decay and flick acceleration synced to display refresh rate via Windows high resolution waitable timers
* Vertical wheel inertia and horizontal inertia via tilt wheel or Shift plus vertical wheel
* Instant direction reversal with zero lag fighting
* Automatic momentum cancellation on mouse click, cursor leaving target window, or Ctrl, Alt, and Win modifiers
* Strict executable path or filename filtering with live hot reload from `config.json`
* Single standalone binary with zero external Cargo dependencies and near zero idle CPU usage
* System tray icon with left click pause toggle and right click menu (Pause or Resume, Open Config, Reload Config, Reset Defaults, Exit)

## Build
Run from the repository root with Rust installed:

```powershell
cargo test
cargo build --release
```

Copy `target\release\SmoothScroll.exe` beside your desired folder and launch it. On first run, `config.json` is created automatically beside the executable.

## Configuration
Edit `config.json` and save to apply changes live:
* `enabled`: toggle smoothing on or off
* `target_hz`: `0` auto detects current display refresh rate (30 to 500 Hz)
* `friction`: decay rate (lower values glide longer, higher values stop tighter)
* `step_multiplier` and `horizontal_step_multiplier`: base scroll distance scale per wheel tick
* `accel_window_ms`, `accel_max_multiplier`, `accel_exponent`, `accel_min_raw_delta`: rapid flick acceleration curve
* `max_velocity` and `stop_velocity`: speed cap and coast cutoff
* `shift_horizontal_enabled`: route Shift plus vertical wheel to horizontal inertia
* `invert_vertical`, `invert_horizontal`, `invert_shift_horizontal`: direction inversion toggles
* `cancel_on_click`: stop active momentum when clicking inside a target window
* `target_exe_paths`: full executable paths or executable filenames (such as `"Discord.exe"`) to smooth

## Browser Note
For Chromium based browsers, open `chrome://flags`, set `Smooth Scrolling` to `Disabled`, and relaunch so the browser does not double smooth incoming fractional wheel frames.
