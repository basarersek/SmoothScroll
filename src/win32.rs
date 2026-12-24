use core::ffi::c_void;
use core::mem::{size_of, zeroed};
use core::ptr::{null, null_mut};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use crate::config::{FALLBACK_REFRESH_HZ, MAX_TARGET_HZ, MIN_TARGET_HZ};
use crate::traits::{
    DisplayRefreshProvider, FramePacer, ModifierStateProvider, ScrollEmitter, WheelLinesProvider,
};

pub type BOOL = i32;
pub type WPARAM = usize;
pub type LPARAM = isize;
pub type LRESULT = isize;
pub type HWND = *mut c_void;
pub type HHOOK = *mut c_void;
pub type HINSTANCE = *mut c_void;
pub type HMODULE = *mut c_void;
pub type HICON = *mut c_void;
pub type HMENU = *mut c_void;
pub type HBRUSH = *mut c_void;
pub type HCURSOR = *mut c_void;
pub type HMONITOR = *mut c_void;
pub type HANDLE = *mut c_void;
pub type ATOM = u16;
pub type LPCWSTR = *const u16;
pub type LPWSTR = *mut u16;
pub type LPVOID = *mut c_void;

pub type HookProc = Option<unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT>;
pub type WndProc = Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>;

pub const INJECTED_EXTRA_INFO: usize = 0x554D_5343;
pub const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;
pub const ERROR_ALREADY_EXISTS: u32 = 183;
pub const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

pub const CREATE_WAITABLE_TIMER_HIGH_RESOLUTION: u32 = 0x0000_0002;
pub const TIMER_ALL_ACCESS: u32 = 0x001F_0003;
pub const INFINITE: u32 = u32::MAX;
pub const THREAD_PRIORITY_HIGHEST: i32 = 2;
const THREAD_PRIORITY_LOWEST: i32 = -2;
const WM_QUIT: u32 = 0x0012;
const SEM_FAILCRITICALERRORS: u32 = 0x0001;
const SEM_NOGPFAULTERRORBOX: u32 = 0x0002;
pub const ABOVE_NORMAL_PRIORITY_CLASS: u32 = 0x0000_8000;
pub const MONITOR_DEFAULTTONEAREST: u32 = 2;

const INSTANCE_POLL_INTERVAL: Duration = Duration::from_millis(20);
const SPIN_TAIL_THRESHOLD: Duration = Duration::from_micros(1200);
const MONITOR_CACHE_TTL_SECS: u64 = 10;
const MAX_MONITOR_CACHE_ENTRIES: usize = 16;
const WHEEL_LINES_CACHE_TTL_SECS: u64 = 10;
const DEFAULT_WHEEL_LINES: u32 = 3;
const MIN_WHEEL_LINES: u32 = 1;
const MAX_WHEEL_LINES: u32 = 100;
const DXGI_ENUM_FAILURE_COOLDOWN_SECS: u64 = 2;
const VBLANK_MIN_ELAPSED_RATIO: f64 = 0.35;
const VBLANK_MIN_INTERVAL_RATIO: f64 = 0.75;

pub const SPI_GETWHEELSCROLLLINES: u32 = 0x0068;

const IID_IDXGIFACTORY1: GUID = GUID {
    data1: 0x770aae78,
    data2: 0xf26f,
    data3: 0x4dba,
    data4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
};

pub const WH_MOUSE_LL: i32 = 14;
pub const HC_ACTION: i32 = 0;

pub const WM_NULL: u32 = 0x0000;
pub const WM_DESTROY: u32 = 0x0002;
pub const WM_CONTEXTMENU: u32 = 0x007B;
pub const WM_COMMAND: u32 = 0x0111;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_MBUTTONDOWN: u32 = 0x0207;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_MOUSEHWHEEL: u32 = 0x020E;
pub const WM_APP: u32 = 0x8000;

pub const INPUT_MOUSE: u32 = 0;
pub const MOUSEEVENTF_WHEEL: u32 = 0x0800;
pub const MOUSEEVENTF_HWHEEL: u32 = 0x1000;

pub const GA_ROOT: u32 = 2;
pub const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const TOKEN_QUERY: u32 = 0x0008;
const TOKEN_ELEVATION_CLASS: u32 = 20;
pub const ENUM_CURRENT_SETTINGS: u32 = u32::MAX;

pub const VK_SHIFT: i32 = 0x10;
pub const VK_CONTROL: i32 = 0x11;
pub const VK_MENU: i32 = 0x12;
pub const VK_LWIN: i32 = 0x5B;
pub const VK_RWIN: i32 = 0x5C;

pub const GWLP_USERDATA: i32 = -21;

pub const NIM_ADD: u32 = 0x0000_0000;
pub const NIM_MODIFY: u32 = 0x0000_0001;
pub const NIM_DELETE: u32 = 0x0000_0002;
pub const NIF_MESSAGE: u32 = 0x0000_0001;
pub const NIF_ICON: u32 = 0x0000_0002;
pub const NIF_TIP: u32 = 0x0000_0004;

pub const MF_STRING: u32 = 0x0000_0000;
pub const MF_GRAYED: u32 = 0x0000_0001;
pub const MF_SEPARATOR: u32 = 0x0000_0800;
pub const MF_CHECKED: u32 = 0x0000_0008;

pub const TPM_LEFTALIGN: u32 = 0x0000;
pub const TPM_BOTTOMALIGN: u32 = 0x0020;
pub const TPM_RIGHTBUTTON: u32 = 0x0002;

