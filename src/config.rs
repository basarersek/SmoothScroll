use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};

use crate::json::{self, JsonValue};
use crate::process_filter::same_target;

pub const MIN_TARGET_HZ: u32 = 30;
pub const MAX_TARGET_HZ: u32 = 500;
pub const FALLBACK_REFRESH_HZ: u32 = 60;

const MIN_FRICTION: f64 = 0.5;
const MAX_FRICTION: f64 = 50.0;
const MIN_STEP_MULTIPLIER: f64 = 0.1;
const MAX_STEP_MULTIPLIER: f64 = 20.0;
const MIN_ACCEL_WINDOW_MS: f64 = 0.0;
const MAX_ACCEL_WINDOW_MS: f64 = 2000.0;
const MIN_ACCEL_MAX_MULTIPLIER: f64 = 1.0;
const MAX_ACCEL_MAX_MULTIPLIER: f64 = 20.0;
const MIN_ACCEL_EXPONENT: f64 = 0.1;
const MAX_ACCEL_EXPONENT: f64 = 10.0;
const MIN_ACCEL_RAW_DELTA: i32 = 1;
const MAX_ACCEL_RAW_DELTA: i32 = 1200;
const MIN_MAX_VELOCITY: f64 = 100.0;
const MAX_MAX_VELOCITY: f64 = 200_000.0;
const MIN_STOP_VELOCITY: f64 = 0.1;
const MAX_STOP_VELOCITY: f64 = 1000.0;
const MIN_POLL_MS: u64 = 50;
const MAX_POLL_MS: u64 = 60_000;
const MIN_ATTACK_MS: f64 = 0.0;
const MAX_ATTACK_MS: f64 = 150.0;
const MIN_ATTACK_INSTANT_RATIO: f64 = 0.0;
const MAX_ATTACK_INSTANT_RATIO: f64 = 1.0;
pub const MIN_VBLANK_PHASE_RATIO: f64 = 0.0;
pub const MAX_VBLANK_PHASE_RATIO: f64 = 0.88;
const DEFAULT_VBLANK_PHASE_RATIO: f64 = 0.75;
const CONFIG_FILE_NAME: &str = "config.json";
const TEMP_FILE_EXTENSION: &str = "json.tmp";
const DEFAULT_TARGET_EXES: [&str; 4] = ["chrome.exe", "msedge.exe", "brave.exe", "firefox.exe"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppFilterMode {
    OnlyListed,
    AllExceptListed,
}

impl AppFilterMode {
    const ALL: [Self; 2] = [Self::OnlyListed, Self::AllExceptListed];

    fn key(self) -> &'static str {
        match self {
            Self::OnlyListed => "only_listed",
            Self::AllExceptListed => "all_except_listed",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.key() == key)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppProfile {
    pub app: String,
    friction: f64,
    step_multiplier: f64,
    horizontal_step_multiplier: f64,
    accel_max_multiplier: f64,
    attack_ms: f64,
    shift_horizontal_enabled: bool,
    invert_vertical: bool,
    invert_horizontal: bool,
}

impl AppProfile {
    pub fn capture(app: &str, settings: &ScrollConfig) -> Self {
        Self {
            app: app.trim().to_string(),
            friction: settings.friction,
            step_multiplier: settings.step_multiplier,
            horizontal_step_multiplier: settings.horizontal_step_multiplier,
            accel_max_multiplier: settings.accel_max_multiplier,
            attack_ms: settings.attack_ms,
            shift_horizontal_enabled: settings.shift_horizontal_enabled,
            invert_vertical: settings.invert_vertical,
            invert_horizontal: settings.invert_horizontal,
        }
    }

    pub fn resolve(&self, shared: &ScrollConfig) -> ScrollConfig {
        ScrollConfig {
            friction: self.friction,
            step_multiplier: self.step_multiplier,
            horizontal_step_multiplier: self.horizontal_step_multiplier,
            accel_max_multiplier: self.accel_max_multiplier,
            attack_ms: self.attack_ms,
            shift_horizontal_enabled: self.shift_horizontal_enabled,
            invert_vertical: self.invert_vertical,
            invert_horizontal: self.invert_horizontal,
            app_profiles: Vec::new(),
            ..shared.clone()
        }
    }

    fn to_json(&self) -> JsonValue {
        let field = |name: &str, value| (name.to_string(), value);
        JsonValue::Object(vec![
            field("app", JsonValue::String(self.app.clone())),
            field("friction", JsonValue::Float(self.friction)),
            field("step_multiplier", JsonValue::Float(self.step_multiplier)),
            field(
                "horizontal_step_multiplier",
                JsonValue::Float(self.horizontal_step_multiplier),
            ),
            field("accel_max_multiplier", JsonValue::Float(self.accel_max_multiplier)),
            field("attack_ms", JsonValue::Float(self.attack_ms)),
            field("shift_horizontal_enabled", JsonValue::Bool(self.shift_horizontal_enabled)),
            field("invert_vertical", JsonValue::Bool(self.invert_vertical)),
            field("invert_horizontal", JsonValue::Bool(self.invert_horizontal)),
        ])
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScrollConfig {
    pub enabled: bool,
    pub target_hz: u32,
    pub friction: f64,
    pub step_multiplier: f64,
    pub horizontal_step_multiplier: f64,
    pub accel_window_ms: f64,
    pub accel_max_multiplier: f64,
    pub accel_exponent: f64,
    pub accel_min_raw_delta: i32,
    pub max_velocity: f64,
    pub stop_velocity: f64,
    pub attack_ms: f64,
    pub attack_instant_ratio: f64,
    pub shift_horizontal_enabled: bool,
    pub invert_vertical: bool,
    pub invert_horizontal: bool,
    pub invert_shift_horizontal: bool,
    pub cancel_on_click: bool,
    pub vsync_lock: bool,
    pub vblank_phase_ratio: f64,
    pub normalize_wheel_lines: bool,
    pub config_poll_ms: u64,
    pub app_filter: AppFilterMode,
    pub target_exe_paths: Vec<String>,
    pub excluded_exe_paths: Vec<String>,
    pub app_profiles: Vec<AppProfile>,
    pub auto_update: bool,
}

impl Default for ScrollConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            target_hz: 0,
            friction: 7.2,
            step_multiplier: 1.25,
            horizontal_step_multiplier: 1.15,
            accel_window_ms: 115.0,
            accel_max_multiplier: 2.0,
            accel_exponent: 1.6,
            accel_min_raw_delta: 60,
            max_velocity: 4000.0,
            stop_velocity: 23.0,
            attack_ms: 20.0,
            attack_instant_ratio: 0.35,
            shift_horizontal_enabled: true,
            invert_vertical: false,
            invert_horizontal: false,
            invert_shift_horizontal: false,
            cancel_on_click: true,
            vsync_lock: true,
            vblank_phase_ratio: DEFAULT_VBLANK_PHASE_RATIO,
            normalize_wheel_lines: true,
            config_poll_ms: 500,
            app_filter: AppFilterMode::OnlyListed,
            target_exe_paths: DEFAULT_TARGET_EXES.map(String::from).to_vec(),
            excluded_exe_paths: Vec::new(),
            app_profiles: Vec::new(),
            auto_update: true,
        }
    }
}

impl ScrollConfig {
    pub fn validated(mut self) -> Self {
        let defaults = Self::default();

        if self.target_hz != 0 {
            self.target_hz = self.target_hz.clamp(MIN_TARGET_HZ, MAX_TARGET_HZ);
        }

        self.friction = sanitize_f64(self.friction, defaults.friction, MIN_FRICTION, MAX_FRICTION);
        self.step_multiplier = sanitize_f64(
            self.step_multiplier,
            defaults.step_multiplier,
            MIN_STEP_MULTIPLIER,
            MAX_STEP_MULTIPLIER,
        );
        self.horizontal_step_multiplier = sanitize_f64(
            self.horizontal_step_multiplier,
            defaults.horizontal_step_multiplier,
            MIN_STEP_MULTIPLIER,
            MAX_STEP_MULTIPLIER,
        );
        self.accel_window_ms = sanitize_f64(
            self.accel_window_ms,
            defaults.accel_window_ms,
            MIN_ACCEL_WINDOW_MS,
            MAX_ACCEL_WINDOW_MS,
        );
        self.accel_max_multiplier = sanitize_f64(
            self.accel_max_multiplier,
            defaults.accel_max_multiplier,
            MIN_ACCEL_MAX_MULTIPLIER,
            MAX_ACCEL_MAX_MULTIPLIER,
        );
        self.accel_exponent = sanitize_f64(
            self.accel_exponent,
            defaults.accel_exponent,
            MIN_ACCEL_EXPONENT,
            MAX_ACCEL_EXPONENT,
        );
        self.accel_min_raw_delta = self
            .accel_min_raw_delta
            .clamp(MIN_ACCEL_RAW_DELTA, MAX_ACCEL_RAW_DELTA);
        self.max_velocity = sanitize_f64(
            self.max_velocity,
            defaults.max_velocity,
            MIN_MAX_VELOCITY,
            MAX_MAX_VELOCITY,
        );
        self.stop_velocity = sanitize_f64(
            self.stop_velocity,
            defaults.stop_velocity,
            MIN_STOP_VELOCITY,
            MAX_STOP_VELOCITY,
        );
        if self.stop_velocity > self.max_velocity {
            self.stop_velocity = self.max_velocity;
        }
        self.attack_ms = sanitize_f64(
            self.attack_ms,
            defaults.attack_ms,
            MIN_ATTACK_MS,
            MAX_ATTACK_MS,
        );
        self.attack_instant_ratio = sanitize_f64(
            self.attack_instant_ratio,
            defaults.attack_instant_ratio,
            MIN_ATTACK_INSTANT_RATIO,
            MAX_ATTACK_INSTANT_RATIO,
        );
        self.vblank_phase_ratio = sanitize_f64(
            self.vblank_phase_ratio,
            defaults.vblank_phase_ratio,
            MIN_VBLANK_PHASE_RATIO,
            MAX_VBLANK_PHASE_RATIO,
        );
        self.config_poll_ms = self.config_poll_ms.clamp(MIN_POLL_MS, MAX_POLL_MS);
        for apps in [&mut self.target_exe_paths, &mut self.excluded_exe_paths] {
            apps.retain(|path| !path.trim().is_empty());
        }
        let mut profiles = std::mem::take(&mut self.app_profiles);
        profiles.retain(|profile| !profile.app.trim().is_empty());
        self.app_profiles = profiles
            .into_iter()
            .map(|profile| AppProfile::capture(&profile.app, &profile.resolve(&self).validated()))
            .collect();

        self
    }

    fn read_app_fields(&mut self, node: &JsonValue) {
        let cfg = self;
        if let Some(v) = node.get("friction").and_then(JsonValue::as_f64) {
            cfg.friction = v;
        }
        if let Some(v) = node.get("step_multiplier").and_then(JsonValue::as_f64) {
            cfg.step_multiplier = v;
        }
        if let Some(v) = node
            .get("horizontal_step_multiplier")
            .and_then(JsonValue::as_f64)
        {
            cfg.horizontal_step_multiplier = v;
        }
        if let Some(v) = node
            .get("accel_max_multiplier")
            .and_then(JsonValue::as_f64)
        {
            cfg.accel_max_multiplier = v;
        }
        if let Some(v) = node.get("attack_ms").and_then(JsonValue::as_f64) {
            cfg.attack_ms = v;
        }
        if let Some(v) = node
            .get("shift_horizontal_enabled")
            .and_then(JsonValue::as_bool)
        {
            cfg.shift_horizontal_enabled = v;
        }
        if let Some(v) = node.get("invert_vertical").and_then(JsonValue::as_bool) {
            cfg.invert_vertical = v;
        }
        if let Some(v) = node.get("invert_horizontal").and_then(JsonValue::as_bool) {
            cfg.invert_horizontal = v;
        }
    }

    pub fn settings_for(&self, app: Option<&str>) -> Self {
        app.and_then(|app| self.app_profiles.iter().find(|profile| same_target(&profile.app, app)))
            .map_or_else(|| self.clone(), |profile| profile.resolve(self))
    }

    pub fn update_settings_for(&mut self, app: Option<&str>, change: impl FnOnce(&mut Self)) {
        let Some(app) = app else {
            change(self);
            return;
        };
        let current = self.settings_for(Some(app));
        let mut next = current.clone();
        change(&mut next);
        if next != current {
            self.set_profile(AppProfile::capture(app, &next));
        }
    }

    pub fn set_profile(&mut self, profile: AppProfile) {
        self.remove_profile(&profile.app);
        self.app_profiles.push(profile);
    }

    pub fn remove_profile(&mut self, app: &str) {
        self.app_profiles
            .retain(|profile| !same_target(&profile.app, app));
    }

    pub fn has_profile(&self, app: &str) -> bool {
        self.app_profiles
            .iter()
            .any(|profile| same_target(&profile.app, app))
    }

    pub fn configurable_apps(&self) -> Vec<String> {
        match self.app_filter {
            AppFilterMode::OnlyListed => self.target_exe_paths.clone(),
            AppFilterMode::AllExceptListed => {
                self.app_profiles.iter().map(|profile| profile.app.clone()).collect()
            }
        }
    }

    pub fn listed_apps(&self) -> &[String] {
        match self.app_filter {
            AppFilterMode::OnlyListed => &self.target_exe_paths,
            AppFilterMode::AllExceptListed => &self.excluded_exe_paths,
        }
    }

    pub fn listed_apps_mut(&mut self) -> &mut Vec<String> {
        match self.app_filter {
            AppFilterMode::OnlyListed => &mut self.target_exe_paths,
            AppFilterMode::AllExceptListed => &mut self.excluded_exe_paths,
        }
    }

    pub fn from_json_str(text: &str) -> Result<Self, String> {
        let root = json::parse(text).map_err(|e| e.to_string())?;
        if root.as_object().is_none() {
            return Err("Root JSON value must be an object".to_string());
        }

        let mut cfg = Self::default();

        cfg.read_app_fields(&root);
        if let Some(v) = root.get("enabled").and_then(JsonValue::as_bool) {
            cfg.enabled = v;
        }
        if let Some(v) = root.get("target_hz").and_then(JsonValue::as_u64) {
            cfg.target_hz = u32::try_from(v).unwrap_or(MAX_TARGET_HZ);
        }
        if let Some(v) = root.get("accel_window_ms").and_then(JsonValue::as_f64) {
            cfg.accel_window_ms = v;
        }
        if let Some(v) = root.get("accel_exponent").and_then(JsonValue::as_f64) {
            cfg.accel_exponent = v;
        }
        if let Some(v) = root.get("accel_min_raw_delta").and_then(JsonValue::as_i64) {
            cfg.accel_min_raw_delta = i32::try_from(v).unwrap_or(MAX_ACCEL_RAW_DELTA);
        }
        if let Some(v) = root.get("max_velocity").and_then(JsonValue::as_f64) {
            cfg.max_velocity = v;
        }
        if let Some(v) = root.get("stop_velocity").and_then(JsonValue::as_f64) {
            cfg.stop_velocity = v;
        }
        if let Some(v) = root
            .get("attack_instant_ratio")
            .and_then(JsonValue::as_f64)
        {
            cfg.attack_instant_ratio = v;
        }
        if let Some(v) = root
            .get("invert_shift_horizontal")
            .and_then(JsonValue::as_bool)
        {
            cfg.invert_shift_horizontal = v;
        }
        if let Some(v) = root.get("cancel_on_click").and_then(JsonValue::as_bool) {
            cfg.cancel_on_click = v;
        }
        if let Some(v) = root.get("vsync_lock").and_then(JsonValue::as_bool) {
            cfg.vsync_lock = v;
        }
        if let Some(v) = root
            .get("vblank_phase_ratio")
            .and_then(JsonValue::as_f64)
        {
            cfg.vblank_phase_ratio = v;
        }
        if let Some(v) = root
            .get("normalize_wheel_lines")
            .and_then(JsonValue::as_bool)
        {
            cfg.normalize_wheel_lines = v;
        }
        if let Some(v) = root.get("config_poll_ms").and_then(JsonValue::as_u64) {
            cfg.config_poll_ms = v;
        }
        if let Some(mode) = root
            .get("app_filter")
            .and_then(JsonValue::as_str)
            .and_then(AppFilterMode::from_key)
        {
            cfg.app_filter = mode;
        }
        if let Some(paths) = read_strings(&root, "target_exe_paths") {
            cfg.target_exe_paths = paths;
        }
        if let Some(paths) = read_strings(&root, "excluded_exe_paths") {
            cfg.excluded_exe_paths = paths;
        }

        if let Some(v) = root.get("auto_update").and_then(JsonValue::as_bool) {
            cfg.auto_update = v;
        }
        if let Some(items) = root.get("app_profiles").and_then(JsonValue::as_array) {
            cfg.app_profiles = items
                .iter()
                .filter_map(|item| {
                    let app = item.get("app")?.as_str()?;
                    let mut settings = cfg.clone();
                    settings.read_app_fields(item);
                    Some(AppProfile::capture(app, &settings))
                })
                .collect();
        }

        Ok(cfg.validated())
    }

    pub fn to_json_string(&self) -> String {
        let obj = JsonValue::Object(vec![
            ("enabled".to_string(), JsonValue::Bool(self.enabled)),
            (
                "target_hz".to_string(),
                JsonValue::Integer(self.target_hz as i64),
            ),
            ("friction".to_string(), JsonValue::Float(self.friction)),
            (
                "step_multiplier".to_string(),
                JsonValue::Float(self.step_multiplier),
            ),
            (
                "horizontal_step_multiplier".to_string(),
                JsonValue::Float(self.horizontal_step_multiplier),
            ),
            (
                "accel_window_ms".to_string(),
                JsonValue::Float(self.accel_window_ms),
            ),
            (
                "accel_max_multiplier".to_string(),
                JsonValue::Float(self.accel_max_multiplier),
            ),
            (
                "accel_exponent".to_string(),
                JsonValue::Float(self.accel_exponent),
            ),
            (
                "accel_min_raw_delta".to_string(),
                JsonValue::Integer(self.accel_min_raw_delta as i64),
            ),
            (
                "max_velocity".to_string(),
                JsonValue::Float(self.max_velocity),
            ),
            (
                "stop_velocity".to_string(),
                JsonValue::Float(self.stop_velocity),
            ),
            (
                "attack_ms".to_string(),
                JsonValue::Float(self.attack_ms),
            ),
            (
                "attack_instant_ratio".to_string(),
                JsonValue::Float(self.attack_instant_ratio),
            ),
            (
                "shift_horizontal_enabled".to_string(),
                JsonValue::Bool(self.shift_horizontal_enabled),
            ),
            (
                "invert_vertical".to_string(),
                JsonValue::Bool(self.invert_vertical),
            ),
            (
                "invert_horizontal".to_string(),
                JsonValue::Bool(self.invert_horizontal),
            ),
            (
                "invert_shift_horizontal".to_string(),
                JsonValue::Bool(self.invert_shift_horizontal),
            ),
            (
                "cancel_on_click".to_string(),
                JsonValue::Bool(self.cancel_on_click),
            ),
            ("vsync_lock".to_string(), JsonValue::Bool(self.vsync_lock)),
            (
                "vblank_phase_ratio".to_string(),
                JsonValue::Float(self.vblank_phase_ratio),
            ),
            (
                "normalize_wheel_lines".to_string(),
                JsonValue::Bool(self.normalize_wheel_lines),
            ),
            (
                "config_poll_ms".to_string(),
                JsonValue::Integer(self.config_poll_ms as i64),
            ),
            (
                "app_filter".to_string(),
                JsonValue::String(self.app_filter.key().to_string()),
            ),
            (
                "target_exe_paths".to_string(),
                strings_to_json(&self.target_exe_paths),
            ),
            (
                "excluded_exe_paths".to_string(),
                strings_to_json(&self.excluded_exe_paths),
            ),
            (
                "app_profiles".to_string(),
                JsonValue::Array(self.app_profiles.iter().map(AppProfile::to_json).collect()),
            ),
            (
                "auto_update".to_string(),
                JsonValue::Bool(self.auto_update),
            ),
        ]);

        let mut text = obj.to_pretty_string();
        text.push('\n');
        text
    }

    pub fn resolve_hz(&self, detected_hz: u32) -> u32 {
        if self.target_hz == 0 {
            detected_hz.clamp(MIN_TARGET_HZ, MAX_TARGET_HZ)
        } else {
            self.target_hz.clamp(MIN_TARGET_HZ, MAX_TARGET_HZ)
        }
    }
}

fn read_strings(root: &JsonValue, key: &str) -> Option<Vec<String>> {
    let items = root.get(key)?.as_array()?;
    Some(
        items
            .iter()
            .filter_map(JsonValue::as_str)
            .map(String::from)
            .collect(),
    )
}

fn strings_to_json(items: &[String]) -> JsonValue {
    JsonValue::Array(items.iter().cloned().map(JsonValue::String).collect())
}

fn sanitize_f64(value: f64, fallback: f64, min: f64, max: f64) -> f64 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback.clamp(min, max)
    }
}

