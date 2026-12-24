<img src="assets/icon.svg" alt="SmoothScroll icon" width="72" height="72" />

# SmoothScroll

Native Windows system tray utility in Rust that brings macOS Chrome style smooth scrolling with velocity inertia to Chromium browsers and selected Windows apps.

## Features
* Per monitor DXGI hardware VBlank lock (`IDXGIOutput::WaitForVBlank`) with refresh scaled phase alignment (`vblank_phase_ratio`, default `0.75`), startup Frame 1 sync, and constant hardware `dt`
* Distance conserving two pole smooth onset curve (`attack_ms`, `attack_instant_ratio`) with sign safe rounding quantization and instant direction reversal
* Automatic Windows `WheelScrollLines` normalization (`normalize_wheel_lines`) so changing Windows scroll lines preserves identical scroll speed
* Zero per frame heap allocation hot path, elevated process priority (`ABOVE_NORMAL_PRIORITY_CLASS`) and worker thread priority (`THREAD_PRIORITY_HIGHEST`), and zero idle CPU usage
* Automatic per monitor refresh rate tracking under the cursor (cached per monitor with a 10 second TTL) when `target_hz` is `0`
* Hybrid waitable timer plus spin tail fallback pacer when `vsync_lock` is disabled or DXGI output lookup is unavailable
* Vertical wheel inertia and horizontal inertia via tilt wheel or Shift plus vertical wheel
* Automatic momentum cancellation on mouse click, cursor leaving target window, or Ctrl, Alt, and Win modifiers
* Strict executable path or filename filtering with cached PID lookups and live hot reload from `config.json`
* Single standalone binary with zero external Cargo dependencies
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
* `target_hz`: `0` auto detects the refresh rate of the monitor under the cursor (30 to 500 Hz); set a nonzero value to pin a fixed rate
* `friction`: decay rate (lower values glide longer, higher values stop tighter)
* `step_multiplier` and `horizontal_step_multiplier`: base scroll distance scale per wheel tick
* `accel_window_ms`, `accel_max_multiplier`, `accel_exponent`, `accel_min_raw_delta`: rapid flick acceleration curve
* `max_velocity` and `stop_velocity`: speed cap and coast cutoff
* `attack_ms` and `attack_instant_ratio`: two pole smooth onset curve duration and immediate impulse ratio
* `shift_horizontal_enabled`: route Shift plus vertical wheel to horizontal inertia
* `invert_vertical`, `invert_horizontal`, `invert_shift_horizontal`: direction inversion toggles
* `cancel_on_click`: stop active momentum when clicking inside a target window
* `vsync_lock`: lock active scroll frames to DXGI hardware VBlank when available
* `vblank_phase_ratio`: fraction of the monitor refresh period to wait after VBlank before emitting scroll deltas (default `0.75`, range `0.0` to `0.88`)
* `normalize_wheel_lines`: scale wheel units automatically from Windows `WheelScrollLines` so physical scroll distance stays consistent
* `target_exe_paths`: full executable paths or executable filenames (such as `"Discord.exe"`) to smooth

## Browser Note
For Chromium based browsers, open `chrome://flags`, set `Smooth Scrolling` to `Disabled`, and relaunch so the browser does not double smooth incoming fractional wheel frames.
