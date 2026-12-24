use core::cell::{Cell, RefCell};
use core::mem::{size_of, zeroed};
use core::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Arc;
use std::thread;

use crate::config::{AppFilterMode, AppProfile, ScrollConfig};
use crate::feel::{self, FeelControl};
use crate::process_filter;
use crate::settings::SettingsStore;
use crate::startup::StartupEntry;
use crate::updater::{Updates, CURRENT_VERSION};
use crate::win32::{
    self, AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, GetMessageW, GetModuleHandleW, GetWindowLongPtrW,
    PostMessageW, PostQuitMessage, RegisterClassExW, SetForegroundWindow, SetWindowLongPtrW,
    TrackPopupMenu, TranslateMessage, GWLP_USERDATA, HMENU, HWND, LPARAM, LRESULT, MF_GRAYED,
    MF_SEPARATOR, MF_STRING, MSG, RECT, TPM_LEFTALIGN, WM_APP, WM_COMMAND, WM_DESTROY,
    WNDCLASSEXW, WPARAM,
};
use crate::win32_ui::{self as ui, Brush, Font};

const CLASS_NAME: &str = "SmoothScrollSettingsWindow";
const TITLE: &str = "SmoothScroll Settings";
const WINDOW_STYLE: u32 =
    ui::WS_CAPTION | ui::WS_SYSMENU | ui::WS_MINIMIZEBOX | ui::WS_CLIPCHILDREN;

const WM_REFRESH_CONTROLS: u32 = WM_APP + 1;
const WM_BRING_TO_FRONT: u32 = WM_APP + 2;
const SAVE_TIMER_ID: usize = 1;
const SAVE_DELAY_MS: u32 = 400;

const ID_ENABLED: usize = 100;
const ID_STARTUP: usize = 101;
const ID_INVERT_VERTICAL: usize = 102;
const ID_INVERT_HORIZONTAL: usize = 103;
const ID_SHIFT_HORIZONTAL: usize = 104;
const ID_ONLY_LISTED: usize = 105;
const ID_ALL_EXCEPT_LISTED: usize = 106;
const ID_AUTO_UPDATE: usize = 107;
const ID_APP_LIST: usize = 110;
const ID_ADD_RUNNING: usize = 111;
const ID_BROWSE: usize = 112;
const ID_REMOVE: usize = 113;
const ID_RESET: usize = 114;
const ID_STATUS: usize = 115;
const ID_APP_PICKER: usize = 116;
const ID_ADD_PROFILE: usize = 117;
const ID_CHECK_UPDATE: usize = 118;
const ID_SLIDER_BASE: usize = 200;
const ID_VALUE_BASE: usize = 300;
const ID_LABEL: usize = 400;

const FONT_FACE: &str = "Segoe UI";
const FONT_HEIGHT: i32 = 12;
const WEIGHT_NORMAL: i32 = 400;
const WEIGHT_SEMIBOLD: i32 = 600;

const MARGIN: i32 = 20;
const COLUMN_WIDTH: i32 = 340;
const COLUMN_GAP: i32 = 36;
const CLIENT_WIDTH: i32 = 2 * (MARGIN + COLUMN_WIDTH) + COLUMN_GAP;
const SECTION_GAP: i32 = 14;
const HEADER_HEIGHT: i32 = 24;
const CHECK_HEIGHT: i32 = 24;
const SLIDER_HEIGHT: i32 = 30;
const SLIDER_LABEL_WIDTH: i32 = 90;
const SLIDER_VALUE_WIDTH: i32 = 56;
const SLIDER_TEXT_INSET: i32 = 6;
const SLIDER_TRACK_INSET: i32 = 3;
const SLIDER_PAGE_STEP: isize = 10;
const LIST_HEIGHT: i32 = 128;
const DROPDOWN_HEIGHT: i32 = 240;
const VERSION_WIDTH: i32 = 96;
const BUTTON_HEIGHT: i32 = 28;
const BUTTON_GAP: i32 = 8;
const BUTTON_WIDTH: i32 = 90;
const WIDE_BUTTON_WIDTH: i32 = 130;
const RESET_BUTTON_WIDTH: i32 = 150;
const CHECK_GLYPH_WIDTH: i32 = 17;

const DARK_BACKGROUND: u32 = rgb(32, 32, 32);
const DARK_TEXT: u32 = rgb(240, 240, 240);
const DARK_FIELD: u32 = rgb(43, 43, 43);
const DARK_TRACK: u32 = rgb(110, 110, 110);

const fn rgb(red: u32, green: u32, blue: u32) -> u32 {
    red | (green << 8) | (blue << 16)
}

const SHARED_SETTINGS_TEXT: &str = "All apps";
const RESET_SHARED_TEXT: &str = "Reset sliders";
const RESET_APP_TEXT: &str = "Use shared settings";

type Toggle = fn(&mut ScrollConfig) -> &mut bool;

struct Checkbox {
    id: usize,
    text: &'static str,
    toggle: Option<Toggle>,
    is_per_app: bool,
}