pub const IMAGE_ICON: u32 = 1;
pub const LR_DEFAULTCOLOR: u32 = 0;
pub const SM_CXSMICON: i32 = 49;
pub const SM_CYSMICON: i32 = 50;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct POINT {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MONITORINFOEXW {
    pub cb_size: u32,
    pub rc_monitor: RECT,
    pub rc_work: RECT,
    pub dw_flags: u32,
    pub sz_device: [u16; 32],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DXGI_OUTPUT_DESC {
    pub device_name: [u16; 32],
    pub desktop_coordinates: RECT,
    pub attached_to_desktop: BOOL,
    pub rotation: u32,
    pub monitor: HMONITOR,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MSG {
    pub hwnd: HWND,
    pub message: u32,
    pub w_param: WPARAM,
    pub l_param: LPARAM,
    pub time: u32,
    pub pt: POINT,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MSLLHOOKSTRUCT {
    pub pt: POINT,
    pub mouse_data: u32,
    pub flags: u32,
    pub time: u32,
    pub dw_extra_info: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MOUSEINPUT {
    pub dx: i32,
    pub dy: i32,
    pub mouse_data: u32,
    pub dw_flags: u32,
    pub time: u32,
    pub dw_extra_info: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct KEYBDINPUT {
    pub w_vk: u16,
    pub w_scan: u16,
    pub dw_flags: u32,
    pub time: u32,
    pub dw_extra_info: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct HARDWAREINPUT {
    pub u_msg: u32,
    pub w_param_l: u16,
    pub w_param_h: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union InputUnion {
    pub mi: MOUSEINPUT,
    pub ki: KEYBDINPUT,
    pub hi: HARDWAREINPUT,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct INPUT {
    pub r#type: u32,
    pub union_data: InputUnion,
}

#[repr(C)]
pub struct WNDCLASSEXW {
    pub cb_size: u32,
    pub style: u32,
    pub lpfn_wnd_proc: WndProc,
    pub cb_cls_extra: i32,
    pub cb_wnd_extra: i32,
    pub h_instance: HINSTANCE,
    pub h_icon: HICON,
    pub h_cursor: HCURSOR,
    pub hbr_background: HBRUSH,
    pub lpsz_menu_name: LPCWSTR,
    pub lpsz_class_name: LPCWSTR,
    pub h_icon_sm: HICON,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GUID {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

#[repr(C)]
pub struct NOTIFYICONDATAW {
    pub cb_size: u32,
    pub h_wnd: HWND,
    pub u_id: u32,
    pub u_flags: u32,
    pub u_callback_message: u32,
    pub h_icon: HICON,
    pub sz_tip: [u16; 128],
    pub dw_state: u32,
    pub dw_state_mask: u32,
    pub sz_info: [u16; 256],
    pub u_version_or_timeout: u32,
    pub sz_info_title: [u16; 64],
    pub dw_info_flags: u32,
    pub guid_item: GUID,
    pub h_balloon_icon: HICON,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DevModeDisplay {
    pub dm_position: POINT,
    pub dm_display_orientation: u32,
    pub dm_display_fixed_output: u32,
}

#[repr(C)]
pub struct DEVMODEW {
    pub dm_device_name: [u16; 32],
    pub dm_spec_version: u16,
    pub dm_driver_version: u16,
    pub dm_size: u16,
    pub dm_driver_extra: u16,
    pub dm_fields: u32,
    pub dm_display: DevModeDisplay,
    pub dm_color: i16,
    pub dm_duplex: i16,
    pub dm_y_resolution: i16,
    pub dm_tt_option: i16,
    pub dm_collate: i16,
    pub dm_form_name: [u16; 32],
    pub dm_log_pixels: u16,
    pub dm_bits_per_pel: u32,
    pub dm_pels_width: u32,
    pub dm_pels_height: u32,
    pub dm_display_flags: u32,
    pub dm_display_frequency: u32,
    pub dm_icm_method: u32,
    pub dm_icm_intent: u32,
    pub dm_media_type: u32,
    pub dm_dither_type: u32,
    pub dm_reserved1: u32,
    pub dm_reserved2: u32,
    pub dm_panning_width: u32,
    pub dm_panning_height: u32,
}

#[repr(C)]
struct LASTINPUTINFO {
    size: u32,
    tick: u32,
}

#[link(name = "kernel32")]
extern "system" {
    pub fn CreateMutexW(
        lp_mutex_attributes: LPVOID,
        b_initial_owner: BOOL,
        lp_name: LPCWSTR,
    ) -> HANDLE;
    pub fn GetLastError() -> u32;
    pub fn CloseHandle(h_object: HANDLE) -> BOOL;
    pub fn GetModuleHandleW(lp_module_name: LPCWSTR) -> HMODULE;
    pub fn CreateWaitableTimerExW(
        lp_timer_attributes: LPVOID,
        lp_timer_name: LPCWSTR,
        dw_flags: u32,
        dw_desired_access: u32,
    ) -> HANDLE;
    pub fn CreateWaitableTimerW(
        lp_timer_attributes: LPVOID,
        b_manual_reset: BOOL,
        lp_timer_name: LPCWSTR,
    ) -> HANDLE;
    pub fn SetWaitableTimer(
        h_timer: HANDLE,
        lp_due_time: *const i64,
        l_period: i32,
        pfn_completion_routine: LPVOID,
        lp_arg_to_completion_routine: LPVOID,
        f_resume: BOOL,
    ) -> BOOL;
    pub fn WaitForSingleObject(h_handle: HANDLE, dw_milliseconds: u32) -> u32;
    pub fn GetCurrentProcess() -> HANDLE;
    pub fn SetPriorityClass(h_process: HANDLE, dw_priority_class: u32) -> BOOL;
    pub fn GetCurrentThread() -> HANDLE;
    fn GetCurrentThreadId() -> u32;
    fn GetTickCount() -> u32;
    fn SetErrorMode(mode: u32) -> u32;
    pub fn SetThreadPriority(h_thread: HANDLE, n_priority: i32) -> BOOL;
    pub fn OpenProcess(dw_desired_access: u32, b_inherit_handle: BOOL, dw_process_id: u32)
        -> HANDLE;
    pub fn QueryFullProcessImageNameW(
        h_process: HANDLE,
        dw_flags: u32,
        lp_exe_name: LPWSTR,
        lpdw_size: *mut u32,
    ) -> BOOL;
}

#[link(name = "user32")]
extern "system" {
    pub fn SetWindowsHookExW(
        id_hook: i32,
        lpfn: HookProc,
        hmod: HINSTANCE,
        dw_thread_id: u32,
    ) -> HHOOK;
    pub fn UnhookWindowsHookEx(hhk: HHOOK) -> BOOL;
    pub fn CallNextHookEx(hhk: HHOOK, n_code: i32, w_param: WPARAM, l_param: LPARAM) -> LRESULT;
    pub fn SendInput(c_inputs: u32, p_inputs: *const INPUT, cb_size: i32) -> u32;
    pub fn GetMessageW(
        lp_msg: *mut MSG,
        h_wnd: HWND,
        w_msg_filter_min: u32,
        w_msg_filter_max: u32,
    ) -> BOOL;
    pub fn TranslateMessage(lp_msg: *const MSG) -> BOOL;
    pub fn DispatchMessageW(lp_msg: *const MSG) -> LRESULT;
    pub fn PostMessageW(h_wnd: HWND, msg: u32, w_param: WPARAM, l_param: LPARAM) -> BOOL;
    fn PostThreadMessageW(thread_id: u32, msg: u32, w_param: WPARAM, l_param: LPARAM) -> BOOL;
    fn GetLastInputInfo(info: *mut LASTINPUTINFO) -> BOOL;
    pub fn PostQuitMessage(n_exit_code: i32);
    pub fn RegisterClassExW(lpwcx: *const WNDCLASSEXW) -> ATOM;
    pub fn CreateWindowExW(
        dw_ex_style: u32,
        lp_class_name: LPCWSTR,
        lp_window_name: LPCWSTR,
        dw_style: u32,
        x: i32,
        y: i32,
        n_width: i32,
        n_height: i32,
        h_wnd_parent: HWND,
        h_menu: HMENU,
        h_instance: HINSTANCE,
        lp_param: LPVOID,
    ) -> HWND;
    pub fn DestroyWindow(h_wnd: HWND) -> BOOL;
    pub fn DefWindowProcW(h_wnd: HWND, msg: u32, w_param: WPARAM, l_param: LPARAM) -> LRESULT;
    pub fn RegisterWindowMessageW(lp_string: LPCWSTR) -> u32;
    pub fn GetWindowLongPtrW(h_wnd: HWND, n_index: i32) -> isize;
    pub fn SetWindowLongPtrW(h_wnd: HWND, n_index: i32, dw_new_long: isize) -> isize;
    pub fn GetAsyncKeyState(v_key: i32) -> i16;
    pub fn GetCursorPos(lp_point: *mut POINT) -> BOOL;
    pub fn WindowFromPoint(point: POINT) -> HWND;
    pub fn GetAncestor(hwnd: HWND, ga_flags: u32) -> HWND;
    pub fn GetWindowThreadProcessId(h_wnd: HWND, lpdw_process_id: *mut u32) -> u32;
    pub fn EnumDisplaySettingsW(
        lpsz_device_name: LPCWSTR,
        i_mode_num: u32,
        lp_dev_mode: *mut DEVMODEW,
    ) -> BOOL;
    pub fn MonitorFromPoint(pt: POINT, dw_flags: u32) -> HMONITOR;
    pub fn GetMonitorInfoW(h_monitor: HMONITOR, lpmi: *mut MONITORINFOEXW) -> BOOL;
    pub fn CreatePopupMenu() -> HMENU;
    pub fn AppendMenuW(
        h_menu: HMENU,
        u_flags: u32,
        u_id_new_item: usize,
        lp_new_item: LPCWSTR,
    ) -> BOOL;
    pub fn DestroyMenu(h_menu: HMENU) -> BOOL;
    pub fn TrackPopupMenu(
        h_menu: HMENU,
        u_flags: u32,
        x: i32,
        y: i32,
        n_reserved: i32,
        h_wnd: HWND,
        prc_rect: LPVOID,
    ) -> BOOL;
    pub fn SetForegroundWindow(h_wnd: HWND) -> BOOL;
    pub fn LoadImageW(
        h_inst: HINSTANCE,
        name: LPCWSTR,
        image_type: u32,
        cx: i32,
        cy: i32,
        fu_load: u32,
    ) -> HANDLE;
    pub fn GetSystemMetrics(n_index: i32) -> i32;
    pub fn DestroyIcon(h_icon: HICON) -> BOOL;
    pub fn SetProcessDpiAwarenessContext(value: HANDLE) -> BOOL;
    pub fn SystemParametersInfoW(
        ui_action: u32,
        ui_param: u32,
        pv_param: LPVOID,
        f_win_ini: u32,
    ) -> BOOL;
}

#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(process: HANDLE, access: u32, token: *mut HANDLE) -> BOOL;
    fn GetTokenInformation(
        token: HANDLE,
        class: u32,
        info: LPVOID,
        info_len: u32,
        return_len: *mut u32,
    ) -> BOOL;
}

#[link(name = "dxgi")]
extern "system" {
    pub fn CreateDXGIFactory1(riid: *const GUID, pp_factory: *mut *mut c_void) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    pub fn Shell_NotifyIconW(dw_message: u32, lp_data: *mut NOTIFYICONDATAW) -> BOOL;
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    let mut wide: Vec<u16> = s.encode_utf16().collect();
    wide.push(0);
    wide
}

pub fn copy_wide_into(dst: &mut [u16], text: &str) {
    dst.fill(0);
    if dst.is_empty() {
        return;
    }
    let limit = dst.len() - 1;
    for (idx, unit) in text.encode_utf16().take(limit).enumerate() {
        dst[idx] = unit;
    }
}

pub fn is_injected_tag(extra_info: usize) -> bool {
    (extra_info as u32) == (INJECTED_EXTRA_INFO as u32)
}

pub fn enable_per_monitor_dpi_awareness() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 as HANDLE);
    }
}

pub fn elevate_process_priority() {
    unsafe {
        let process = GetCurrentProcess();
        SetPriorityClass(process, ABOVE_NORMAL_PRIORITY_CLASS);
    }
}

pub fn elevate_current_thread_priority() {
    unsafe {
        let thread = GetCurrentThread();
        SetThreadPriority(thread, THREAD_PRIORITY_HIGHEST);
    }
}

pub fn lower_current_thread_priority() {
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
    }
}

pub fn current_thread_id() -> u32 {
    unsafe { GetCurrentThreadId() }
}

pub fn post_quit_to_thread(thread_id: u32) {
    unsafe {
        PostThreadMessageW(thread_id, WM_QUIT, 0, 0);
    }
}

pub struct SilentErrors {
    previous_mode: u32,
}

impl SilentErrors {
    pub fn new() -> Self {
        let mode = SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX;
        Self {
            previous_mode: unsafe { SetErrorMode(mode) },
        }
    }
}

impl Drop for SilentErrors {
    fn drop(&mut self) {
        unsafe {
            SetErrorMode(self.previous_mode);
        }
    }
}

pub fn time_since_last_input() -> Duration {
    let mut info = LASTINPUTINFO {
        size: size_of::<LASTINPUTINFO>() as u32,
        tick: 0,
    };
    unsafe {
        if GetLastInputInfo(&mut info) == 0 {
            return Duration::ZERO;
        }
        Duration::from_millis(u64::from(GetTickCount().wrapping_sub(info.tick)))
    }
}

pub fn extract_wheel_delta(mouse_data: u32) -> i32 {
    (mouse_data >> 16) as i16 as i32
}

pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl SingleInstanceGuard {
    pub fn acquire_within(name: &str, patience: Duration) -> Option<Self> {
        let started = Instant::now();
        loop {
            let guard = Self::acquire(name);
            if guard.is_some() || started.elapsed() >= patience {
                return guard;
            }
            thread::sleep(INSTANCE_POLL_INTERVAL);
        }
    }

    pub fn acquire(name: &str) -> Option<Self> {
        let wide = to_wide_null(name);
        let handle = unsafe { CreateMutexW(null_mut(), 0, wide.as_ptr()) };
        if handle.is_null() {
            return Some(Self { handle: null_mut() });
        }
        let err = unsafe { GetLastError() };
        if err == ERROR_ALREADY_EXISTS {
            unsafe {
                CloseHandle(handle);
            }
            return None;
        }
        Some(Self { handle })
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
            self.handle = null_mut();
        }
    }
}

pub const ACTIVE_ICON_RESOURCE_ID: u16 = 1;
pub const PAUSED_ICON_RESOURCE_ID: u16 = 2;

pub struct OwnedIcon(HICON);

impl OwnedIcon {
    pub fn load_small(resource_id: u16) -> Option<Self> {
        let h_icon = unsafe {
            LoadImageW(
                GetModuleHandleW(null()),
                resource_id as usize as LPCWSTR,
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_DEFAULTCOLOR,
            )
        };
        (!h_icon.is_null()).then_some(Self(h_icon))
    }

    pub fn raw(&self) -> HICON {
        self.0
    }
}

impl Drop for OwnedIcon {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DestroyIcon(self.0);
            }
            self.0 = null_mut();
        }
    }
}

pub struct MouseHook {
    handle: HHOOK,
}

impl MouseHook {
    pub fn install(proc: unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT) -> Option<Self> {
        let hmod = unsafe { GetModuleHandleW(null()) };
        let handle = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(proc), hmod, 0) };
        if handle.is_null() {
            None
        } else {
            Some(Self { handle })
        }
    }
}

impl Drop for MouseHook {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                UnhookWindowsHookEx(self.handle);
            }
            self.handle = null_mut();
        }
    }
}