pub fn default_config_path() -> PathBuf {
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(parent) = exe_path.parent() {
            return parent.join(CONFIG_FILE_NAME);
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        return cwd.join(CONFIG_FILE_NAME);
    }
    PathBuf::from(CONFIG_FILE_NAME)
}

pub fn load_or_create(path: &Path) -> ScrollConfig {
    if !path.exists() {
        let cfg = ScrollConfig::default();
        let _ = save(path, &cfg);
        return cfg;
    }
    load_existing(path).unwrap_or_default()
}

pub fn load_existing(path: &Path) -> Option<ScrollConfig> {
    let contents = fs::read_to_string(path).ok()?;
    ScrollConfig::from_json_str(&contents).ok()
}

pub fn save(path: &Path, config: &ScrollConfig) -> io::Result<()> {
    let validated = config.clone().validated();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let temp_path = path.with_extension(TEMP_FILE_EXTENSION);
    fs::write(&temp_path, validated.to_json_string())?;
    fs::rename(&temp_path, path).inspect_err(|_| {
        let _ = fs::remove_file(&temp_path);
    })
}

pub struct ConfigWatcher {
    stop_flag: Arc<AtomicBool>,
    wake_pair: Arc<(Mutex<()>, Condvar)>,
    handle: Option<JoinHandle<()>>,
}