const CHECKBOXES: [Checkbox; 6] = [
    Checkbox {
        id: ID_ENABLED,
        text: "Smooth scrolling",
        toggle: Some(|config| &mut config.enabled),
        is_per_app: false,
    },
    Checkbox {
        id: ID_STARTUP,
        text: "Start with Windows",
        toggle: None,
        is_per_app: false,
    },
    Checkbox {
        id: ID_AUTO_UPDATE,
        text: "Update automatically",
        toggle: Some(|config| &mut config.auto_update),
        is_per_app: false,
    },
    Checkbox {
        id: ID_INVERT_VERTICAL,
        text: "Reverse vertical scrolling",
        toggle: Some(|config| &mut config.invert_vertical),
        is_per_app: true,
    },
    Checkbox {
        id: ID_INVERT_HORIZONTAL,
        text: "Reverse horizontal scrolling",
        toggle: Some(|config| &mut config.invert_horizontal),
        is_per_app: true,
    },
    Checkbox {
        id: ID_SHIFT_HORIZONTAL,
        text: "Shift plus wheel scrolls sideways",
        toggle: Some(|config| &mut config.shift_horizontal_enabled),
        is_per_app: true,
    },
];

struct FilterChoice {
    id: usize,
    text: &'static str,
    mode: AppFilterMode,
}

const FILTER_CHOICES: [FilterChoice; 2] = [
    FilterChoice {
        id: ID_ONLY_LISTED,
        text: "Only these apps",
        mode: AppFilterMode::OnlyListed,
    },
    FilterChoice {
        id: ID_ALL_EXCEPT_LISTED,
        text: "All apps except these",
        mode: AppFilterMode::AllExceptListed,
    },
];

pub struct SettingsWindow {
    store: Arc<SettingsStore>,
    updates: Arc<Updates>,
    is_open: Arc<AtomicBool>,
    hwnd: Arc<AtomicIsize>,
}

impl SettingsWindow {
    pub fn new(store: Arc<SettingsStore>, updates: Arc<Updates>) -> Self {
        let hwnd = Arc::new(AtomicIsize::new(0));
        let observed = Arc::clone(&hwnd);
        store.observe(move || post(&observed, WM_REFRESH_CONTROLS));
        let observed = Arc::clone(&hwnd);
        updates.observe(move || post(&observed, WM_REFRESH_CONTROLS));
        Self {
            store,
            updates,
            is_open: Arc::new(AtomicBool::new(false)),
            hwnd,
        }
    }

    pub fn is_open(&self) -> bool {
        self.is_open.load(Ordering::Acquire)
    }

    pub fn show(&self) {
        if self.is_open.swap(true, Ordering::AcqRel) {
            post(&self.hwnd, WM_BRING_TO_FRONT);
            return;
        }
        let store = Arc::clone(&self.store);
        let updates = Arc::clone(&self.updates);
        let is_open = Arc::clone(&self.is_open);
        let hwnd = Arc::clone(&self.hwnd);
        thread::spawn(move || {
            run_window(store, updates, &hwnd);
            hwnd.store(0, Ordering::Release);
            is_open.store(false, Ordering::Release);
        });
    }
}

fn post(hwnd: &AtomicIsize, msg: u32) {
    let raw = hwnd.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            PostMessageW(raw as HWND, msg, 0, 0);
        }
    }
}

struct Theme {
    is_dark: bool,
    text_color: u32,
    background_color: u32,
    field_color: u32,
    background: Brush,
    field: Brush,
    track: Brush,
}

impl Theme {
    fn current() -> Self {
        let is_dark = ui::prefers_dark_apps();
        let (background_color, text_color, field_color) = if is_dark {
            (DARK_BACKGROUND, DARK_TEXT, DARK_FIELD)
        } else {
            let (window, text) = ui::system_window_colors();
            (window, text, window)
        };
        Self {
            is_dark,
            text_color,
            background_color,
            field_color,
            background: Brush::new(background_color),
            field: Brush::new(field_color),
            track: Brush::new(DARK_TRACK),
        }
    }
}

struct Fonts {
    normal: Font,
    header: Font,
}

impl Fonts {
    fn for_dpi(dpi: i32) -> Self {
        let height = scale(FONT_HEIGHT, dpi);
        Self {
            normal: Font::new(FONT_FACE, height, WEIGHT_NORMAL),
            header: Font::new(FONT_FACE, scale(FONT_HEIGHT + 2, dpi), WEIGHT_SEMIBOLD),
        }
    }
}

