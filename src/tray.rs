use core::mem::{size_of, zeroed};
use core::ptr::{null, null_mut};
use std::path::PathBuf;
use std::sync::Arc;

use crate::config::{self, ScrollConfig};
use crate::engine_loop::ScrollRuntime;
use crate::process_filter::ProcessTargetMatcher;
use crate::win32::{
    self, AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, GetCursorPos, GetModuleHandleW, GetWindowLongPtrW, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow,
    SetWindowLongPtrW, Shell_NotifyIconW, TrackPopupMenu, GWLP_USERDATA, HICON, HWND, LPARAM,
    LRESULT, MF_GRAYED, MF_SEPARATOR, MF_STRING, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, POINT, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RIGHTBUTTON, WM_APP, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONUP, WM_NULL,
    WM_RBUTTONUP, WNDCLASSEXW, WPARAM,
};

const TRAY_ICON_ID: u32 = 1;
const WM_TRAYICON: u32 = WM_APP + 1;
const WM_REFRESH_TRAY: u32 = WM_APP + 2;

const CMD_TOGGLE: usize = 1001;
const CMD_OPEN_CONFIG: usize = 1002;
const CMD_RELOAD_CONFIG: usize = 1003;
const CMD_RESET_DEFAULTS: usize = 1004;
const CMD_EXIT: usize = 1005;

const WINDOW_CLASS_NAME: &str = "HeliumScrollTrayWindowClass";
const WINDOW_TITLE: &str = "HeliumScrollTrayWindow";

struct TrayState {
    hwnd: HWND,
    taskbar_created_msg: u32,
    active_icon: win32::OwnedIcon,
    paused_icon: win32::OwnedIcon,
    runtime: Arc<ScrollRuntime>,
    matcher: Arc<ProcessTargetMatcher>,
    config_path: PathBuf,
    icon_added: bool,
}

impl TrayState {
    fn current_icon(&self) -> HICON {
        if self.runtime.is_enabled() {
            self.active_icon.raw()
        } else {
            self.paused_icon.raw()
        }
    }

    fn current_tooltip(&self) -> &'static str {
        if self.runtime.is_enabled() {
            "HeliumScroll: Active"
        } else {
            "HeliumScroll: Paused"
        }
    }

    fn build_nid(&self) -> NOTIFYICONDATAW {
        let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
        nid.cb_size = size_of::<NOTIFYICONDATAW>() as u32;
        nid.h_wnd = self.hwnd;
        nid.u_id = TRAY_ICON_ID;
        nid.u_flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.u_callback_message = WM_TRAYICON;
        nid.h_icon = self.current_icon();
        win32::copy_wide_into(&mut nid.sz_tip, self.current_tooltip());
        nid
    }

    fn add_icon(&mut self) {
        let mut nid = self.build_nid();
        if unsafe { Shell_NotifyIconW(NIM_ADD, &mut nid) } != 0 {
            self.icon_added = true;
        }
    }

    fn refresh_icon(&mut self) {
        let mut nid = self.build_nid();
        if self.icon_added {
            unsafe {
                Shell_NotifyIconW(NIM_MODIFY, &mut nid);
            }
        } else if unsafe { Shell_NotifyIconW(NIM_ADD, &mut nid) } != 0 {
            self.icon_added = true;
        }
    }

    fn remove_icon(&mut self) {
        if self.icon_added {
            let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
            nid.cb_size = size_of::<NOTIFYICONDATAW>() as u32;
            nid.h_wnd = self.hwnd;
            nid.u_id = TRAY_ICON_ID;
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &mut nid);
            }
            self.icon_added = false;
        }
    }

    fn apply_config(&mut self, cfg: ScrollConfig) {
        self.matcher.update_targets(&cfg.target_exe_paths);
        self.runtime.update_config(cfg);
        self.refresh_icon();
    }

    fn show_context_menu(&self) {
        let menu = unsafe { CreatePopupMenu() };
        if menu.is_null() {
            return;
        }

        let hz = self.runtime.effective_hz();
        let status_label = if self.runtime.is_enabled() {
            format!("HeliumScroll: Active ({hz} Hz)")
        } else {
            format!("HeliumScroll: Paused ({hz} Hz)")
        };
        let toggle_label = if self.runtime.is_enabled() {
            "Pause"
        } else {
            "Resume"
        };

        let w_status = win32::to_wide_null(&status_label);
        let w_toggle = win32::to_wide_null(toggle_label);
        let w_open = win32::to_wide_null("Open Config");
        let w_reload = win32::to_wide_null("Reload Config");
        let w_reset = win32::to_wide_null("Reset Defaults");
        let w_exit = win32::to_wide_null("Exit");

        unsafe {
            AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, w_status.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, CMD_TOGGLE, w_toggle.as_ptr());
            AppendMenuW(menu, MF_STRING, CMD_OPEN_CONFIG, w_open.as_ptr());
            AppendMenuW(menu, MF_STRING, CMD_RELOAD_CONFIG, w_reload.as_ptr());
            AppendMenuW(menu, MF_STRING, CMD_RESET_DEFAULTS, w_reset.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, CMD_EXIT, w_exit.as_ptr());

            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            SetForegroundWindow(self.hwnd);
            TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                null_mut(),
            );
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
        }
    }

    fn handle_command(&mut self, cmd_id: usize) {
        match cmd_id {
            CMD_TOGGLE => {
                self.runtime.toggle_enabled();
                self.refresh_icon();
            }
            CMD_OPEN_CONFIG => {
                if !self.config_path.exists() {
                    let current = self.runtime.config_snapshot();
                    let _ = config::save(&self.config_path, &current);
                }
                let path_str = self.config_path.to_string_lossy();
                win32::open_file_shell(&path_str);
            }
            CMD_RELOAD_CONFIG => {
                if let Some(cfg) = config::load_existing(&self.config_path) {
                    self.apply_config(cfg);
                }
            }
            CMD_RESET_DEFAULTS => {
                if let Ok(defaults) = config::reset_to_defaults(&self.config_path) {
                    self.apply_config(defaults);
                }
            }
            CMD_EXIT => unsafe {
                PostQuitMessage(0);
            },
            _ => {}
        }
    }
}

