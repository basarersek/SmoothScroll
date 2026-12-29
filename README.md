<img src="assets/icon.svg" alt="SmoothScroll icon" width="72" height="72" />

# SmoothScroll

Smooth mouse wheel scrolling with momentum for Windows. A small native tray app written in Rust. Use it in the apps you pick, or everywhere.

## Get Started
1. Download `SmoothScroll.exe` from the [latest release](https://github.com/basarersek/SmoothScroll/releases/latest) and put it in a folder you can write to.
2. Run it. The Settings window opens the first time.
3. Pick your apps and move the sliders until it feels right. Changes apply right away and save by themselves.

To open Settings later, right click the tray icon and choose Settings, or run the exe again.

## Settings
* **Smooth scrolling**: turn it on or off. A left click on the tray icon does the same
* **Start with Windows**: off by default
* **Speed**: how far each wheel step scrolls
* **Glide length**: how long the page keeps moving after you let go
* **Flick boost**: extra speed when you spin the wheel fast
* **Softness**: how gently each scroll starts
* **Direction**: reverse vertical or horizontal scrolling, and use Shift plus wheel to scroll sideways
* **Only these apps**: smooth only the apps in the list. This is the default, with Chrome, Edge, Brave and Firefox
* **All apps except these**: smooth everything but the apps in the list. Add games here if they use the wheel

### Settings per app
Pick an app under **Settings for** and move a slider or change a direction option. That app now has its own settings, and every other app keeps following **All apps**. **Use shared settings** puts an app back on the common ones. **Add app** adds an app that is not there yet.

### Updates
SmoothScroll keeps itself up to date. It checks this repository 30 seconds after it starts and then once a day, verifies the download against the SHA 256 that GitHub publishes, and restarts only while the PC is idle and Settings is closed. Your settings stay as they are. Turn off **Update automatically** to stop this, or press **Check now** to look right away. Versions before 0.5.0 have to be replaced by hand once.

Apps running as administrator keep their normal scrolling, because Windows blocks other apps from sending input to them.

## Features
* Per monitor DXGI hardware VBlank lock (`IDXGIOutput::WaitForVBlank`) with refresh scaled phase alignment (`vblank_phase_ratio`, default `0.75`), startup Frame 1 sync, and constant hardware `dt`
* Distance conserving two pole smooth onset curve (`attack_ms`, `attack_instant_ratio`) with sign safe rounding quantization and instant direction reversal
* Automatic Windows `WheelScrollLines` normalization (`normalize_wheel_lines`) so changing Windows scroll lines preserves identical scroll speed
* Zero per frame heap allocation hot path, elevated process priority (`ABOVE_NORMAL_PRIORITY_CLASS`) and worker thread priority (`THREAD_PRIORITY_HIGHEST`), and zero idle CPU usage
* Automatic per monitor refresh rate tracking under the cursor (cached per monitor with a 10 second TTL) when `target_hz` is `0`
* Hybrid waitable timer plus spin tail fallback pacer when `vsync_lock` is disabled or DXGI output lookup is unavailable
* Vertical wheel inertia and horizontal inertia via tilt wheel or Shift plus vertical wheel
* Automatic momentum cancellation on mouse click, cursor leaving target window, or Ctrl, Alt, and Win modifiers
* App filter by file name or full path, with cached process lookups
* Separate feel and direction settings for each app
* Silent, verified updates from GitHub releases
* Native Settings window that follows the Windows light or dark mode
* Single standalone binary with zero external Cargo dependencies
* System tray icon with left click pause toggle and right click menu (Pause or Resume, Settings, Start with Windows, Exit)

## Build
Run from the repository root with Rust installed:

```powershell
cargo test
cargo build --release
```

The exe is at `target\release\SmoothScroll.exe`.

## Advanced Configuration
Settings are saved in `config.json` beside the exe. Most people never need to open it. It also holds a few fine tuning values that are not in the Settings window, and edits apply live:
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
* `app_filter`: `"only_listed"` or `"all_except_listed"`
* `target_exe_paths`: apps to smooth in `only_listed` mode, as full paths or file names (such as `"Discord.exe"`)
* `excluded_exe_paths`: apps to leave alone in `all_except_listed` mode
* `app_profiles`: apps with their own settings, each with an `app` name or path and its own feel and direction values
* `auto_update`: check GitHub for new versions and install them

## Browser Note
For Chromium based browsers, open `chrome://flags`, set `Smooth Scrolling` to `Disabled`, and relaunch so the browser does not double smooth incoming fractional wheel frames.

## Support

<p align="center">
  <a href="https://buymeacoffee.com/basarersek"><picture><source media="(prefers-reduced-motion: reduce)" srcset="https://raw.githubusercontent.com/basarersek/basarersek/main/assets/coffee_still.webp"><source type="image/avif" srcset="https://raw.githubusercontent.com/basarersek/basarersek/main/assets/coffee.avif"><img src="https://raw.githubusercontent.com/basarersek/basarersek/main/assets/coffee_still.webp" width="640" alt="Buy me a coffee. If my work helps you, you can support it at buymeacoffee.com/basarersek."></picture></a>
</p>