#[derive(Clone, Copy)]
struct Area {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

struct PlacedControl {
    hwnd: HWND,
    area: Area,
    is_header: bool,
}

struct WindowState {
    hwnd: HWND,
    store: Arc<SettingsStore>,
    updates: Arc<Updates>,
    problem: Cell<&'static str>,
    startup: Option<StartupEntry>,
    controls: Vec<PlacedControl>,
    client_height: i32,
    theme: RefCell<Theme>,
    fonts: RefCell<Fonts>,
    dpi: Cell<i32>,
    shown_apps: RefCell<Vec<String>>,
    shown_picker: RefCell<Vec<String>>,
    edited_app: RefCell<Option<String>>,
    last_focus: Cell<HWND>,
    _icon: Option<win32::OwnedIcon>,
}

fn run_window(store: Arc<SettingsStore>, updates: Arc<Updates>, shared_hwnd: &AtomicIsize) {
    ui::init_common_controls();
    let Some(hwnd) = create_frame() else {
        return;
    };

    let icon = win32::OwnedIcon::load_small(win32::ACTIVE_ICON_RESOURCE_ID);
    if let Some(icon) = &icon {
        send(hwnd, ui::WM_SETICON, ui::ICON_SMALL, icon.raw() as LPARAM);
    }

    let (controls, client_height) = ControlBuilder::new(hwnd).build();
    let dpi = unsafe { ui::GetDpiForWindow(hwnd) } as i32;
    let state = Box::new(WindowState {
        hwnd,
        store,
        updates,
        problem: Cell::new(""),
        startup: StartupEntry::for_current_exe(),
        controls,
        client_height,
        theme: RefCell::new(Theme::current()),
        fonts: RefCell::new(Fonts::for_dpi(dpi)),
        dpi: Cell::new(dpi),
        shown_apps: RefCell::new(Vec::new()),
        shown_picker: RefCell::new(Vec::new()),
        edited_app: RefCell::new(None),
        last_focus: Cell::new(control(hwnd, ID_ENABLED)),
        _icon: icon,
    });

    state.apply_theme();
    state.apply_layout();
    state.center_on_screen();
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, &*state as *const WindowState as isize);
    }
    shared_hwnd.store(hwnd as isize, Ordering::Release);
    state.refresh();
    state.refresh_startup();
    unsafe {
        ui::ShowWindow(hwnd, ui::SW_SHOW);
        SetForegroundWindow(hwnd);
    }

    let mut msg: MSG = unsafe { zeroed() };
    while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
        unsafe {
            if ui::IsDialogMessageW(hwnd, &mut msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

fn create_frame() -> Option<HWND> {
    let instance = unsafe { GetModuleHandleW(null()) };
    let class_name = win32::to_wide_null(CLASS_NAME);
    let title = win32::to_wide_null(TITLE);
    let class = WNDCLASSEXW {
        cb_size: size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfn_wnd_proc: Some(window_proc),
        cb_cls_extra: 0,
        cb_wnd_extra: 0,
        h_instance: instance,
        h_icon: null_mut(),
        h_cursor: ui::arrow_cursor(),
        hbr_background: null_mut(),
        lpsz_menu_name: null(),
        lpsz_class_name: class_name.as_ptr(),
        h_icon_sm: null_mut(),
    };
    let work = ui::work_area_at_cursor();
    let hwnd = unsafe {
        RegisterClassExW(&class);
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WINDOW_STYLE,
            work.left,
            work.top,
            CLIENT_WIDTH,
            CLIENT_WIDTH,
            null_mut(),
            null_mut(),
            instance,
            null_mut(),
        )
    };
    (!hwnd.is_null()).then_some(hwnd)
}

struct ControlBuilder {
    parent: HWND,
    x: i32,
    y: i32,
    controls: Vec<PlacedControl>,
}

impl ControlBuilder {
    fn new(parent: HWND) -> Self {
        Self {
            parent,
            x: MARGIN,
            y: MARGIN - BUTTON_GAP,
            controls: Vec::new(),
        }
    }

    fn build(mut self) -> (Vec<PlacedControl>, i32) {
        let top = self.y;
        self.header("General");
        self.checkboxes(&[ID_ENABLED, ID_STARTUP, ID_AUTO_UPDATE]);

        self.y += SECTION_GAP;
        self.header("Apps");
        self.filter_choices();
        self.app_list();
        self.y += BUTTON_GAP;
        self.button_row(&[
            (ID_ADD_RUNNING, "Add running app", WIDE_BUTTON_WIDTH),
            (ID_BROWSE, "Browse", BUTTON_WIDTH),
            (ID_REMOVE, "Remove", BUTTON_WIDTH),
        ]);
        let left_bottom = self.y;

        self.x += COLUMN_WIDTH + COLUMN_GAP;
        self.y = top;
        self.header("Settings for");
        self.app_picker();
        self.y += BUTTON_GAP;
        for (index, slider) in FeelControl::ALL.into_iter().enumerate() {
            self.slider(index, slider);
        }
        self.y += BUTTON_GAP;
        self.checkboxes(&[ID_INVERT_VERTICAL, ID_INVERT_HORIZONTAL, ID_SHIFT_HORIZONTAL]);
        self.y = left_bottom - BUTTON_HEIGHT;
        self.button_row(&[(ID_RESET, RESET_SHARED_TEXT, RESET_BUTTON_WIDTH)]);

        self.x = MARGIN;
        self.y = left_bottom + SECTION_GAP;
        let footer = self.row(BUTTON_HEIGHT);
        let text = Area {
            y: footer.y + SLIDER_TEXT_INSET,
            height: footer.height - SLIDER_TEXT_INSET,
            ..footer
        };
        let version = Area { width: VERSION_WIDTH, ..text };
        let button = Area {
            x: footer.x + VERSION_WIDTH,
            width: BUTTON_WIDTH,
            ..footer
        };
        let status_x = button.x + button.width + 2 * BUTTON_GAP;
        let status = Area {
            x: status_x,
            width: CLIENT_WIDTH - MARGIN - status_x,
            ..text
        };
        let version_text = format!("Version {CURRENT_VERSION}");
        self.add("STATIC", &version_text, ui::SS_NOPREFIX, ID_LABEL, version);
        self.add("BUTTON", "Check now", ui::WS_TABSTOP, ID_CHECK_UPDATE, button);
        self.add("STATIC", "", ui::SS_NOPREFIX, ID_STATUS, status);
        (self.controls, self.y + MARGIN - BUTTON_GAP)
    }

    fn app_picker(&mut self) {
        let row = self.row(BUTTON_HEIGHT);
        let picker = Area {
            width: row.width - BUTTON_WIDTH - BUTTON_GAP,
            height: DROPDOWN_HEIGHT,
            ..row
        };
        let button = Area {
            x: row.x + row.width - BUTTON_WIDTH,
            width: BUTTON_WIDTH,
            ..row
        };
        let style = ui::CBS_DROPDOWNLIST | ui::WS_VSCROLL | ui::WS_TABSTOP;
        self.add("COMBOBOX", "", style, ID_APP_PICKER, picker);
        self.add("BUTTON", "Add app", ui::WS_TABSTOP, ID_ADD_PROFILE, button);
    }

    fn header(&mut self, text: &str) {
        let area = self.row(HEADER_HEIGHT);
        self.add("STATIC", text, ui::SS_NOPREFIX, ID_LABEL, area);
        if let Some(added) = self.controls.last_mut() {
            added.is_header = true;
        }
    }

    fn checkboxes(&mut self, ids: &[usize]) {
        for checkbox in ids.iter().copied().filter_map(find_checkbox) {
            let area = self.row(CHECK_HEIGHT);
            let style = ui::BS_AUTOCHECKBOX | ui::WS_TABSTOP;
            self.add("BUTTON", checkbox.text, style, checkbox.id, area);
        }
    }

    fn filter_choices(&mut self) {
        let row = self.row(CHECK_HEIGHT);
        let width = row.width / FILTER_CHOICES.len() as i32;
        let mut group = ui::WS_GROUP | ui::WS_TABSTOP;
        let mut x = row.x;
        for choice in &FILTER_CHOICES {
            let style = ui::BS_AUTORADIOBUTTON | group;
            self.add("BUTTON", choice.text, style, choice.id, Area { x, width, ..row });
            group = 0;
            x += width;
        }
    }

    fn slider(&mut self, index: usize, slider: FeelControl) {
        let row = self.row(SLIDER_HEIGHT);
        let text_y = row.y + SLIDER_TEXT_INSET;
        let text_height = row.height - SLIDER_TEXT_INSET;
        let label = Area { y: text_y, width: SLIDER_LABEL_WIDTH, height: text_height, ..row };
        let track = Area {
            x: row.x + SLIDER_LABEL_WIDTH,
            y: row.y + SLIDER_TRACK_INSET,
            width: row.width - SLIDER_LABEL_WIDTH - SLIDER_VALUE_WIDTH,
            height: row.height - SLIDER_TRACK_INSET,
        };
        let value = Area {
            x: track.x + track.width,
            y: text_y,
            width: SLIDER_VALUE_WIDTH,
            height: text_height,
        };
        self.add("STATIC", slider.label(), ui::SS_NOPREFIX, ID_LABEL, label);
        let style = ui::TBS_NOTICKS | ui::WS_TABSTOP;
        let hwnd = self.add("msctls_trackbar32", slider.label(), style, ID_SLIDER_BASE + index, track);
        let (min, max) = slider.range();
        send(hwnd, ui::TBM_SETRANGEMIN, 0, min as LPARAM);
        send(hwnd, ui::TBM_SETRANGEMAX, 0, max as LPARAM);
        send(hwnd, ui::TBM_SETPAGESIZE, 0, SLIDER_PAGE_STEP);
        let style = ui::SS_RIGHT | ui::SS_NOPREFIX;
        self.add("STATIC", "", style, ID_VALUE_BASE + index, value);
    }

    fn app_list(&mut self) {
        let area = self.row(LIST_HEIGHT);
        let style = ui::LBS_NOTIFY
            | ui::LBS_NOINTEGRALHEIGHT
            | ui::WS_BORDER
            | ui::WS_VSCROLL
            | ui::WS_GROUP
            | ui::WS_TABSTOP;
        self.add("LISTBOX", "", style, ID_APP_LIST, area);
    }

    fn button_row(&mut self, buttons: &[(usize, &str, i32)]) {
        let row = self.row(BUTTON_HEIGHT);
        let mut x = row.x;
        for (id, text, width) in buttons {
            self.add("BUTTON", text, ui::WS_TABSTOP, *id, Area { x, width: *width, ..row });
            x += width + BUTTON_GAP;
        }
    }

    fn row(&mut self, height: i32) -> Area {
        let area = Area { x: self.x, y: self.y, width: COLUMN_WIDTH, height };
        self.y += height;
        area
    }

    fn add(&mut self, class: &str, text: &str, style: u32, id: usize, area: Area) -> HWND {
        let class = win32::to_wide_null(class);
        let text = win32::to_wide_null(text);
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                text.as_ptr(),
                style | ui::WS_CHILD | ui::WS_VISIBLE,
                0,
                0,
                0,
                0,
                self.parent,
                id as HMENU,
                GetModuleHandleW(null()),
                null_mut(),
            )
        };
        self.controls.push(PlacedControl { hwnd, area, is_header: false });
        hwnd
    }
}

