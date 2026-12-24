use core::mem::{size_of, zeroed};
use core::ptr::{null, null_mut};
use std::sync::Arc;
use std::thread;

use crate::engine_loop::ScrollRuntime;
use crate::settings::SettingsStore;
use crate::settings_window::SettingsWindow;
use crate::startup::StartupEntry;
use crate::win32::{
    self, AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, GetCursorPos, GetModuleHandleW, GetWindowLongPtrW, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow,
    SetWindowLongPtrW, Shell_NotifyIconW, TrackPopupMenu, GWLP_USERDATA, HICON, HWND, LPARAM,
    LRESULT, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, POINT, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RIGHTBUTTON, WM_APP, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONUP, WM_NULL,
    WM_RBUTTONUP, WNDCLASSEXW, WPARAM,
};
use crate::win32_ui;

const TRAY_ICON_ID: u32 = 1;
const WM_TRAYICON: u32 = WM_APP + 1;
const WM_REFRESH_TRAY: u32 = WM_APP + 2;
const WM_SHOW_SETTINGS: u32 = WM_APP + 3;

const CMD_TOGGLE: usize = 1001;
const CMD_SETTINGS: usize = 1002;
const CMD_STARTUP: usize = 1003;
const CMD_EXIT: usize = 1005;

const WINDOW_CLASS_NAME: &str = "SmoothScrollTrayWindowClass";
const WINDOW_TITLE: &str = "SmoothScrollTrayWindow";

struct TrayState {
    hwnd: HWND,
    taskbar_created_msg: u32,
    active_icon: win32::OwnedIcon,
    paused_icon: win32::OwnedIcon,
    runtime: Arc<ScrollRuntime>,
    store: Arc<SettingsStore>,
    settings_window: Arc<SettingsWindow>,
    startup: Option<StartupEntry>,
    icon_added: bool,
    shown_enabled: bool,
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
            "SmoothScroll: Active"
        } else {
            "SmoothScroll: Paused"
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
        self.shown_enabled = self.runtime.is_enabled();
        let mut nid = self.build_nid();
        if unsafe { Shell_NotifyIconW(NIM_ADD, &mut nid) } != 0 {
            self.icon_added = true;
        }
    }

    fn refresh_icon(&mut self) {
        let is_enabled = self.runtime.is_enabled();
        if self.icon_added && self.shown_enabled == is_enabled {
            return;
        }
        self.shown_enabled = is_enabled;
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

    fn toggle_enabled(&self) {
        self.store.update(|config| config.enabled = !config.enabled);
        let store = Arc::clone(&self.store);
        thread::spawn(move || {
            let _ = store.save_pending();
        });
    }

    fn show_context_menu(&self) {
        let menu = unsafe { CreatePopupMenu() };
        if menu.is_null() {
            return;
        }

        let hz = self.runtime.effective_hz();
        let status_label = if self.runtime.is_enabled() {
            format!("SmoothScroll: Active ({hz} Hz)")
        } else {
            format!("SmoothScroll: Paused ({hz} Hz)")
        };
        let toggle_label = if self.runtime.is_enabled() {
            "Pause"
        } else {
            "Resume"
        };

        let w_status = win32::to_wide_null(&status_label);
        let w_toggle = win32::to_wide_null(toggle_label);
        let w_settings = win32::to_wide_null("Settings");
        let w_startup = win32::to_wide_null("Start with Windows");
        let startup_state = match &self.startup {
            Some(startup) if startup.is_enabled() => MF_CHECKED,
            Some(_) => 0,
            None => MF_GRAYED,
        };
        let w_exit = win32::to_wide_null("Exit");

        unsafe {
            AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, w_status.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, CMD_TOGGLE, w_toggle.as_ptr());
            AppendMenuW(menu, MF_STRING, CMD_SETTINGS, w_settings.as_ptr());
            AppendMenuW(menu, MF_STRING | startup_state, CMD_STARTUP, w_startup.as_ptr());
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

    fn handle_command(&self, cmd_id: usize) {
        match cmd_id {
            CMD_TOGGLE => self.toggle_enabled(),
            CMD_SETTINGS => self.settings_window.show(),
            CMD_STARTUP => {
                if let Some(startup) = &self.startup {
                    startup.set_enabled(!startup.is_enabled());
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
        store: Arc<SettingsStore>,
        settings_window: Arc<SettingsWindow>,
    ) -> Option<Self> {
        let active_icon = win32::OwnedIcon::load_small(win32::ACTIVE_ICON_RESOURCE_ID)?;
        let paused_icon = win32::OwnedIcon::load_small(win32::PAUSED_ICON_RESOURCE_ID)?;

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
            store,
            settings_window,
            startup: StartupEntry::for_current_exe(),
            icon_added: false,
            shown_enabled: false,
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

pub fn show_settings_of_running_instance() {
    if let Some(hwnd) = win32_ui::find_window(WINDOW_CLASS_NAME, WINDOW_TITLE) {
        win32_ui::let_other_process_take_focus();
        unsafe {
            PostMessageW(hwnd, WM_SHOW_SETTINGS, 0, 0);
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
                        state.toggle_enabled();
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
            WM_SHOW_SETTINGS => {
                state.settings_window.show();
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
