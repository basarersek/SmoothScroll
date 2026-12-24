use core::ffi::c_void;
use core::mem::{size_of, zeroed};
use core::ptr::null_mut;

use crate::registry;
use crate::win32::{
    get_cursor_pos, query_process_image_path, to_wide_null, GetMonitorInfoW,
    GetWindowThreadProcessId, MonitorFromPoint, SystemParametersInfoW, BOOL, HBRUSH, HINSTANCE, HWND, LPARAM, LPCWSTR,
    LPWSTR, LRESULT, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST, MSG, POINT, RECT, WPARAM,
};

pub type HDC = *mut c_void;
pub type HFONT = *mut c_void;
type EnumWindowsProc = unsafe extern "system" fn(HWND, LPARAM) -> BOOL;

pub const WM_SETFOCUS: u32 = 0x0007;
pub const WM_ACTIVATE: u32 = 0x0006;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_ERASEBKGND: u32 = 0x0014;
pub const WM_SETTINGCHANGE: u32 = 0x001A;
pub const WM_SETFONT: u32 = 0x0030;
pub const WM_NOTIFY: u32 = 0x004E;
pub const WM_SETICON: u32 = 0x0080;
pub const WM_TIMER: u32 = 0x0113;
pub const WM_HSCROLL: u32 = 0x0114;
pub const WM_CTLCOLORLISTBOX: u32 = 0x0134;
pub const WM_CTLCOLORBTN: u32 = 0x0135;
pub const WM_CTLCOLORSTATIC: u32 = 0x0138;
pub const WM_DPICHANGED: u32 = 0x02E0;

pub const WS_CAPTION: u32 = 0x00C0_0000;
pub const WS_SYSMENU: u32 = 0x0008_0000;
pub const WS_MINIMIZEBOX: u32 = 0x0002_0000;
pub const WS_CLIPCHILDREN: u32 = 0x0200_0000;
pub const WS_CHILD: u32 = 0x4000_0000;
pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_GROUP: u32 = 0x0002_0000;
pub const WS_TABSTOP: u32 = 0x0001_0000;
pub const WS_VSCROLL: u32 = 0x0020_0000;
pub const WS_BORDER: u32 = 0x0080_0000;

pub const SS_RIGHT: u32 = 0x0002;
pub const SS_NOPREFIX: u32 = 0x0080;
pub const BS_AUTOCHECKBOX: u32 = 0x0003;
pub const BS_AUTORADIOBUTTON: u32 = 0x0009;
pub const LBS_NOTIFY: u32 = 0x0001;
pub const LBS_NOINTEGRALHEIGHT: u32 = 0x0100;
pub const TBS_NOTICKS: u32 = 0x0010;

pub const BM_GETCHECK: u32 = 0x00F0;
pub const BM_SETCHECK: u32 = 0x00F1;
pub const LB_ADDSTRING: u32 = 0x0180;
pub const LB_RESETCONTENT: u32 = 0x0184;
pub const LB_SETCURSEL: u32 = 0x0186;
pub const LB_GETCURSEL: u32 = 0x0188;
pub const TBM_GETPOS: u32 = 0x0400;
pub const TBM_SETPOS: u32 = 0x0405;
pub const TBM_SETRANGEMIN: u32 = 0x0407;
pub const TBM_SETRANGEMAX: u32 = 0x0408;
pub const TBM_SETPAGESIZE: u32 = 0x0415;

pub const BN_CLICKED: u32 = 0;
pub const LBN_SELCHANGE: u32 = 1;
pub const CBN_SELCHANGE: u32 = 1;
pub const CBS_DROPDOWNLIST: u32 = 0x0003;
pub const CB_ADDSTRING: u32 = 0x0143;
pub const CB_GETCURSEL: u32 = 0x0147;
pub const CB_RESETCONTENT: u32 = 0x014B;
pub const CB_SETCURSEL: u32 = 0x014E;
pub const NM_CUSTOMDRAW: u32 = -12_i32 as u32;
pub const CDDS_PREPAINT: u32 = 0x0001;
pub const CDDS_POSTPAINT: u32 = 0x0002;
pub const CDDS_ITEMPREPAINT: u32 = 0x0001_0001;
pub const CDRF_DODEFAULT: LRESULT = 0x00;
pub const CDRF_SKIPDEFAULT: LRESULT = 0x04;
pub const CDRF_NOTIFYPOSTPAINT: LRESULT = 0x10;
pub const CDRF_NOTIFYITEMDRAW: LRESULT = 0x20;
pub const TBCD_CHANNEL: usize = 3;