impl WindowState {
    fn apply_theme(&self) {
        let theme = self.theme.borrow();
        ui::set_dark_title_bar(self.hwnd, theme.is_dark);
        for placed in &self.controls {
            let is_dropdown = placed.hwnd == control(self.hwnd, ID_APP_PICKER);
            ui::set_control_theme(placed.hwnd, theme.is_dark, is_dropdown);
        }
        unsafe {
            ui::InvalidateRect(self.hwnd, null(), 1);
        }
    }

    fn apply_layout(&self) {
        let dpi = self.dpi.get();
        let fonts = self.fonts.borrow();
        for placed in &self.controls {
            let font = if placed.is_header { &fonts.header } else { &fonts.normal };
            let area = placed.area;
            send(placed.hwnd, ui::WM_SETFONT, font.raw() as WPARAM, 1);
            unsafe {
                ui::SetWindowPos(
                    placed.hwnd,
                    null_mut(),
                    scale(area.x, dpi),
                    scale(area.y, dpi),
                    scale(area.width, dpi),
                    scale(area.height, dpi),
                    ui::SWP_NOZORDER | ui::SWP_NOACTIVATE,
                );
            }
        }
    }

    fn center_on_screen(&self) {
        let dpi = self.dpi.get();
        let mut frame = RECT {
            left: 0,
            top: 0,
            right: scale(CLIENT_WIDTH, dpi),
            bottom: scale(self.client_height, dpi),
        };
        unsafe {
            ui::AdjustWindowRectExForDpi(&mut frame, WINDOW_STYLE, 0, 0, dpi as u32);
        }
        let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
        let work = ui::work_area_at_cursor();
        let x = work.left + (work.right - work.left - width) / 2;
        let y = work.top + ((work.bottom - work.top - height) / 2).max(0);
        self.place(x, y, width, height);
    }