pub struct TrayController {
    hwnd: HWND,
    state_ptr: *mut TrayState,
}

impl TrayController {
    pub fn create(
        runtime: Arc<ScrollRuntime>,
        matcher: Arc<ProcessTargetMatcher>,
        config_path: PathBuf,
    ) -> Option<Self> {
        let active_pixels = render_wave_icon(true);
        let paused_pixels = render_wave_icon(false);
        let active_icon = win32::OwnedIcon::create_argb_32x32(&active_pixels)?;
        let paused_icon = win32::OwnedIcon::create_argb_32x32(&paused_pixels)?;

        let h_instance = unsafe { GetModuleHandleW(null()) };
        let class_name = win32::to_wide_null(WINDOW_CLASS_NAME);
        let window_title = win32::to_wide_null(WINDOW_TITLE);
        let taskbar_msg_name = win32::to_wide_null("TaskbarCreated");

        let wc = WNDCLASSEXW {
            cb_size: size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfn_wnd_proc: Some(tray_wnd_proc),
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance,
            h_icon: null_mut(),
            h_cursor: null_mut(),
            hbr_background: null_mut(),
            lpsz_menu_name: null(),
            lpsz_class_name: class_name.as_ptr(),
            h_icon_sm: null_mut(),
        };

        unsafe {
            RegisterClassExW(&wc);
        }

        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                window_title.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                h_instance,
                null_mut(),
            )
        };
        if hwnd.is_null() {
            return None;
        }

        let taskbar_created_msg = unsafe { RegisterWindowMessageW(taskbar_msg_name.as_ptr()) };

        let mut state = Box::new(TrayState {
            hwnd,
            taskbar_created_msg,
            active_icon,
            paused_icon,
            runtime,
            matcher,
            config_path,
            icon_added: false,
        });
        state.add_icon();

        let state_ptr = Box::into_raw(state);
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
        }

        Some(Self { hwnd, state_ptr })
    }

    pub fn notifier(&self) -> TrayNotifier {
        TrayNotifier {
            hwnd_raw: self.hwnd as usize,
        }
    }
}

impl Drop for TrayController {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            unsafe {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            }
        }
        if !self.state_ptr.is_null() {
            unsafe {
                let mut state = Box::from_raw(self.state_ptr);
                state.remove_icon();
            }
            self.state_ptr = null_mut();
        }
        if !self.hwnd.is_null() {
            unsafe {
                DestroyWindow(self.hwnd);
            }
            self.hwnd = null_mut();
        }
    }
}

#[derive(Clone, Copy)]
pub struct TrayNotifier {
    hwnd_raw: usize,
}