pub struct Win32ScrollEmitter;

impl ScrollEmitter for Win32ScrollEmitter {
    fn emit_scroll(&self, vertical_delta: i32, horizontal_delta: i32) {
        let mut inputs: [INPUT; 2] = unsafe { zeroed() };
        let mut count: u32 = 0;

        if vertical_delta != 0 {
            inputs[count as usize] = INPUT {
                r#type: INPUT_MOUSE,
                union_data: InputUnion {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouse_data: vertical_delta as u32,
                        dw_flags: MOUSEEVENTF_WHEEL,
                        time: 0,
                        dw_extra_info: INJECTED_EXTRA_INFO,
                    },
                },
            };
            count += 1;
        }

        if horizontal_delta != 0 {
            inputs[count as usize] = INPUT {
                r#type: INPUT_MOUSE,
                union_data: InputUnion {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouse_data: horizontal_delta as u32,
                        dw_flags: MOUSEEVENTF_HWHEEL,
                        time: 0,
                        dw_extra_info: INJECTED_EXTRA_INFO,
                    },
                },
            };
            count += 1;
        }

        if count > 0 {
            unsafe {
                SendInput(count, inputs.as_ptr(), size_of::<INPUT>() as i32);
            }
        }
    }
}

pub struct Win32ModifierProvider;

impl Win32ModifierProvider {
    fn is_vk_down(vk: i32) -> bool {
        let state = unsafe { GetAsyncKeyState(vk) };
        ((state as u16) & 0x8000) != 0
    }
}

impl ModifierStateProvider for Win32ModifierProvider {
    fn is_shift_down(&self) -> bool {
        Self::is_vk_down(VK_SHIFT)
    }