    fn place(&self, x: i32, y: i32, width: i32, height: i32) {
        let flags = ui::SWP_NOZORDER | ui::SWP_NOACTIVATE;
        unsafe {
            ui::SetWindowPos(self.hwnd, null_mut(), x, y, width, height, flags);
        }
    }

    fn change_dpi(&self, dpi: i32, suggested: RECT) {
        self.dpi.set(dpi);
        let old_fonts = self.fonts.replace(Fonts::for_dpi(dpi));
        self.apply_layout();
        drop(old_fonts);
        self.place(
            suggested.left,
            suggested.top,
            suggested.right - suggested.left,
            suggested.bottom - suggested.top,
        );
    }

    fn refresh(&self) {
        let mut shared = self.store.snapshot();
        self.refresh_picker(&shared);
        let mut config = shared.settings_for(self.edited_app.borrow().as_deref());
        for checkbox in &CHECKBOXES {
            if let Some(field) = checkbox.toggle {
                let source = if checkbox.is_per_app { &mut config } else { &mut shared };
                self.set_checked(checkbox.id, *field(source));
            }
        }
        for (index, slider) in FeelControl::ALL.into_iter().enumerate() {
            let hwnd = control(self.hwnd, ID_SLIDER_BASE + index);
            let position = slider.position(&config) as LPARAM;
            if send(hwnd, ui::TBM_GETPOS, 0, 0) != position {
                send(hwnd, ui::TBM_SETPOS, 1, position);
            }
            ui::set_text(control(self.hwnd, ID_VALUE_BASE + index), &slider.value_text(&config));
        }
        for choice in &FILTER_CHOICES {
            self.set_checked(choice.id, choice.mode == shared.app_filter);
        }
        self.refresh_apps(shared.listed_apps().to_vec());
        self.refresh_status();
    }

    fn refresh_picker(&self, config: &ScrollConfig) {
        let picker = control(self.hwnd, ID_APP_PICKER);
        let apps = config.configurable_apps();
        let selected = self.edited_app.borrow().as_ref().and_then(|edited| {
            apps.iter().position(|app| process_filter::same_target(app, edited))
        });
        self.edited_app.replace(selected.map(|index| apps[index].clone()));

        let mut texts = vec![SHARED_SETTINGS_TEXT.to_string()];
        texts.extend(apps.iter().map(|app| {
            let name = process_filter::file_name(app);
            if config.has_profile(app) {
                format!("{name}  (own settings)")
            } else {
                name.to_string()
            }
        }));
        if *self.shown_picker.borrow() != texts {
            send(picker, ui::CB_RESETCONTENT, 0, 0);
            for text in &texts {
                let text = win32::to_wide_null(text);
                send(picker, ui::CB_ADDSTRING, 0, text.as_ptr() as LPARAM);
            }
            self.shown_picker.replace(texts);
        }
        send(picker, ui::CB_SETCURSEL, selected.map_or(0, |index| index + 1), 0);

        let has_own = selected.is_some_and(|index| config.has_profile(&apps[index]));
        let reset = control(self.hwnd, ID_RESET);
        let text = if selected.is_some() { RESET_APP_TEXT } else { RESET_SHARED_TEXT };
        ui::set_text(reset, text);
        unsafe {
            let is_usable = selected.is_none() || has_own;
            if !is_usable && ui::GetFocus() == reset {
                ui::SetFocus(picker);
            }
            ui::EnableWindow(reset, i32::from(is_usable));
        }
    }