impl TrayNotifier {
    pub fn request_refresh(&self) {
        let hwnd = self.hwnd_raw as HWND;
        if !hwnd.is_null() {
            unsafe {
                PostMessageW(hwnd, WM_REFRESH_TRAY, 0, 0);
            }
        }
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TrayState;
    if !ptr.is_null() {
        let state = &mut *ptr;
        if state.taskbar_created_msg != 0 && msg == state.taskbar_created_msg {
            state.add_icon();
            return 0;
        }
        match msg {
            WM_TRAYICON => {
                let mouse_msg = (l_param as u32) & 0xFFFF;
                match mouse_msg {
                    WM_LBUTTONUP => {
                        state.runtime.toggle_enabled();
                        state.refresh_icon();
                    }
                    WM_RBUTTONUP | WM_CONTEXTMENU => {
                        state.show_context_menu();
                    }
                    _ => {}
                }
                return 0;
            }
            WM_REFRESH_TRAY => {
                state.refresh_icon();
                return 0;
            }
            WM_COMMAND => {
                let cmd_id = w_param & 0xFFFF;
                state.handle_command(cmd_id);
                return 0;
            }
            WM_DESTROY => {
                state.remove_icon();
                return 0;
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, w_param, l_param)
}

fn render_wave_icon(active: bool) -> [u32; 32 * 32] {
    let mut pixels = [0u32; 32 * 32];
    let size = 32.0_f64;
    let half = 15.5_f64;
    let radius = 13.5_f64;
    let corner = 4.5_f64;

    for py in 0..32 {
        for px in 0..32 {
            let x = px as f64;
            let y = py as f64;

            let dx = (x - half).abs() - (radius - corner);
            let dy = (y - half).abs() - (radius - corner);
            let outside = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - corner;

            let bg_alpha = (1.0 - (outside + 0.5)).clamp(0.0, 1.0);
            if bg_alpha <= 0.0 {
                continue;
            }

            let t = x / (size - 1.0);
            let (bg_r, bg_g, bg_b) = if active {
                let r = lerp(12.0, 18.0, t);
                let g = lerp(24.0, 44.0, t);
                let b = lerp(48.0, 82.0, t);
                (r, g, b)
            } else {
                let r = lerp(38.0, 52.0, t);
                let g = lerp(40.0, 54.0, t);
                let b = lerp(44.0, 58.0, t);
                (r, g, b)
            };

            let border_mix = if outside > -1.3 { 1.0 } else { 0.0 };
            let (mut r, mut g, mut b) = if border_mix > 0.0 {
                if active {
                    (46.0, 148.0, 224.0)
                } else {
                    (110.0, 114.0, 122.0)
                }
            } else {
                (bg_r, bg_g, bg_b)
            };

            if x >= 5.5 && x <= 25.5 {
                let phase = (x - 5.5) / 20.0 * core::f64::consts::TAU;
                let wave_y_top = 12.0 - 4.0 * phase.sin();
                let wave_y_bot = 20.0 - 4.0 * (phase + 0.7).sin();

                let dist_top = (y - wave_y_top).abs();
                let dist_bot = (y - wave_y_bot).abs();
                let glow_top = (1.0 - (dist_top - 1.35)).clamp(0.0, 1.0);
                let glow_bot = (1.0 - (dist_bot - 1.15)).clamp(0.0, 1.0);
                let wave_alpha = glow_top.max(glow_bot * 0.85);

                if wave_alpha > 0.0 {
                    let (wr, wg, wb) = if active {
                        let highlight = glow_top;
                        (
                            lerp(42.0, 128.0, highlight),
                            lerp(185.0, 238.0, highlight),
                            255.0,
                        )
                    } else {
                        (165.0, 170.0, 178.0)
                    };
                    r = lerp(r, wr, wave_alpha);
                    g = lerp(g, wg, wave_alpha);
                    b = lerp(b, wb, wave_alpha);
                }
            }

            let a_u8 = (bg_alpha * 255.0).round().clamp(0.0, 255.0) as u32;
            let r_u8 = (r * bg_alpha).round().clamp(0.0, 255.0) as u32;
            let g_u8 = (g * bg_alpha).round().clamp(0.0, 255.0) as u32;
            let b_u8 = (b * bg_alpha).round().clamp(0.0, 255.0) as u32;
            pixels[py * 32 + px] = (a_u8 << 24) | (r_u8 << 16) | (g_u8 << 8) | b_u8;
        }
    }

    pixels
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t.clamp(0.0, 1.0)
}