    fn is_cancel_modifier_down(&self) -> bool {
        Self::is_vk_down(VK_CONTROL)
            || Self::is_vk_down(VK_MENU)
            || Self::is_vk_down(VK_LWIN)
            || Self::is_vk_down(VK_RWIN)
    }
}

pub struct Win32FramePacer {
    timer: HANDLE,
}

unsafe impl Send for Win32FramePacer {}

impl Win32FramePacer {
    pub fn new() -> Self {
        let high_res = unsafe {
            CreateWaitableTimerExW(
                null_mut(),
                null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS,
            )
        };
        if !high_res.is_null() {
            return Self { timer: high_res };
        }
        let standard = unsafe { CreateWaitableTimerW(null_mut(), 0, null()) };
        Self { timer: standard }
    }
}

impl Default for Win32FramePacer {
    fn default() -> Self {
        Self::new()
    }
}

impl FramePacer for Win32FramePacer {
    fn wait_until(&self, deadline: Instant) {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return;
        }
        if remaining > SPIN_TAIL_THRESHOLD {
            let sleep_duration = remaining - SPIN_TAIL_THRESHOLD;
            if self.timer.is_null() {
                thread::sleep(sleep_duration);
            } else {
                let intervals_100ns = (sleep_duration.as_nanos() / 100)
                    .max(1)
                    .min(i64::MAX as u128) as i64;
                let due_time = -intervals_100ns;
                let ok = unsafe {
                    SetWaitableTimer(self.timer, &due_time, 0, null_mut(), null_mut(), 0)
                };
                if ok != 0 {
                    unsafe {
                        WaitForSingleObject(self.timer, INFINITE);
                    }
                } else {
                    thread::sleep(sleep_duration);
                }
            }
        }
        while Instant::now() < deadline {
            core::hint::spin_loop();
        }
    }
}

impl Drop for Win32FramePacer {
    fn drop(&mut self) {
        if !self.timer.is_null() {
            unsafe {
                CloseHandle(self.timer);
            }
            self.timer = null_mut();
        }
    }
}

struct ComPtr(*mut c_void);

unsafe impl Send for ComPtr {}

impl ComPtr {
    fn raw(&self) -> *mut c_void {
        self.0
    }

    unsafe fn vtable_entry(&self, index: usize) -> *mut c_void {
        let vtable = *(self.0 as *const *const *mut c_void);
        *vtable.add(index)
    }
}

impl Drop for ComPtr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let release_fn: unsafe extern "system" fn(*mut c_void) -> u32 =
                    core::mem::transmute(self.vtable_entry(2));
                release_fn(self.0);
            }
            self.0 = null_mut();
        }
    }
}

struct ComFactory1(ComPtr);

impl ComFactory1 {
    fn create() -> Option<Self> {
        let mut raw: *mut c_void = null_mut();
        let hr = unsafe { CreateDXGIFactory1(&IID_IDXGIFACTORY1, &mut raw) };
        if hr < 0 || raw.is_null() {
            return None;
        }
        Some(Self(ComPtr(raw)))
    }

    fn enum_adapters1(&self, index: u32) -> Option<ComAdapter> {
        let mut raw: *mut c_void = null_mut();
        let hr = unsafe {
            let func: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
                core::mem::transmute(self.0.vtable_entry(12));
            func(self.0.raw(), index, &mut raw)
        };
        if hr < 0 || raw.is_null() {
            return None;
        }
        Some(ComAdapter(ComPtr(raw)))
    }
}

struct ComAdapter(ComPtr);

impl ComAdapter {
    fn enum_outputs(&self, index: u32) -> Option<ComOutput> {
        let mut raw: *mut c_void = null_mut();
        let hr = unsafe {
            let func: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
                core::mem::transmute(self.0.vtable_entry(7));
            func(self.0.raw(), index, &mut raw)
        };
        if hr < 0 || raw.is_null() {
            return None;
        }
        Some(ComOutput(ComPtr(raw)))
    }
}

struct ComOutput(ComPtr);

impl ComOutput {
    fn get_desc(&self) -> Option<DXGI_OUTPUT_DESC> {
        let mut desc: DXGI_OUTPUT_DESC = unsafe { zeroed() };
        let hr = unsafe {
            let func: unsafe extern "system" fn(*mut c_void, *mut DXGI_OUTPUT_DESC) -> i32 =
                core::mem::transmute(self.0.vtable_entry(7));
            func(self.0.raw(), &mut desc)
        };
        if hr < 0 {
            return None;
        }
        Some(desc)
    }

    fn wait_for_vblank(&self) -> i32 {
        unsafe {
            let func: unsafe extern "system" fn(*mut c_void) -> i32 =
                core::mem::transmute(self.0.vtable_entry(10));
            func(self.0.raw())
        }
    }
}

struct DxgiOutputCache {
    outputs: HashMap<usize, ComOutput>,
    last_enum_failure: Option<Instant>,
    last_vblank: Option<(usize, Instant)>,
}

impl DxgiOutputCache {
    fn new() -> Self {
        Self {
            outputs: HashMap::new(),
            last_enum_failure: None,
            last_vblank: None,
        }
    }

    fn invalidate(&mut self) {
        self.outputs.clear();
        self.last_enum_failure = None;
        self.last_vblank = None;
    }

    fn refresh(&mut self, target_hmonitor: usize, now: Instant) {
        if let Some(failed_at) = self.last_enum_failure {
            if now.saturating_duration_since(failed_at)
                < Duration::from_secs(DXGI_ENUM_FAILURE_COOLDOWN_SECS)
            {
                return;
            }
        }
        let factory = match ComFactory1::create() {
            Some(f) => f,
            None => {
                self.last_enum_failure = Some(now);
                return;
            }
        };
        let mut found = HashMap::new();
        let mut adapter_index = 0u32;
        while let Some(adapter) = factory.enum_adapters1(adapter_index) {
            let mut output_index = 0u32;
            while let Some(output) = adapter.enum_outputs(output_index) {
                if let Some(desc) = output.get_desc() {
                    if desc.attached_to_desktop != 0 && !desc.monitor.is_null() {
                        found.insert(desc.monitor as usize, output);
                    }
                }
                output_index += 1;
            }
            adapter_index += 1;
        }
        if found.is_empty() || !found.contains_key(&target_hmonitor) {
            self.last_enum_failure = Some(now);
        } else {
            self.last_enum_failure = None;
        }
        if !found.is_empty() {
            self.outputs = found;
        }
    }
}

pub struct DxgiVBlankPacer {
    fallback: Win32FramePacer,
    cache: Mutex<DxgiOutputCache>,
}

impl DxgiVBlankPacer {
    pub fn new() -> Self {
        Self {
            fallback: Win32FramePacer::new(),
            cache: Mutex::new(DxgiOutputCache::new()),
        }
    }
}

impl Default for DxgiVBlankPacer {
    fn default() -> Self {
        Self::new()
    }
}

impl FramePacer for DxgiVBlankPacer {
    fn wait_until(&self, deadline: Instant) {
        self.fallback.wait_until(deadline);
    }