    fn pick_edited_app(&self) {
        let index = send(control(self.hwnd, ID_APP_PICKER), ui::CB_GETCURSEL, 0, 0);
        let apps = self.store.snapshot().configurable_apps();
        let app = usize::try_from(index)
            .ok()
            .and_then(|index| index.checked_sub(1))
            .and_then(|index| apps.get(index).cloned());
        self.edited_app.replace(app);
        self.refresh();
    }

    fn refresh_startup(&self) {
        let is_enabled = self.startup.as_ref().is_some_and(StartupEntry::is_enabled);
        self.set_checked(ID_STARTUP, is_enabled);
    }

    fn refresh_apps(&self, apps: Vec<String>) {
        if *self.shown_apps.borrow() != apps {
            let list = control(self.hwnd, ID_APP_LIST);
            send(list, ui::LB_RESETCONTENT, 0, 0);
            for app in &apps {
                let text = win32::to_wide_null(&describe_target(app));
                send(list, ui::LB_ADDSTRING, 0, text.as_ptr() as LPARAM);
            }
            self.shown_apps.replace(apps);
        }
        self.refresh_remove_button();
    }

    fn refresh_remove_button(&self) {
        let button = control(self.hwnd, ID_REMOVE);
        let has_selection = self.selected_app().is_some();
        unsafe {
            if !has_selection && ui::GetFocus() == button {
                ui::SetFocus(control(self.hwnd, ID_APP_LIST));
            }
            ui::EnableWindow(button, i32::from(has_selection));
        }
    }

    fn selected_app(&self) -> Option<usize> {
        let index = send(control(self.hwnd, ID_APP_LIST), ui::LB_GETCURSEL, 0, 0);
        usize::try_from(index).ok()
    }

    fn set_checked(&self, id: usize, checked: bool) {
        send(control(self.hwnd, id), ui::BM_SETCHECK, usize::from(checked), 0);
    }

    fn is_checked(&self, id: usize) -> bool {
        send(control(self.hwnd, id), ui::BM_GETCHECK, 0, 0) == 1
    }

    fn change(&self, change: impl FnOnce(&mut ScrollConfig)) {
        self.store.update(change);
        unsafe {
            ui::SetTimer(self.hwnd, SAVE_TIMER_ID, SAVE_DELAY_MS, null_mut());
        }
    }

    fn change_edited(&self, change: impl FnOnce(&mut ScrollConfig)) {
        let app = self.edited_app.borrow().clone();
        self.change(|config| config.update_settings_for(app.as_deref(), change));
    }

    fn save(&self) {
        unsafe {
            ui::KillTimer(self.hwnd, SAVE_TIMER_ID);
        }
        let status = match self.store.save_pending() {
            Ok(()) => "",
            Err(_) => "Could not save. Move SmoothScroll to a folder you can write to.",
        };
        self.set_status(status);
    }

    fn set_status(&self, problem: &'static str) {
        self.problem.set(problem);
        self.refresh_status();
    }

    fn refresh_status(&self) {
        let text = match self.problem.get() {
            "" => self.updates.status_text(),
            problem => problem.to_string(),
        };
        ui::set_text(control(self.hwnd, ID_STATUS), &text);
    }

    fn on_slider(&self, slider_hwnd: HWND) {
        let id = unsafe { ui::GetDlgCtrlID(slider_hwnd) } as usize;
        let Some(slider) = id
            .checked_sub(ID_SLIDER_BASE)
            .and_then(|index| FeelControl::ALL.get(index))
        else {
            return;
        };
        let position = send(slider_hwnd, ui::TBM_GETPOS, 0, 0) as i32;
        self.change_edited(|config| {
            if slider.position(config) != position {
                slider.apply(config, position);
            }
        });
    }

    fn on_command(&self, id: usize, code: u32) {
        if id == ID_APP_LIST {
            if code == ui::LBN_SELCHANGE {
                self.refresh_remove_button();
            }
            return;
        }
        if id == ID_APP_PICKER {
            if code == ui::CBN_SELCHANGE {
                self.pick_edited_app();
            }
            return;
        }
        if code != ui::BN_CLICKED {
            return;
        }
        if let Some((checkbox, field)) =
            find_checkbox(id).and_then(|checkbox| Some((checkbox, checkbox.toggle?)))
        {
            let checked = self.is_checked(id);
            if checkbox.is_per_app {
                self.change_edited(|config| *field(config) = checked);
            } else {
                self.change(|config| *field(config) = checked);
            }
            return;
        }
        if let Some(choice) = FILTER_CHOICES.iter().find(|choice| choice.id == id) {
            self.change(|config| config.app_filter = choice.mode);
            return;
        }
        match id {
            ID_STARTUP => self.toggle_startup(),
            ID_ADD_RUNNING => self.add_running_app(),
            ID_BROWSE => {
                if let Some(path) = ui::pick_exe(self.hwnd) {
                    self.add_app(&path);
                }
            }
            ID_REMOVE => self.remove_selected_app(),
            ID_ADD_PROFILE => self.add_app_with_own_settings(),
            ID_RESET => self.reset(),
            ID_CHECK_UPDATE => self.updates.request_check(),
            ui::IDCANCEL => unsafe {
                DestroyWindow(self.hwnd);
            },
            _ => {}
        }
    }