impl ConfigWatcher {
    pub fn spawn<F>(path: PathBuf, initial_poll_ms: u64, on_change: F) -> Self
    where
        F: Fn() -> u64 + Send + 'static,
    {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let wake_pair = Arc::new((Mutex::new(()), Condvar::new()));

        let thread_stop = Arc::clone(&stop_flag);
        let thread_wake = Arc::clone(&wake_pair);

        let handle = thread::spawn(move || {
            let mut last_mtime = read_mtime(&path);
            let mut poll_ms = initial_poll_ms.clamp(MIN_POLL_MS, MAX_POLL_MS);

            while !thread_stop.load(Ordering::Acquire) {
                let (lock, cv) = &*thread_wake;
                let guard = match lock.lock() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                let _ = cv.wait_timeout(guard, Duration::from_millis(poll_ms));

                if thread_stop.load(Ordering::Acquire) {
                    break;
                }

                let current_mtime = read_mtime(&path);
                if current_mtime.is_some() && current_mtime != last_mtime {
                    last_mtime = current_mtime;
                    poll_ms = on_change().clamp(MIN_POLL_MS, MAX_POLL_MS);
                }
            }
        });

        Self {
            stop_flag,
            wake_pair,
            handle: Some(handle),
        }
    }
}

impl Drop for ConfigWatcher {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        let (_, cv) = &*self.wake_pair;
        cv.notify_all();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn read_mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_config_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("smooth_scroll_test_{name}_{nanos}.json"))
    }

    #[test]
    fn defaults_and_round_trip_match() {
        let defaults = ScrollConfig::default();
        let encoded = defaults.to_json_string();
        let decoded = ScrollConfig::from_json_str(&encoded).expect("should parse serialized config");
        assert_eq!(defaults, decoded);
    }

    #[test]
    fn validates_and_clamps_out_of_range_values() {
        let raw = r#"{
            "enabled": false,
            "target_hz": 1200,
            "friction": -5.0,
            "step_multiplier": 99.0,
            "accel_max_multiplier": 0.2,
            "accel_min_raw_delta": 0,
            "max_velocity": 50.0,
            "stop_velocity": 9999.0,
            "config_poll_ms": 1,
            "target_exe_paths": ["", "   ", "C:\\Apps\\Helium\\chrome.exe"]
        }"#;
        let cfg = ScrollConfig::from_json_str(raw).expect("should parse");
        assert!(!cfg.enabled);
        assert_eq!(cfg.target_hz, MAX_TARGET_HZ);
        assert_eq!(cfg.friction, MIN_FRICTION);
        assert_eq!(cfg.step_multiplier, MAX_STEP_MULTIPLIER);
        assert_eq!(cfg.accel_max_multiplier, MIN_ACCEL_MAX_MULTIPLIER);
        assert_eq!(cfg.accel_min_raw_delta, MIN_ACCEL_RAW_DELTA);
        assert_eq!(cfg.max_velocity, MIN_MAX_VELOCITY);
        assert_eq!(cfg.stop_velocity, MIN_MAX_VELOCITY);
        assert_eq!(cfg.config_poll_ms, MIN_POLL_MS);
        assert_eq!(cfg.target_exe_paths, vec!["C:\\Apps\\Helium\\chrome.exe"]);
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let cfg = ScrollConfig::from_json_str("{}").expect("empty object valid");
        assert_eq!(cfg, ScrollConfig::default());
        assert_eq!(cfg.attack_ms, 20.0);
        assert_eq!(cfg.attack_instant_ratio, 0.35);
        assert!(cfg.vsync_lock);
        assert_eq!(cfg.vblank_phase_ratio, DEFAULT_VBLANK_PHASE_RATIO);
        assert!(cfg.normalize_wheel_lines);
    }

    #[test]
    fn parses_and_clamps_attack_envelope_fields() {
        let low = ScrollConfig::from_json_str(
            r#"{"attack_ms": -10.0, "attack_instant_ratio": -0.5}"#,
        )
        .expect("should parse");
        assert_eq!(low.attack_ms, MIN_ATTACK_MS);
        assert_eq!(low.attack_instant_ratio, MIN_ATTACK_INSTANT_RATIO);

        let high = ScrollConfig::from_json_str(
            r#"{"attack_ms": 500.0, "attack_instant_ratio": 2.5}"#,
        )
        .expect("should parse");
        assert_eq!(high.attack_ms, MAX_ATTACK_MS);
        assert_eq!(high.attack_instant_ratio, MAX_ATTACK_INSTANT_RATIO);

        let custom = ScrollConfig::from_json_str(
            r#"{"attack_ms": 35.5, "attack_instant_ratio": 0.4}"#,
        )
        .expect("should parse");
        assert_eq!(custom.attack_ms, 35.5);
        assert_eq!(custom.attack_instant_ratio, 0.4);
        let round_trip = ScrollConfig::from_json_str(&custom.to_json_string())
            .expect("round trip should parse");
        assert_eq!(round_trip.attack_ms, 35.5);
        assert_eq!(round_trip.attack_instant_ratio, 0.4);

        let mut non_finite = ScrollConfig::default();
        non_finite.attack_ms = f64::NAN;
        non_finite.attack_instant_ratio = f64::INFINITY;
        let validated = non_finite.validated();
        assert_eq!(validated.attack_ms, 20.0);
        assert_eq!(validated.attack_instant_ratio, 0.35);
    }

    #[test]
    fn parses_and_clamps_vblank_phase_ratio() {
        let low = ScrollConfig::from_json_str(r#"{"vblank_phase_ratio": -0.5}"#)
            .expect("should parse");
        assert_eq!(low.vblank_phase_ratio, MIN_VBLANK_PHASE_RATIO);

        let high = ScrollConfig::from_json_str(r#"{"vblank_phase_ratio": 1.5}"#)
            .expect("should parse");
        assert_eq!(high.vblank_phase_ratio, MAX_VBLANK_PHASE_RATIO);

        let custom = ScrollConfig::from_json_str(r#"{"vblank_phase_ratio": 0.85}"#)
            .expect("should parse");
        assert_eq!(custom.vblank_phase_ratio, 0.85);
        let round_trip = ScrollConfig::from_json_str(&custom.to_json_string())
            .expect("round trip should parse");
        assert_eq!(round_trip.vblank_phase_ratio, 0.85);

        let mut non_finite = ScrollConfig::default();
        non_finite.vblank_phase_ratio = f64::NAN;
        assert_eq!(non_finite.validated().vblank_phase_ratio, DEFAULT_VBLANK_PHASE_RATIO);
    }

    #[test]
    fn parses_vsync_and_wheel_normalization_flags() {
        let raw = r#"{
            "vsync_lock": false,
            "normalize_wheel_lines": false
        }"#;
        let cfg = ScrollConfig::from_json_str(raw).expect("should parse");
        assert!(!cfg.vsync_lock);
        assert!(!cfg.normalize_wheel_lines);
        let round_trip =
            ScrollConfig::from_json_str(&cfg.to_json_string()).expect("round trip should parse");
        assert_eq!(cfg, round_trip);
    }

    #[test]
    fn old_settings_keep_filtering_by_their_list() {
        let cfg = ScrollConfig::from_json_str(r#"{"target_exe_paths": ["a.exe"]}"#)
            .expect("should parse");
        assert_eq!(cfg.app_filter, AppFilterMode::OnlyListed);
        assert_eq!(cfg.listed_apps(), ["a.exe"]);
    }

    #[test]
    fn each_filter_mode_keeps_its_own_list() {
        let mut cfg = ScrollConfig::default();
        let targets = cfg.target_exe_paths.clone();
        cfg.app_filter = AppFilterMode::AllExceptListed;
        assert!(cfg.listed_apps().is_empty());
        cfg.listed_apps_mut().push("game.exe".to_string());

        let mut loaded =
            ScrollConfig::from_json_str(&cfg.to_json_string()).expect("round trip should parse");
        assert_eq!(loaded, cfg);
        assert_eq!(loaded.listed_apps(), ["game.exe"]);
        loaded.app_filter = AppFilterMode::OnlyListed;
        assert_eq!(loaded.listed_apps(), targets);
    }

    #[test]
    fn app_settings_follow_shared_until_changed() {
        let mut cfg = ScrollConfig::default();
        cfg.update_settings_for(Some("Discord.exe"), |_| {});
        assert!(!cfg.has_profile("Discord.exe"));
        cfg.update_settings_for(Some("Discord.exe"), |settings| settings.friction = 3.0);
        cfg.update_settings_for(None, |settings| settings.friction = 9.0);
        cfg.max_velocity = 9000.0;

        let discord = cfg.settings_for(Some("discord.EXE"));
        assert_eq!((discord.friction, discord.max_velocity), (3.0, 9000.0));
        assert_eq!(cfg.settings_for(Some("Slack.exe")).friction, 9.0);
        cfg.remove_profile("DISCORD.exe");
        assert_eq!(cfg.settings_for(Some("Discord.exe")).friction, 9.0);
    }

    #[test]
    fn app_profiles_survive_saving_and_are_clamped() {
        let mut cfg = ScrollConfig::default();
        cfg.auto_update = false;
        cfg.update_settings_for(Some("a.exe"), |settings| settings.invert_vertical = true);
        let loaded = ScrollConfig::from_json_str(&cfg.to_json_string()).expect("round trip");
        assert_eq!(loaded, cfg);

        let partial = ScrollConfig::from_json_str(
            r#"{"friction": 5.0, "app_profiles": [
                {"app": "b.exe", "attack_ms": 9999.0}, {"app": " "}, {"friction": 1.0}, 7]}"#,
        )
        .expect("should parse");
        assert_eq!(partial.app_profiles.len(), 1);
        let settings = partial.settings_for(Some("b.exe"));
        assert_eq!((settings.friction, settings.attack_ms), (5.0, MAX_ATTACK_MS));
    }

    #[test]
    fn unknown_filter_mode_falls_back_to_the_list() {
        let cfg = ScrollConfig::from_json_str(r#"{"app_filter": "surprise"}"#).expect("parses");
        assert_eq!(cfg.app_filter, AppFilterMode::OnlyListed);
    }

    #[test]
    fn resolves_hz_with_clamping() {
        let mut cfg = ScrollConfig::default();
        assert_eq!(cfg.resolve_hz(165), 165);
        assert_eq!(cfg.resolve_hz(10), MIN_TARGET_HZ);
        assert_eq!(cfg.resolve_hz(999), MAX_TARGET_HZ);

        cfg.target_hz = 120;
        assert_eq!(cfg.resolve_hz(165), 120);
    }

    #[test]
    fn load_or_create_creates_file_and_survives_malformed_json() {
        let path = temp_config_path("create");
        let _ = fs::remove_file(&path);

        let created = load_or_create(&path);
        assert_eq!(created, ScrollConfig::default());
        assert!(path.exists());

        fs::write(&path, "{not valid json").expect("write broken json");
        let fallback = load_or_create(&path);
        assert_eq!(fallback, ScrollConfig::default());

        save(&path, &ScrollConfig::default()).expect("save succeeds");
        assert!(!path.with_extension(TEMP_FILE_EXTENSION).exists());
        let reloaded = load_existing(&path).expect("reloaded succeeds");
        assert_eq!(reloaded, ScrollConfig::default());

        let _ = fs::remove_file(&path);
    }
}