    fn wait_for_vblank(
        &self,
        hmonitor: usize,
        last_frame: Instant,
        fallback_deadline: Instant,
        period: Duration,
        phase_offset: Duration,
        is_first_frame: bool,
    ) -> bool {
        if hmonitor == 0 {
            self.fallback.wait_until(fallback_deadline);
            return false;
        }

        let vblank_now = {
            let mut guard = match self.cache.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if !guard.outputs.contains_key(&hmonitor) {
                guard.refresh(hmonitor, Instant::now());
            }
            let hr = match guard.outputs.get(&hmonitor) {
                Some(output) => output.wait_for_vblank(),
                None => {
                    drop(guard);
                    self.fallback.wait_until(fallback_deadline);
                    return false;
                }
            };
            if hr < 0 {
                guard.invalidate();
                drop(guard);
                self.fallback.wait_until(fallback_deadline);
                return false;
            }
            let mut now = Instant::now();
            if is_first_frame {
                let min_interval = period.mul_f64(VBLANK_MIN_INTERVAL_RATIO);
                if let Some((prev_hmon, prev_ts)) = guard.last_vblank {
                    if prev_hmon == hmonitor
                        && now.saturating_duration_since(prev_ts) < min_interval
                    {
                        let hr2 = match guard.outputs.get(&hmonitor) {
                            Some(output) => output.wait_for_vblank(),
                            None => {
                                drop(guard);
                                self.fallback.wait_until(fallback_deadline);
                                return false;
                            }
                        };
                        if hr2 < 0 {
                            guard.invalidate();
                            drop(guard);
                            self.fallback.wait_until(fallback_deadline);
                            return false;
                        }
                        now = Instant::now();
                        if now.saturating_duration_since(prev_ts) < min_interval {
                            drop(guard);
                            self.fallback.wait_until(fallback_deadline);
                            return false;
                        }
                    }
                }
                guard.last_vblank = Some((hmonitor, now));
            } else {
                match guard.last_vblank {
                    Some((prev_hmon, ts)) if prev_hmon == hmonitor => {
                        let min_interval = period.mul_f64(VBLANK_MIN_INTERVAL_RATIO);
                        if now.saturating_duration_since(ts) < min_interval {
                            drop(guard);
                            self.fallback.wait_until(fallback_deadline);
                            return false;
                        }
                        guard.last_vblank = Some((hmonitor, now));
                    }
                    _ => {
                        let min_elapsed = period.mul_f64(VBLANK_MIN_ELAPSED_RATIO);
                        guard.last_vblank = Some((hmonitor, now));
                        if now.saturating_duration_since(last_frame) < min_elapsed {
                            drop(guard);
                            self.fallback.wait_until(fallback_deadline);
                            return false;
                        }
                    }
                }
            }
            now
        };

        if !phase_offset.is_zero() {
            self.fallback.wait_until(vblank_now + phase_offset);
        }

        true
    }
}

pub fn query_wheel_scroll_lines() -> u32 {
    let mut lines: u32 = DEFAULT_WHEEL_LINES;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWHEELSCROLLLINES,
            0,
            (&mut lines as *mut u32) as LPVOID,
            0,
        )
    };
    if ok != 0 && lines != 0 && lines != u32::MAX {
        lines.clamp(MIN_WHEEL_LINES, MAX_WHEEL_LINES)
    } else {
        DEFAULT_WHEEL_LINES
    }
}

pub struct Win32WheelLinesProvider {
    cache: Mutex<Option<(u32, Instant)>>,
}

impl Win32WheelLinesProvider {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(None),
        }
    }

    pub fn wheel_lines_at<F>(&self, now: Instant, query: F) -> u32
    where
        F: FnOnce() -> u32,
    {
        let ttl = Duration::from_secs(WHEEL_LINES_CACHE_TTL_SECS);
        {
            let guard = match self.cache.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if let Some((lines, cached_at)) = *guard {
                if now.saturating_duration_since(cached_at) < ttl {
                    return lines;
                }
            }
        }

        let raw = query();
        let clamped = if raw == 0 || raw == u32::MAX {
            DEFAULT_WHEEL_LINES
        } else {
            raw.clamp(MIN_WHEEL_LINES, MAX_WHEEL_LINES)
        };

        let mut guard = match self.cache.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some((lines, cached_at)) = *guard {
            if now.saturating_duration_since(cached_at) < ttl {
                return lines;
            }
        }
        *guard = Some((clamped, now));
        clamped
    }
}

impl Default for Win32WheelLinesProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl WheelLinesProvider for Win32WheelLinesProvider {
    fn wheel_lines(&self) -> u32 {
        self.wheel_lines_at(Instant::now(), query_wheel_scroll_lines)
    }
}

pub fn detect_display_refresh_hz() -> u32 {
    let mut dm: DEVMODEW = unsafe { zeroed() };
    dm.dm_size = size_of::<DEVMODEW>() as u16;
    let ok = unsafe { EnumDisplaySettingsW(null(), ENUM_CURRENT_SETTINGS, &mut dm) };
    if ok != 0 && dm.dm_display_frequency > 1 {
        dm.dm_display_frequency.clamp(MIN_TARGET_HZ, MAX_TARGET_HZ)
    } else {
        FALLBACK_REFRESH_HZ
    }
}

pub fn monitor_handle_at_point(x: i32, y: i32) -> Option<usize> {
    let hmon = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
    if hmon.is_null() {
        None
    } else {
        Some(hmon as usize)
    }
}

pub fn query_monitor_refresh_hz(hmonitor: usize) -> Option<u32> {
    if hmonitor == 0 {
        return None;
    }
    let mut info: MONITORINFOEXW = unsafe { zeroed() };
    info.cb_size = size_of::<MONITORINFOEXW>() as u32;
    let ok = unsafe { GetMonitorInfoW(hmonitor as HMONITOR, &mut info) };
    if ok == 0 {
        return None;
    }
    let mut dm: DEVMODEW = unsafe { zeroed() };
    dm.dm_size = size_of::<DEVMODEW>() as u16;
    let dm_ok = unsafe {
        EnumDisplaySettingsW(info.sz_device.as_ptr(), ENUM_CURRENT_SETTINGS, &mut dm)
    };
    if dm_ok != 0 && dm.dm_display_frequency > 1 {
        Some(dm.dm_display_frequency.clamp(MIN_TARGET_HZ, MAX_TARGET_HZ))
    } else {
        None
    }
}

pub fn detect_monitor_refresh_hz_at(x: i32, y: i32) -> Option<(usize, u32)> {
    let hmon = monitor_handle_at_point(x, y)?;
    let hz = query_monitor_refresh_hz(hmon)?;
    Some((hmon, hz))
}

pub struct CachedMonitorRefreshProvider {
    cache: Mutex<HashMap<usize, (u32, Instant)>>,
}

impl CachedMonitorRefreshProvider {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn refresh_hz_for_monitor_at<F>(
        &self,
        hmonitor: usize,
        now: Instant,
        query_hz: F,
    ) -> Option<u32>
    where
        F: FnOnce(usize) -> Option<u32>,
    {
        if hmonitor == 0 {
            return None;
        }
        let ttl = Duration::from_secs(MONITOR_CACHE_TTL_SECS);
        {
            let guard = match self.cache.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if let Some(&(hz, cached_at)) = guard.get(&hmonitor) {
                if now.saturating_duration_since(cached_at) < ttl {
                    return Some(hz);
                }
            }
        }

        let detected = query_hz(hmonitor)?;
        let clamped = detected.clamp(MIN_TARGET_HZ, MAX_TARGET_HZ);

        let mut guard = match self.cache.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(&(hz, cached_at)) = guard.get(&hmonitor) {
            if now.saturating_duration_since(cached_at) < ttl {
                return Some(hz);
            }
        }
        if guard.len() >= MAX_MONITOR_CACHE_ENTRIES {
            guard.clear();
        }
        guard.insert(hmonitor, (clamped, now));
        Some(clamped)
    }
}

impl Default for CachedMonitorRefreshProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl DisplayRefreshProvider for CachedMonitorRefreshProvider {
    fn refresh_hz_at_point(&self, x: i32, y: i32) -> Option<u32> {
        let hmon = monitor_handle_at_point(x, y)?;
        self.refresh_hz_for_monitor_at(hmon, Instant::now(), query_monitor_refresh_hz)
    }