pub const DT_VCENTER: u32 = 0x0004;
pub const DT_SINGLELINE: u32 = 0x0020;
pub const DT_NOPREFIX: u32 = 0x0800;

pub const SWP_NOZORDER: u32 = 0x0004;
pub const SWP_NOACTIVATE: u32 = 0x0010;
pub const SW_SHOW: i32 = 5;
pub const SW_RESTORE: i32 = 9;
pub const ICON_SMALL: usize = 0;
pub const TPM_RETURNCMD: u32 = 0x0100;
pub const IDCANCEL: usize = 2;
pub const BASE_DPI: i32 = 96;

const MB_YESNO: u32 = 0x0000_0004;
const MB_ICONQUESTION: u32 = 0x0000_0020;
const IDYES: i32 = 6;
const COLOR_WINDOW: i32 = 5;
const COLOR_WINDOWTEXT: i32 = 8;
const DEFAULT_CHARSET: u32 = 1;
const CLEARTYPE_QUALITY: u32 = 5;
const IDC_ARROW: usize = 32512;
const ICC_WIN95_CLASSES: u32 = 0x0000_00FF;
const DWMWA_CLOAKED: u32 = 14;
const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
const GW_OWNER: u32 = 4;
const ASFW_ANY: u32 = u32::MAX;
const SPI_GETHIGHCONTRAST: u32 = 0x0042;
const HCF_HIGHCONTRASTON: u32 = 0x0001;
const OFN_HIDEREADONLY: u32 = 0x0000_0004;
const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
const PATH_CAPACITY: usize = 32_768;
const THEME_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const LIGHT_THEME_VALUE: &str = "AppsUseLightTheme";

#[repr(C)]
pub struct NMHDR {
    pub hwnd_from: HWND,
    pub id_from: usize,
    pub code: u32,
}

#[repr(C)]
pub struct NMCUSTOMDRAW {
    pub hdr: NMHDR,
    pub draw_stage: u32,
    pub hdc: HDC,
    pub rc: RECT,
    pub item_spec: usize,
    pub item_state: u32,
    pub item_param: LPARAM,
}

#[repr(C)]
struct INITCOMMONCONTROLSEX {
    size: u32,
    classes: u32,
}

#[repr(C)]
struct HIGHCONTRASTW {
    size: u32,
    flags: u32,
    default_scheme: LPWSTR,
}

#[repr(C)]
struct OPENFILENAMEW {
    struct_size: u32,
    owner: HWND,
    instance: HINSTANCE,
    filter: LPCWSTR,
    custom_filter: LPWSTR,
    max_custom_filter: u32,
    filter_index: u32,
    file: LPWSTR,
    max_file: u32,
    file_title: LPWSTR,
    max_file_title: u32,
    initial_dir: LPCWSTR,
    title: LPCWSTR,
    flags: u32,
    file_offset: u16,
    file_extension: u16,
    def_ext: LPCWSTR,
    cust_data: LPARAM,
    hook: *mut c_void,
    template_name: LPCWSTR,
    reserved: *mut c_void,
    reserved_len: u32,
    flags_ex: u32,
}

