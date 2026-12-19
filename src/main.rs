#![windows_subsystem = "windows"]

mod config;
mod engine_loop;
mod json;
mod physics;
mod process_filter;
mod traits;
mod tray;
mod win32;

use core::mem::zeroed;
use core::ptr::null_mut;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Instant;

use config::ConfigWatcher;
use engine_loop::ScrollRuntime;
use process_filter::ProcessTargetMatcher;
use tray::TrayController;
use win32::{
    CachedMonitorRefreshProvider, CallNextHookEx, DispatchMessageW, DxgiVBlankPacer, GetMessageW,
    MouseHook, SingleInstanceGuard, TranslateMessage, Win32ModifierProvider, Win32ScrollEmitter,
    Win32WheelLinesProvider, HC_ACTION, LPARAM, LRESULT, MSG, MSLLHOOKSTRUCT, WM_LBUTTONDOWN,
    WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WPARAM,
};

const MUTEX_NAME: &str = r"Local\SmoothScrollSingleInstanceMutex";

static HOOK_RUNTIME: OnceLock<Arc<ScrollRuntime>> = OnceLock::new();

unsafe extern "system" fn low_level_mouse_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if n_code == HC_ACTION && l_param != 0 {
        let info = &*(l_param as *const MSLLHOOKSTRUCT);
        if win32::is_injected_tag(info.dw_extra_info) {
            return CallNextHookEx(null_mut(), n_code, w_param, l_param);
        }

        if let Some(runtime) = HOOK_RUNTIME.get() {
            let msg = w_param as u32;
            match msg {
                WM_MOUSEWHEEL => {
                    let delta = win32::extract_wheel_delta(info.mouse_data);
                    if delta != 0 && runtime.should_intercept_at(info.pt.x, info.pt.y) {
                        runtime.update_detected_hz_at(info.pt.x, info.pt.y);
                        runtime.on_vertical_wheel(delta, Instant::now());
                        return 1;
                    }
                }
                WM_MOUSEHWHEEL => {
                    let delta = win32::extract_wheel_delta(info.mouse_data);
                    if delta != 0 && runtime.should_intercept_at(info.pt.x, info.pt.y) {
                        runtime.update_detected_hz_at(info.pt.x, info.pt.y);
                        runtime.on_horizontal_wheel(delta, Instant::now());
                        return 1;
                    }
                }
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                    if runtime.should_cancel_on_click_at(info.pt.x, info.pt.y) {
                        runtime.on_cancel_momentum();
                    }
                }
                _ => {}
            }
        }
    }

    CallNextHookEx(null_mut(), n_code, w_param, l_param)
}

fn main() {
    win32::enable_per_monitor_dpi_awareness();

    let _instance_guard = match SingleInstanceGuard::acquire(MUTEX_NAME) {
        Some(guard) => guard,
        None => return,
    };

    win32::elevate_process_priority();

    let config_path = config::default_config_path();
    let initial_config = config::load_or_create(&config_path);
    let initial_poll_ms = initial_config.config_poll_ms;
    let initial_monitor = win32::get_cursor_pos()
        .and_then(|pt| win32::detect_monitor_refresh_hz_at(pt.x, pt.y));
    let detected_hz = initial_monitor
        .map(|(_, hz)| hz)
        .unwrap_or_else(win32::detect_display_refresh_hz);
    let initial_hmonitor = initial_monitor.map(|(hmon, _)| hmon).unwrap_or(0);

    let emitter = Arc::new(Win32ScrollEmitter);
    let matcher = Arc::new(ProcessTargetMatcher::new(&initial_config.target_exe_paths));
    let modifiers = Arc::new(Win32ModifierProvider);
    let refresh_provider = Arc::new(CachedMonitorRefreshProvider::new());
    let wheel_lines_provider = Arc::new(Win32WheelLinesProvider::new());

    let runtime = ScrollRuntime::new(
        initial_config,
        detected_hz,
        emitter,
        matcher.clone(),
        modifiers,
        refresh_provider,
        wheel_lines_provider,
    );
    runtime.set_active_hmonitor(initial_hmonitor);

    let _ = HOOK_RUNTIME.set(Arc::clone(&runtime));

    let worker_runtime = Arc::clone(&runtime);
    let worker_handle = thread::spawn(move || {
        win32::elevate_current_thread_priority();
        let pacer = DxgiVBlankPacer::new();
        worker_runtime.run_loop(&pacer);
    });

    let mouse_hook = MouseHook::install(low_level_mouse_proc);
    let tray = TrayController::create(
        Arc::clone(&runtime),
        Arc::clone(&matcher),
        config_path.clone(),
    );

    let watcher_runtime = Arc::clone(&runtime);
    let watcher_matcher = Arc::clone(&matcher);
    let watcher_notifier = tray.as_ref().map(TrayController::notifier);
    let watcher = ConfigWatcher::spawn(config_path, initial_poll_ms, move |new_cfg| {
        watcher_matcher.update_targets(&new_cfg.target_exe_paths);
        watcher_runtime.update_config(new_cfg);
        if let Some(notifier) = watcher_notifier {
            notifier.request_refresh();
        }
    });

    let mut msg: MSG = unsafe { zeroed() };
    loop {
        let ret = unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) };
        if ret <= 0 {
            break;
        }
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    drop(watcher);
    drop(mouse_hook);
    drop(tray);
    runtime.stop();
    let _ = worker_handle.join();
}