    fn monitor_and_hz_at_point(&self, x: i32, y: i32) -> Option<(usize, u32)> {
        let hmon = monitor_handle_at_point(x, y)?;
        let hz = self.refresh_hz_for_monitor_at(hmon, Instant::now(), query_monitor_refresh_hz)?;
        Some((hmon, hz))
    }
}

pub fn get_cursor_pos() -> Option<POINT> {
    let mut pt = POINT::default();
    let ok = unsafe { GetCursorPos(&mut pt) };
    if ok != 0 {
        Some(pt)
    } else {
        None
    }
}

pub fn window_pid_at_point(x: i32, y: i32) -> Option<u32> {
    let hwnd = unsafe { WindowFromPoint(POINT { x, y }) };
    if hwnd.is_null() {
        return None;
    }
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    let target_hwnd = if root.is_null() { hwnd } else { root };
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(target_hwnd, &mut pid);
    }
    if pid == 0 {
        None
    } else {
        Some(pid)
    }
}

pub fn accepts_injected_input(pid: u32) -> bool {
    static IS_SELF_ELEVATED: OnceLock<bool> = OnceLock::new();
    let is_self_elevated =
        *IS_SELF_ELEVATED.get_or_init(|| is_process_elevated(std::process::id()) == Some(true));
    is_self_elevated || is_process_elevated(pid) == Some(false)
}

fn is_process_elevated(pid: u32) -> Option<bool> {
    let mut token: HANDLE = null_mut();
    let mut elevation: u32 = 0;
    let mut len: u32 = 0;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let is_open = OpenProcessToken(process, TOKEN_QUERY, &mut token) != 0;
        CloseHandle(process);
        if !is_open {
            return None;
        }
        let is_known = GetTokenInformation(
            token,
            TOKEN_ELEVATION_CLASS,
            (&mut elevation as *mut u32).cast(),
            size_of::<u32>() as u32,
            &mut len,
        ) != 0;
        CloseHandle(token);
        is_known.then_some(elevation != 0)
    }
}