#[link(name = "user32")]
extern "system" {
    pub fn SendMessageW(hwnd: HWND, msg: u32, w_param: WPARAM, l_param: LPARAM) -> LRESULT;
    pub fn GetDlgItem(hwnd: HWND, id: i32) -> HWND;
    pub fn GetDlgCtrlID(hwnd: HWND) -> i32;
    pub fn GetDpiForWindow(hwnd: HWND) -> u32;
    pub fn GetWindowRect(hwnd: HWND, rect: *mut RECT) -> BOOL;
    pub fn GetClientRect(hwnd: HWND, rect: *mut RECT) -> BOOL;
    pub fn AdjustWindowRectExForDpi(
        rect: *mut RECT,
        style: u32,
        has_menu: BOOL,
        ex_style: u32,
        dpi: u32,
    ) -> BOOL;
    pub fn SetWindowPos(
        hwnd: HWND,
        after: HWND,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> BOOL;
    pub fn ShowWindow(hwnd: HWND, command: i32) -> BOOL;
    pub fn IsIconic(hwnd: HWND) -> BOOL;
    pub fn IsDialogMessageW(hwnd: HWND, msg: *mut MSG) -> BOOL;
    pub fn SetFocus(hwnd: HWND) -> HWND;
    pub fn GetFocus() -> HWND;
    pub fn EnableWindow(hwnd: HWND, enable: BOOL) -> BOOL;
    pub fn SetTimer(hwnd: HWND, id: usize, elapse_ms: u32, callback: *mut c_void) -> usize;
    pub fn KillTimer(hwnd: HWND, id: usize) -> BOOL;
    pub fn InvalidateRect(hwnd: HWND, rect: *const RECT, erase: BOOL) -> BOOL;
    pub fn FillRect(hdc: HDC, rect: *const RECT, brush: HBRUSH) -> i32;
    pub fn DrawTextW(hdc: HDC, text: LPCWSTR, len: i32, rect: *mut RECT, format: u32) -> i32;
    fn SetWindowTextW(hwnd: HWND, text: LPCWSTR) -> BOOL;
    fn GetWindowTextLengthW(hwnd: HWND) -> i32;
    fn GetSysColor(index: i32) -> u32;
    fn LoadCursorW(instance: HINSTANCE, name: LPCWSTR) -> *mut c_void;
    fn MessageBoxW(hwnd: HWND, text: LPCWSTR, caption: LPCWSTR, kind: u32) -> i32;
    fn EnumWindows(callback: EnumWindowsProc, l_param: LPARAM) -> BOOL;
    fn IsWindowVisible(hwnd: HWND) -> BOOL;
    fn GetWindow(hwnd: HWND, command: u32) -> HWND;
    fn FindWindowW(class: LPCWSTR, title: LPCWSTR) -> HWND;
    fn AllowSetForegroundWindow(process_id: u32) -> BOOL;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn SetTextColor(hdc: HDC, color: u32) -> u32;
    pub fn SetBkColor(hdc: HDC, color: u32) -> u32;
    fn CreateSolidBrush(color: u32) -> HBRUSH;
    fn DeleteObject(object: *mut c_void) -> BOOL;
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike_out: u32,
        charset: u32,
        out_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch_and_family: u32,
        face: LPCWSTR,
    ) -> HFONT;
}

#[link(name = "comctl32")]
extern "system" {
    fn InitCommonControlsEx(init: *const INITCOMMONCONTROLSEX) -> BOOL;
}

#[link(name = "uxtheme")]
extern "system" {
    fn SetWindowTheme(hwnd: HWND, app_name: LPCWSTR, id_list: LPCWSTR) -> i32;
}

#[link(name = "dwmapi")]
extern "system" {
    fn DwmSetWindowAttribute(hwnd: HWND, attribute: u32, data: *const c_void, size: u32) -> i32;
    fn DwmGetWindowAttribute(hwnd: HWND, attribute: u32, data: *mut c_void, size: u32) -> i32;
}

#[link(name = "comdlg32")]
extern "system" {
    fn GetOpenFileNameW(dialog: *mut OPENFILENAMEW) -> BOOL;
}

pub struct Brush(HBRUSH);

impl Brush {
    pub fn new(color: u32) -> Self {
        Self(unsafe { CreateSolidBrush(color) })
    }

    pub fn raw(&self) -> HBRUSH {
        self.0
    }
}

impl Drop for Brush {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.0);
        }
    }
}

pub struct Font(HFONT);

impl Font {
    pub fn new(face: &str, pixel_height: i32, weight: i32) -> Self {
        let face = to_wide_null(face);
        Self(unsafe {
            CreateFontW(
                -pixel_height,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                0,
                0,
                CLEARTYPE_QUALITY,
                0,
                face.as_ptr(),
            )
        })
    }

    pub fn raw(&self) -> HFONT {
        self.0
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.0);
        }
    }
}

pub fn init_common_controls() {
    let init = INITCOMMONCONTROLSEX {
        size: size_of::<INITCOMMONCONTROLSEX>() as u32,
        classes: ICC_WIN95_CLASSES,
    };
    unsafe {
        InitCommonControlsEx(&init);
    }
}

pub fn arrow_cursor() -> *mut c_void {
    unsafe { LoadCursorW(null_mut(), IDC_ARROW as LPCWSTR) }
}

pub fn system_window_colors() -> (u32, u32) {
    unsafe { (GetSysColor(COLOR_WINDOW), GetSysColor(COLOR_WINDOWTEXT)) }
}

pub fn prefers_dark_apps() -> bool {
    !is_high_contrast() && registry::read_dword(THEME_KEY, LIGHT_THEME_VALUE) == Some(0)
}