    fn toggle_startup(&self) {
        let wanted = self.is_checked(ID_STARTUP);
        let changed = self.startup.as_ref().is_some_and(|entry| entry.set_enabled(wanted));
        self.set_status(if changed { "" } else { "Windows did not allow the startup change." });
        self.refresh_startup();
    }

    fn add_app(&self, target: &str) {
        self.change(|config| {
            process_filter::add_target(config.listed_apps_mut(), target);
        });
    }

    fn remove_selected_app(&self) {
        let Some(index) = self.selected_app() else {
            return;
        };
        let Some(app) = self.shown_apps.borrow().get(index).cloned() else {
            return;
        };
        self.change(|config| {
            config.listed_apps_mut().retain(|path| *path != app);
            if config.app_filter == AppFilterMode::OnlyListed {
                config.remove_profile(&app);
            }
        });
        self.refresh();
        let last = self.shown_apps.borrow().len().checked_sub(1);
        if let Some(last) = last {
            send(control(self.hwnd, ID_APP_LIST), ui::LB_SETCURSEL, index.min(last), 0);
        }
        self.refresh_remove_button();
    }

    fn reset(&self) {
        if let Some(app) = self.edited_app.borrow().as_deref() {
            self.change(|config| config.remove_profile(app));
            return;
        }
        let question = "Set all sliders back to their defaults? Your apps keep their own settings.";
        if ui::ask_yes_no(self.hwnd, TITLE, question) {
            self.change(feel::reset_feel);
        }
    }

    fn add_running_app(&self) {
        let covered = self.store.snapshot().listed_apps().to_vec();
        if let Some(app) = self.choose_app(ID_ADD_RUNNING, &covered, false) {
            self.add_app(&app);
        }
    }

    fn add_app_with_own_settings(&self) {
        let config = self.store.snapshot();
        let mut covered = config.configurable_apps();
        covered.extend(config.listed_apps().iter().cloned());
        let Some(app) = self.choose_app(ID_ADD_PROFILE, &covered, true) else {
            return;
        };
        self.change(|config| {
            if config.app_filter == AppFilterMode::OnlyListed {
                process_filter::add_target(&mut config.target_exe_paths, &app);
            } else if !config.has_profile(&app) {
                config.set_profile(AppProfile::capture(&app, config));
            }
        });
        self.edited_app.replace(Some(app));
        self.refresh();
    }