pub fn query_process_image_path(pid: u32) -> Option<String> {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return None;
    }

    let mut capacity: usize = 1024;
    let result = loop {
        let mut buf = vec![0u16; capacity];
        let mut size = buf.len() as u32;
        let ok = unsafe { QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut size) };
        if ok != 0 {
            break Some(String::from_utf16_lossy(&buf[..size as usize]));
        }
        let err = unsafe { GetLastError() };
        if err == ERROR_INSUFFICIENT_BUFFER && capacity < 32768 {
            capacity *= 2;
        } else {
            break None;
        }
    };

    unsafe {
        CloseHandle(process);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win32_struct_sizes_match_x86_64_abi() {
        assert_eq!(size_of::<POINT>(), 8);
        assert_eq!(size_of::<MSG>(), 48);
        assert_eq!(size_of::<MSLLHOOKSTRUCT>(), 32);
        assert_eq!(size_of::<MOUSEINPUT>(), 32);
        assert_eq!(size_of::<INPUT>(), 40);
        assert_eq!(size_of::<WNDCLASSEXW>(), 80);
        assert_eq!(size_of::<NOTIFYICONDATAW>(), 976);
        assert_eq!(size_of::<DEVMODEW>(), 220);
        assert_eq!(size_of::<RECT>(), 16);
        assert_eq!(size_of::<MONITORINFOEXW>(), 104);
        assert_eq!(size_of::<DXGI_OUTPUT_DESC>(), 96);
    }

    #[test]
    fn wheel_delta_extracts_signed_high_word() {
        assert_eq!(extract_wheel_delta((120i16 as u16 as u32) << 16), 120);
        assert_eq!(extract_wheel_delta((-120i16 as u16 as u32) << 16), -120);
        assert_eq!(extract_wheel_delta((-1i16 as u16 as u32) << 16), -1);
    }

    #[test]
    fn display_refresh_detection_returns_valid_bounds() {
        let hz = detect_display_refresh_hz();
        println!("DETECTED_DISPLAY_HZ={hz}");
        assert!((MIN_TARGET_HZ..=MAX_TARGET_HZ).contains(&hz));
    }

    #[test]
    fn same_level_process_accepts_input_and_missing_one_does_not() {
        assert!(accepts_injected_input(std::process::id()));
        assert_eq!(is_process_elevated(u32::MAX), None);
    }

    #[test]
    fn loads_embedded_tray_icons() {
        assert!(OwnedIcon::load_small(ACTIVE_ICON_RESOURCE_ID).is_some());
        assert!(OwnedIcon::load_small(PAUSED_ICON_RESOURCE_ID).is_some());
        assert!(OwnedIcon::load_small(u16::MAX).is_none());
    }

    #[test]
    fn injected_tag_fits_in_32_bits_and_matches_low_dword() {
        let tag = INJECTED_EXTRA_INFO;
        assert!(tag <= u32::MAX as usize);
        assert!(is_injected_tag(INJECTED_EXTRA_INFO));
        assert!(is_injected_tag(0x554D_5343));
        assert!(is_injected_tag(0x4845_4C49_554D_5343));
        assert!(!is_injected_tag(0));
        assert!(!is_injected_tag(0x1234_5678));
        assert!(!is_injected_tag(INJECTED_EXTRA_INFO ^ 1));
    }

    #[test]
    fn monitor_refresh_detection_at_point_returns_valid_handle_and_hz() {
        let detected = detect_monitor_refresh_hz_at(0, 0);
        assert!(detected.is_some());
        let (hmon, hz) = detected.unwrap();
        println!("DETECTED_MONITOR_AT_ORIGIN=0x{hmon:x}:{hz}Hz");
        assert_ne!(hmon, 0);
        assert!((MIN_TARGET_HZ..=MAX_TARGET_HZ).contains(&hz));
    }

    #[test]
    fn cached_monitor_refresh_provider_caches_and_expires_after_ttl() {
        let provider = CachedMonitorRefreshProvider::new();
        let t0 = Instant::now();
        let mut calls = 0usize;

        let first = provider.refresh_hz_for_monitor_at(1001, t0, |_| {
            calls += 1;
            Some(165)
        });
        assert_eq!(first, Some(165));
        assert_eq!(calls, 1);

        let cached = provider.refresh_hz_for_monitor_at(
            1001,
            t0 + Duration::from_secs(5),
            |_| {
                calls += 1;
                Some(180)
            },
        );
        assert_eq!(cached, Some(165));
        assert_eq!(calls, 1);

        let second_mon = provider.refresh_hz_for_monitor_at(1002, t0, |_| {
            calls += 1;
            Some(180)
        });
        assert_eq!(second_mon, Some(180));
        assert_eq!(calls, 2);

        let expired = provider.refresh_hz_for_monitor_at(
            1001,
            t0 + Duration::from_secs(MONITOR_CACHE_TTL_SECS),
            |_| {
                calls += 1;
                Some(144)
            },
        );
        assert_eq!(expired, Some(144));
        assert_eq!(calls, 3);
    }

    #[test]
    fn elevate_process_priority_sets_above_normal_class() {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetPriorityClass(h_process: HANDLE) -> u32;
        }

        elevate_process_priority();
        let priority_class = unsafe { GetPriorityClass(GetCurrentProcess()) };
        assert_eq!(priority_class, ABOVE_NORMAL_PRIORITY_CLASS);
    }

    #[test]
    fn elevate_current_thread_priority_sets_highest_priority() {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetThreadPriority(h_thread: HANDLE) -> i32;
        }

        let priority = thread::spawn(|| {
            elevate_current_thread_priority();
            unsafe { GetThreadPriority(GetCurrentThread()) }
        })
        .join()
        .expect("worker thread should finish");

        assert_eq!(priority, THREAD_PRIORITY_HIGHEST);
    }

    #[test]
    fn hybrid_frame_pacer_hits_deadline_accurately() {
        let result = thread::spawn(|| {
            elevate_current_thread_priority();
            let pacer = Win32FramePacer::new();

            let short_deadline = Instant::now() + Duration::from_micros(500);
            pacer.wait_until(short_deadline);
            let short_overshoot_us = Instant::now()
                .saturating_duration_since(short_deadline)
                .as_nanos() as f64
                / 1000.0;

            let period = Duration::from_nanos(1_000_000_000 / 165);
            let samples = 40usize;
            let mut deadline = Instant::now() + period;
            let mut overshoots_us = Vec::with_capacity(samples);
            for _ in 0..samples {
                pacer.wait_until(deadline);
                let now = Instant::now();
                assert!(now >= deadline);
                overshoots_us.push(now.saturating_duration_since(deadline).as_nanos() as f64 / 1000.0);
                deadline += period;
                if now > deadline {
                    deadline = now + period;
                }
            }
            (short_overshoot_us, overshoots_us)
        })
        .join()
        .expect("pacer thread should finish");

        let (short_overshoot_us, overshoots_us) = result;
        let sum: f64 = overshoots_us.iter().sum();
        let avg = sum / overshoots_us.len() as f64;
        let max = overshoots_us
            .iter()
            .copied()
            .fold(0.0_f64, f64::max);
        let min = overshoots_us
            .iter()
            .copied()
            .fold(f64::MAX, f64::min);
        let var: f64 = overshoots_us
            .iter()
            .map(|v| (v - avg) * (v - avg))
            .sum::<f64>()
            / overshoots_us.len() as f64;
        let sd = var.sqrt();
        println!(
            "HYBRID_PACER_US short_overshoot={short_overshoot_us:.3} avg={avg:.3} min={min:.3} max={max:.3} sd={sd:.3}"
        );
        assert!(avg < 1000.0);
        assert!(short_overshoot_us < 1000.0);
    }

    #[test]
    fn wheel_lines_provider_caches_and_clamps_values() {
        let provider = Win32WheelLinesProvider::new();
        let t0 = Instant::now();
        let mut calls = 0usize;

        let first = provider.wheel_lines_at(t0, || {
            calls += 1;
            7
        });
        assert_eq!(first, 7);
        assert_eq!(calls, 1);

        let cached = provider.wheel_lines_at(t0 + Duration::from_secs(1), || {
            calls += 1;
            1
        });
        assert_eq!(cached, 7);
        assert_eq!(calls, 1);

        let expired = provider.wheel_lines_at(t0 + Duration::from_secs(WHEEL_LINES_CACHE_TTL_SECS), || {
            calls += 1;
            u32::MAX
        });
        assert_eq!(expired, DEFAULT_WHEEL_LINES);
        assert_eq!(calls, 2);

        let clamped = provider.wheel_lines_at(
            t0 + Duration::from_secs(WHEEL_LINES_CACHE_TTL_SECS * 2),
            || {
                calls += 1;
                250
            },
        );
        assert_eq!(clamped, MAX_WHEEL_LINES);
        assert_eq!(calls, 3);

        let live = query_wheel_scroll_lines();
        println!("LIVE_WHEEL_SCROLL_LINES={live}");
        assert!((MIN_WHEEL_LINES..=MAX_WHEEL_LINES).contains(&live));
    }

    #[test]
    fn dxgi_wait_for_vblank_measures_attached_monitors() {
        let factory = ComFactory1::create().expect("CreateDXGIFactory1 should succeed");
        let mut tested = 0usize;
        let mut adapter_index = 0u32;

        while let Some(adapter) = factory.enum_adapters1(adapter_index) {
            let mut output_index = 0u32;
            while let Some(output) = adapter.enum_outputs(output_index) {
                if let Some(desc) = output.get_desc() {
                    if desc.attached_to_desktop != 0 && !desc.monitor.is_null() {
                        let hmon = desc.monitor as usize;
                        let name_len = desc
                            .device_name
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(desc.device_name.len());
                        let name = String::from_utf16_lossy(&desc.device_name[..name_len]);
                        let hz = query_monitor_refresh_hz(hmon).unwrap_or(FALLBACK_REFRESH_HZ);
                        let expected_ms = 1000.0 / (hz as f64);

                        let warmup_hr = output.wait_for_vblank();
                        assert!(warmup_hr >= 0, "warmup WaitForVBlank failed for {name}: 0x{warmup_hr:x}");

                        let samples = 20usize;
                        let mut durations_ms = Vec::with_capacity(samples);
                        let mut prev = Instant::now();
                        for _ in 0..samples {
                            let hr = output.wait_for_vblank();
                            let now = Instant::now();
                            assert!(hr >= 0, "WaitForVBlank failed for {name}: 0x{hr:x}");
                            durations_ms.push(now.saturating_duration_since(prev).as_secs_f64() * 1000.0);
                            prev = now;
                        }

                        let sum: f64 = durations_ms.iter().sum();
                        let avg = sum / durations_ms.len() as f64;
                        let min = durations_ms.iter().copied().fold(f64::MAX, f64::min);
                        let max = durations_ms.iter().copied().fold(0.0_f64, f64::max);
                        let var: f64 = durations_ms
                            .iter()
                            .map(|v| (v - avg) * (v - avg))
                            .sum::<f64>()
                            / durations_ms.len() as f64;
                        let sd = var.sqrt();
                        println!(
                            "DXGI_VBLANK_MS name={name} hmon=0x{hmon:x} hz={hz} expected={expected_ms:.3} avg={avg:.3} min={min:.3} max={max:.3} sd={sd:.3}"
                        );
                        assert!(avg > expected_ms * 0.5 && avg < expected_ms * 1.8);
                        tested += 1;
                    }
                }
                output_index += 1;
            }
            adapter_index += 1;
        }

        assert!(tested > 0, "expected at least one attached DXGI output");
    }

    #[test]
    fn dxgi_vblank_pacer_with_phase_offset_measures_stable_intervals() {
        let factory = ComFactory1::create().expect("CreateDXGIFactory1 should succeed");
        let mut monitors: Vec<(usize, String, u32)> = Vec::new();
        let mut adapter_index = 0u32;

        while let Some(adapter) = factory.enum_adapters1(adapter_index) {
            let mut output_index = 0u32;
            while let Some(output) = adapter.enum_outputs(output_index) {
                if let Some(desc) = output.get_desc() {
                    if desc.attached_to_desktop != 0 && !desc.monitor.is_null() {
                        let hmon = desc.monitor as usize;
                        let name_len = desc
                            .device_name
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(desc.device_name.len());
                        let name = String::from_utf16_lossy(&desc.device_name[..name_len]);
                        let hz = query_monitor_refresh_hz(hmon).unwrap_or(FALLBACK_REFRESH_HZ);
                        monitors.push((hmon, name, hz));
                    }
                }
                output_index += 1;
            }
            adapter_index += 1;
        }

        assert!(!monitors.is_empty(), "expected at least one attached DXGI output");

        let results = thread::spawn(move || {
            elevate_current_thread_priority();
            let pacer = DxgiVBlankPacer::new();
            let mut out = Vec::new();

            for (hmon, name, hz) in monitors {
                let period = Duration::from_nanos(1_000_000_000 / (hz.max(1) as u64));
                for ratio in [0.78_f64, 0.85_f64] {
                    let phase_offset = period.mul_f64(ratio);
                    let mut last_frame = Instant::now();
                    let mut locked_warmup = false;
                    for i in 0..4 {
                        let used = pacer.wait_for_vblank(
                            hmon,
                            last_frame,
                            last_frame + period,
                            period,
                            phase_offset,
                            i == 0,
                        );
                        last_frame = Instant::now();
                        if used {
                            locked_warmup = true;
                        }
                    }
                    assert!(
                        locked_warmup,
                        "warmup failed to lock VBlank for {name} at ratio {ratio}"
                    );

                    let samples = 20usize;
                    let mut intervals_ms = Vec::with_capacity(samples);
                    for _ in 0..samples {
                        let used = pacer.wait_for_vblank(
                            hmon,
                            last_frame,
                            last_frame + period,
                            period,
                            phase_offset,
                            false,
                        );
                        let now = Instant::now();
                        assert!(used, "expected VBlank lock for {name} at ratio {ratio}");
                        intervals_ms
                            .push(now.saturating_duration_since(last_frame).as_secs_f64() * 1000.0);
                        last_frame = now;
                    }
                    out.push((
                        hmon,
                        name.clone(),
                        hz,
                        ratio,
                        phase_offset.as_secs_f64() * 1000.0,
                        intervals_ms,
                    ));
                }
            }
            out
        })
        .join()
        .expect("vblank pacer thread should finish");

        for (hmon, name, hz, ratio, offset_ms, intervals_ms) in results {
            let expected_ms = 1000.0 / (hz as f64);
            let sum: f64 = intervals_ms.iter().sum();
            let avg = sum / intervals_ms.len() as f64;
            let min = intervals_ms.iter().copied().fold(f64::MAX, f64::min);
            let max = intervals_ms.iter().copied().fold(0.0_f64, f64::max);
            let var: f64 = intervals_ms
                .iter()
                .map(|v| (v - avg) * (v - avg))
                .sum::<f64>()
                / intervals_ms.len() as f64;
            let sd = var.sqrt();
            println!(
                "DXGI_VBLANK_RATIO name={name} hmon=0x{hmon:x} hz={hz} ratio={ratio:.2} offset={offset_ms:.3} expected={expected_ms:.3} avg={avg:.3} min={min:.3} max={max:.3} sd={sd:.3}"
            );
            assert!(
                (avg - expected_ms).abs() < 0.25,
                "average interval {avg:.3}ms deviated from expected {expected_ms:.3}ms for {name} at ratio {ratio:.2}"
            );
            assert!(
                max < expected_ms * 1.35,
                "skipped VBlank detected: max {max:.3}ms vs expected {expected_ms:.3}ms for {name} at ratio {ratio:.2}"
            );
            assert!(
                sd < 0.15,
                "interval standard deviation {sd:.3}ms exceeded 0.15ms for {name} at ratio {ratio:.2}"
            );
        }
    }

    #[test]
    fn dxgi_vblank_pacer_locks_first_frame_across_staggered_burst_offsets() {
        let factory = ComFactory1::create().expect("CreateDXGIFactory1 should succeed");
        let mut target: Option<(usize, String, u32)> = None;
        let mut adapter_index = 0u32;

        while let Some(adapter) = factory.enum_adapters1(adapter_index) {
            let mut output_index = 0u32;
            while let Some(output) = adapter.enum_outputs(output_index) {
                if let Some(desc) = output.get_desc() {
                    if desc.attached_to_desktop != 0 && !desc.monitor.is_null() {
                        let hmon = desc.monitor as usize;
                        let name_len = desc
                            .device_name
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(desc.device_name.len());
                        let name = String::from_utf16_lossy(&desc.device_name[..name_len]);
                        let hz = query_monitor_refresh_hz(hmon).unwrap_or(FALLBACK_REFRESH_HZ);
                        if name.contains("DISPLAY1") {
                            target = Some((hmon, name, hz));
                            break;
                        }
                        if target.is_none() {
                            target = Some((hmon, name, hz));
                        }
                    }
                }
                output_index += 1;
            }
            if target.as_ref().is_some_and(|(_, n, _)| n.contains("DISPLAY1")) {
                break;
            }
            adapter_index += 1;
        }

        let (hmon, name, hz) = target.expect("expected an attached DXGI output");
        let expected_ms = 1000.0 / (hz as f64);

        let results = thread::spawn(move || {
            elevate_current_thread_priority();
            let pacer = DxgiVBlankPacer::new();
            let period = Duration::from_nanos(1_000_000_000 / (hz.max(1) as u64));
            let phase_offset = period.mul_f64(0.78);

            let warmup_sync = ComFactory1::create().expect("factory should succeed");
            let mut sync_output: Option<ComOutput> = None;
            let mut ai = 0u32;
            while let Some(adapter) = warmup_sync.enum_adapters1(ai) {
                let mut oi = 0u32;
                while let Some(output) = adapter.enum_outputs(oi) {
                    if let Some(desc) = output.get_desc() {
                        if desc.monitor as usize == hmon {
                            sync_output = Some(output);
                            break;
                        }
                    }
                    oi += 1;
                }
                if sync_output.is_some() {
                    break;
                }
                ai += 1;
            }
            let sync_output = sync_output.expect("expected matching DXGI output");
            assert!(sync_output.wait_for_vblank() >= 0);

            let mut out = Vec::with_capacity(10);
            for i in 0..10usize {
                let offset_ms = (i as f64) * 0.6;
                assert!(sync_output.wait_for_vblank() >= 0);
                let sync_ts = Instant::now();
                let burst_start =
                    sync_ts + period * 2 + Duration::from_secs_f64(offset_ms / 1000.0);
                pacer.wait_until(burst_start);

                let used1 = pacer.wait_for_vblank(
                    hmon,
                    burst_start,
                    burst_start + period,
                    period,
                    phase_offset,
                    true,
                );
                let t1 = Instant::now();
                let used2 = pacer.wait_for_vblank(
                    hmon,
                    t1,
                    t1 + period,
                    period,
                    phase_offset,
                    false,
                );
                let t2 = Instant::now();
                let used3 = pacer.wait_for_vblank(
                    hmon,
                    t2,
                    t2 + period,
                    period,
                    phase_offset,
                    false,
                );
                let t3 = Instant::now();

                out.push((
                    offset_ms,
                    used1,
                    used2,
                    used3,
                    t1.saturating_duration_since(burst_start).as_secs_f64() * 1000.0,
                    t2.saturating_duration_since(t1).as_secs_f64() * 1000.0,
                    t3.saturating_duration_since(t2).as_secs_f64() * 1000.0,
                ));
            }
            out
        })
        .join()
        .expect("staggered burst thread should finish");

        for (offset_ms, used1, used2, used3, f1_ms, dt12_ms, dt23_ms) in results {
            println!(
                "STAGGER_BURST name={name} hz={hz} offset={offset_ms:.1} used=({used1},{used2},{used3}) f1_wait={f1_ms:.3} dt12={dt12_ms:.3} dt23={dt23_ms:.3}"
            );
            assert!(used1, "frame 1 failed to lock VBlank at offset {offset_ms:.1}ms");
            assert!(used2, "frame 2 failed to lock VBlank at offset {offset_ms:.1}ms");
            assert!(used3, "frame 3 failed to lock VBlank at offset {offset_ms:.1}ms");
            assert!(
                dt12_ms > expected_ms * 0.85 && dt12_ms < expected_ms * 1.15,
                "offset {offset_ms:.1}ms dt12={dt12_ms:.3}ms outside expected {expected_ms:.3}ms"
            );
            assert!(
                dt23_ms > expected_ms * 0.85 && dt23_ms < expected_ms * 1.15,
                "offset {offset_ms:.1}ms dt23={dt23_ms:.3}ms outside expected {expected_ms:.3}ms"
            );
        }
    }
}