fn is_high_contrast() -> bool {
    let mut info: HIGHCONTRASTW = unsafe { zeroed() };
    info.size = size_of::<HIGHCONTRASTW>() as u32;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            info.size,
            (&mut info as *mut HIGHCONTRASTW).cast(),
            0,
        )
    };
    ok != 0 && info.flags & HCF_HIGHCONTRASTON != 0
}

pub fn set_dark_title_bar(hwnd: HWND, dark: bool) {
    let value = BOOL::from(dark);
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&value as *const BOOL).cast(),
            size_of::<BOOL>() as u32,
        );
    }
}

pub fn set_control_theme(hwnd: HWND, dark: bool, is_dropdown: bool) {
    let name = to_wide_null(match (dark, is_dropdown) {
        (true, true) => "DarkMode_CFD",
        (true, false) => "DarkMode_Explorer",
        (false, true) => "CFD",
        (false, false) => "Explorer",
    });
    unsafe {
        SetWindowTheme(hwnd, name.as_ptr(), core::ptr::null());
    }
}

pub fn set_text(hwnd: HWND, text: &str) {
    let text = to_wide_null(text);
    unsafe {
        SetWindowTextW(hwnd, text.as_ptr());
    }
}

pub fn ask_yes_no(owner: HWND, title: &str, text: &str) -> bool {
    let title = to_wide_null(title);
    let text = to_wide_null(text);
    let answer =
        unsafe { MessageBoxW(owner, text.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONQUESTION) };
    answer == IDYES
}

pub fn work_area_at_cursor() -> RECT {
    let point = get_cursor_pos().unwrap_or(POINT { x: 0, y: 0 });
    let mut info: MONITORINFOEXW = unsafe { zeroed() };
    info.cb_size = size_of::<MONITORINFOEXW>() as u32;
    unsafe {
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info);
    }
    info.rc_work
}

pub fn find_window(class: &str, title: &str) -> Option<HWND> {
    let class = to_wide_null(class);
    let title = to_wide_null(title);
    let hwnd = unsafe { FindWindowW(class.as_ptr(), title.as_ptr()) };
    (!hwnd.is_null()).then_some(hwnd)
}

pub fn let_other_process_take_focus() {
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
    }
}

pub fn pick_exe(owner: HWND) -> Option<String> {
    let filter: Vec<u16> = "Apps (*.exe)\0*.exe\0\0".encode_utf16().collect();
    let title = to_wide_null("Choose an app");
    let mut file = vec![0u16; PATH_CAPACITY];
    let mut dialog: OPENFILENAMEW = unsafe { zeroed() };
    dialog.struct_size = size_of::<OPENFILENAMEW>() as u32;
    dialog.owner = owner;
    dialog.filter = filter.as_ptr();
    dialog.file = file.as_mut_ptr();
    dialog.max_file = file.len() as u32;
    dialog.title = title.as_ptr();
    dialog.flags = OFN_HIDEREADONLY | OFN_NOCHANGEDIR | OFN_FILEMUSTEXIST;
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return None;
    }
    let len = file.iter().position(|unit| *unit == 0)?;
    Some(String::from_utf16_lossy(&file[..len]))
}

pub fn running_app_paths() -> Vec<String> {
    let mut pids: Vec<u32> = Vec::new();
    unsafe {
        EnumWindows(collect_app_pid, (&mut pids as *mut Vec<u32>) as LPARAM);
    }
    pids.sort_unstable();
    pids.dedup();
    pids.into_iter()
        .filter(|pid| *pid != std::process::id())
        .filter_map(query_process_image_path)
        .collect()
}

unsafe extern "system" fn collect_app_pid(hwnd: HWND, l_param: LPARAM) -> BOOL {
    let is_app_window = IsWindowVisible(hwnd) != 0
        && GetWindow(hwnd, GW_OWNER).is_null()
        && GetWindowTextLengthW(hwnd) > 0
        && !is_cloaked(hwnd);
    if is_app_window {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        (*(l_param as *mut Vec<u32>)).push(pid);
    }
    1
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    let status = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            size_of::<u32>() as u32,
        )
    };
    status == 0 && cloaked != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn struct_sizes_match_x86_64_abi() {
        assert_eq!(size_of::<NMHDR>(), 24);
        assert_eq!(size_of::<NMCUSTOMDRAW>(), 80);
        assert_eq!(size_of::<OPENFILENAMEW>(), 152);
        assert_eq!(size_of::<HIGHCONTRASTW>(), 16);
    }
}