    fn choose_app(&self, button_id: usize, covered: &[String], has_browse: bool) -> Option<String> {
        let names = process_filter::addable_names(&ui::running_app_paths(), covered);
        let browse_item = names.len() + 1;
        let mut button = RECT::default();
        let picked = unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return None;
            }
            if names.is_empty() {
                let text = win32::to_wide_null("No other open apps found");
                AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, text.as_ptr());
            }
            for (index, name) in names.iter().enumerate() {
                let text = win32::to_wide_null(&name.replace('&', "&&"));
                AppendMenuW(menu, MF_STRING, index + 1, text.as_ptr());
            }
            if has_browse {
                let text = win32::to_wide_null("Browse...");
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                AppendMenuW(menu, MF_STRING, browse_item, text.as_ptr());
            }
            ui::GetWindowRect(control(self.hwnd, button_id), &mut button);
            let picked = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | ui::TPM_RETURNCMD,
                button.left,
                button.bottom,
                0,
                self.hwnd,
                null_mut(),
            );
            DestroyMenu(menu);
            picked as usize
        };
        if has_browse && picked == browse_item {
            return ui::pick_exe(self.hwnd);
        }
        names.into_iter().nth(picked.checked_sub(1)?)
    }

    fn on_control_color(&self, msg: u32, hdc: ui::HDC) -> LRESULT {
        let theme = self.theme.borrow();
        let (color, brush) = if msg == ui::WM_CTLCOLORLISTBOX {
            (theme.field_color, &theme.field)
        } else {
            (theme.background_color, &theme.background)
        };
        unsafe {
            ui::SetTextColor(hdc, theme.text_color);
            ui::SetBkColor(hdc, color);
        }
        brush.raw() as LRESULT
    }

    fn on_custom_draw(&self, draw: &ui::NMCUSTOMDRAW) -> LRESULT {
        let theme = self.theme.borrow();
        if !theme.is_dark {
            return ui::CDRF_DODEFAULT;
        }
        let id = draw.hdr.id_from;
        if (ID_SLIDER_BASE..ID_SLIDER_BASE + FeelControl::ALL.len()).contains(&id) {
            return match (draw.draw_stage, draw.item_spec) {
                (ui::CDDS_PREPAINT, _) => ui::CDRF_NOTIFYITEMDRAW,
                (ui::CDDS_ITEMPREPAINT, ui::TBCD_CHANNEL) => {
                    unsafe {
                        ui::FillRect(draw.hdc, &draw.rc, theme.track.raw());
                    }
                    ui::CDRF_SKIPDEFAULT
                }
                _ => ui::CDRF_DODEFAULT,
            };
        }
        let Some(text) = button_label(id) else {
            return ui::CDRF_DODEFAULT;
        };
        if draw.draw_stage == ui::CDDS_PREPAINT {
            return ui::CDRF_NOTIFYPOSTPAINT;
        }
        if draw.draw_stage == ui::CDDS_POSTPAINT {
            self.draw_checkbox_text(text, draw, &theme);
        }
        ui::CDRF_DODEFAULT
    }

    fn draw_checkbox_text(&self, text: &str, draw: &ui::NMCUSTOMDRAW, theme: &Theme) {
        let text: Vec<u16> = text.encode_utf16().collect();
        let mut area = draw.rc;
        area.left += scale(CHECK_GLYPH_WIDTH, self.dpi.get());
        unsafe {
            ui::SetTextColor(draw.hdc, theme.text_color);
            ui::SetBkColor(draw.hdc, theme.background_color);
            ui::DrawTextW(
                draw.hdc,
                text.as_ptr(),
                text.len() as i32,
                &mut area,
                ui::DT_SINGLELINE | ui::DT_VCENTER | ui::DT_NOPREFIX,
            );
        }
    }

    fn erase_background(&self, hdc: ui::HDC) {
        let mut area = RECT::default();
        unsafe {
            ui::GetClientRect(self.hwnd, &mut area);
            ui::FillRect(hdc, &area, self.theme.borrow().background.raw());
        }
    }

    fn update_theme(&self) {
        let old_theme = self.theme.replace(Theme::current());
        self.apply_theme();
        drop(old_theme);
    }

    fn on_activate(&self, is_active: bool) {
        if is_active {
            self.refresh_startup();
        } else {
            let focused = unsafe { ui::GetFocus() };
            if !focused.is_null() {
                self.last_focus.set(focused);
            }
        }
    }

    fn bring_to_front(&self) {
        unsafe {
            if ui::IsIconic(self.hwnd) != 0 {
                ui::ShowWindow(self.hwnd, ui::SW_RESTORE);
            }
            SetForegroundWindow(self.hwnd);
        }
    }

    fn handle(&self, msg: u32, w_param: WPARAM, l_param: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_COMMAND => self.on_command(w_param & 0xFFFF, (w_param >> 16) as u32 & 0xFFFF),
            ui::WM_HSCROLL => self.on_slider(l_param as HWND),
            ui::WM_TIMER => self.save(),
            WM_REFRESH_CONTROLS => self.refresh(),
            WM_BRING_TO_FRONT => self.bring_to_front(),
            ui::WM_ACTIVATE => {
                self.on_activate(w_param & 0xFFFF != 0);
                return None;
            }
            ui::WM_SETFOCUS => unsafe {
                ui::SetFocus(self.last_focus.get());
            },
            ui::WM_NOTIFY => {
                let header = unsafe { &*(l_param as *const ui::NMHDR) };
                if header.code != ui::NM_CUSTOMDRAW {
                    return None;
                }
                let draw = unsafe { &*(l_param as *const ui::NMCUSTOMDRAW) };
                return Some(self.on_custom_draw(draw));
            }
            ui::WM_CTLCOLORSTATIC | ui::WM_CTLCOLORBTN | ui::WM_CTLCOLORLISTBOX => {
                return Some(self.on_control_color(msg, w_param as ui::HDC));
            }
            ui::WM_ERASEBKGND => {
                self.erase_background(w_param as ui::HDC);
                return Some(1);
            }
            ui::WM_SETTINGCHANGE => self.update_theme(),
            ui::WM_DPICHANGED => {
                let suggested = unsafe { *(l_param as *const RECT) };
                self.change_dpi((w_param & 0xFFFF) as i32, suggested);
            }
            ui::WM_CLOSE => unsafe {
                DestroyWindow(self.hwnd);
            },
            WM_DESTROY => {
                let _ = self.store.save_pending();
                unsafe {
                    SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                    PostQuitMessage(0);
                }
            }
            _ => return None,
        }
        Some(0)
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowState;
    state
        .as_ref()
        .and_then(|state| state.handle(msg, w_param, l_param))
        .unwrap_or_else(|| DefWindowProcW(hwnd, msg, w_param, l_param))
}

fn find_checkbox(id: usize) -> Option<&'static Checkbox> {
    CHECKBOXES.iter().find(|checkbox| checkbox.id == id)
}

fn button_label(id: usize) -> Option<&'static str> {
    let choice = FILTER_CHOICES.iter().find(|choice| choice.id == id);
    find_checkbox(id)
        .map(|checkbox| checkbox.text)
        .or(choice.map(|choice| choice.text))
}

fn describe_target(target: &str) -> String {
    let name = process_filter::file_name(target);
    let folder = target[..target.len() - name.len()].trim_end_matches(['\\', '/']);
    if folder.is_empty() {
        name.to_string()
    } else {
        format!("{name}  in  {folder}")
    }
}

fn control(parent: HWND, id: usize) -> HWND {
    unsafe { ui::GetDlgItem(parent, id as i32) }
}

fn send(hwnd: HWND, msg: u32, w_param: WPARAM, l_param: LPARAM) -> LRESULT {
    unsafe { ui::SendMessageW(hwnd, msg, w_param, l_param) }
}

fn scale(value: i32, dpi: i32) -> i32 {
    (value * dpi + ui::BASE_DPI / 2) / ui::BASE_DPI
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_targets_for_the_list() {
        assert_eq!(describe_target("Discord.exe"), "Discord.exe");
        assert_eq!(describe_target(r"C:\My Apps\a.exe"), r"a.exe  in  C:\My Apps");
        assert_eq!(describe_target("C:/Apps/a.exe"), "a.exe  in  C:/Apps");
    }
}
