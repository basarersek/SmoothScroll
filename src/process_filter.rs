use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::config::{AppFilterMode, ScrollConfig};
use crate::traits::{TargetApp, TargetWindowMatcher};
use crate::win32;

const MAX_PID_CACHE_ENTRIES: usize = 64;
const PID_CACHE_TTL_SECS: u64 = 30;

#[derive(Debug, Clone, PartialEq, Eq)]
struct NormalizedTarget {
    full_path: String,
    is_filename_only: bool,
}

struct MatcherState {
    mode: AppFilterMode,
    targets: Vec<NormalizedTarget>,
    profiles: Vec<NormalizedTarget>,
    cache: HashMap<u32, (Option<TargetApp>, Instant)>,
}

impl MatcherState {
    fn from_config(config: &ScrollConfig) -> Self {
        Self {
            mode: config.app_filter,
            targets: compile_targets(config.listed_apps().iter()),
            profiles: compile_targets(config.app_profiles.iter().map(|profile| &profile.app)),
            cache: HashMap::new(),
        }
    }

    fn classify(&self, exe_path: &str) -> Option<TargetApp> {
        let is_listed = find_target(exe_path, &self.targets).is_some();
        let is_smoothed = is_listed == (self.mode == AppFilterMode::OnlyListed);
        is_smoothed.then(|| TargetApp {
            profile: find_target(exe_path, &self.profiles),
        })
    }
}

pub struct ProcessTargetMatcher {
    state: Mutex<MatcherState>,
}

impl ProcessTargetMatcher {
    pub fn new(config: &ScrollConfig) -> Self {
        Self {
            state: Mutex::new(MatcherState::from_config(config)),
        }
    }

    pub fn update_filter(&self, config: &ScrollConfig) {
        let next = MatcherState::from_config(config);
        let mut guard = match self.state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = next;
    }

    #[cfg(test)]
    pub fn is_pid_matched_with<F>(&self, pid: u32, query_exe: F) -> bool
    where
        F: FnOnce(u32) -> Option<String>,
    {
        self.classify_pid_at(pid, Instant::now(), query_exe).is_some()
    }

    fn classify_pid_at<F>(&self, pid: u32, now: Instant, query_exe: F) -> Option<TargetApp>
    where
        F: FnOnce(u32) -> Option<String>,
    {
        if pid == 0 {
            return None;
        }

        let ttl = Duration::from_secs(PID_CACHE_TTL_SECS);
        {
            let guard = match self.state.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if guard.mode == AppFilterMode::OnlyListed && guard.targets.is_empty() {
                return None;
            }
            if let Some(&(cached, cached_at)) = guard.cache.get(&pid) {
                if now.saturating_duration_since(cached_at) < ttl {
                    return cached;
                }
            }
        }

        let resolved_path = query_exe(pid);

        let mut guard = match self.state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };

        if let Some(&(cached, cached_at)) = guard.cache.get(&pid) {
            if now.saturating_duration_since(cached_at) < ttl {
                return cached;
            }
        }

        let matched = resolved_path
            .as_deref()
            .and_then(|path| guard.classify(path));

        if guard.cache.len() >= MAX_PID_CACHE_ENTRIES {
            guard.cache.clear();
        }
        guard.cache.insert(pid, (matched, now));
        matched
    }

    #[cfg(test)]
    fn cache_len(&self) -> usize {
        let guard = match self.state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.cache.len()
    }
}

impl TargetWindowMatcher for ProcessTargetMatcher {
    fn target_at_point(&self, x: i32, y: i32) -> Option<TargetApp> {
        let pid = win32::window_pid_at_point(x, y)?;
        self.classify_pid_at(pid, Instant::now(), scrollable_process_path)
    }

    fn target_at_cursor(&self) -> Option<TargetApp> {
        let point = win32::get_cursor_pos()?;
        self.target_at_point(point.x, point.y)
    }

    fn invalidate_cache(&self) {
        let mut guard = match self.state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.cache.clear();
    }
}

fn scrollable_process_path(pid: u32) -> Option<String> {
    if pid == std::process::id() || !win32::accepts_injected_input(pid) {
        return None;
    }
    win32::query_process_image_path(pid)
}

pub fn normalize_windows_path(raw: &str) -> String {
    raw.trim().replace('/', "\\").to_ascii_lowercase()
}

pub fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

pub fn same_target(a: &str, b: &str) -> bool {
    normalize_windows_path(a) == normalize_windows_path(b)
}

pub fn add_target(targets: &mut Vec<String>, target: &str) {
    if !targets.iter().any(|known| same_target(known, target)) {
        targets.push(target.trim().to_string());
    }
}

pub fn addable_names(running_paths: &[String], targets: &[String]) -> Vec<String> {
    let compiled = compile_targets(targets.iter());
    let mut names: Vec<String> = running_paths
        .iter()
        .filter(|path| find_target(path, &compiled).is_none())
        .map(|path| file_name(path).to_string())
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup_by_key(|name| name.to_lowercase());
    names
}

fn compile_targets<'a>(paths: impl Iterator<Item = &'a String>) -> Vec<NormalizedTarget> {
    paths
        .map(|raw| normalize_windows_path(raw))
        .map(|norm| {
            let is_filename_only = !norm.contains('\\') && !norm.contains(':');
            NormalizedTarget {
                full_path: norm,
                is_filename_only,
            }
        })
        .collect()
}

fn find_target(exe_path: &str, targets: &[NormalizedTarget]) -> Option<usize> {
    let path = normalize_windows_path(exe_path);
    let filename = file_name(&path);
    let find = |is_filename_only: bool, name: &str| {
        targets.iter().position(|target| {
            target.is_filename_only == is_filename_only && target.full_path == name
        })
    };
    find(false, &path).or_else(|| find(true, filename))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppProfile;

    fn config(mode: AppFilterMode, apps: &[&str]) -> ScrollConfig {
        let mut config = ScrollConfig {
            app_filter: mode,
            ..ScrollConfig::default()
        };
        *config.listed_apps_mut() = apps.iter().map(|app| app.to_string()).collect();
        config
    }

    fn matcher(mode: AppFilterMode, apps: &[&str]) -> ProcessTargetMatcher {
        ProcessTargetMatcher::new(&config(mode, apps))
    }

    #[test]
    fn finds_the_profile_of_an_app_and_prefers_the_full_path() {
        let mut config = config(AppFilterMode::AllExceptListed, &["c.exe"]);
        for app in ["a.exe", r"C:\x\a.exe", "c.exe"] {
            let profile = AppProfile::capture(app, &config);
            config.set_profile(profile);
        }
        let matcher = ProcessTargetMatcher::new(&config);
        let classify = |pid, path: &str| {
            matcher.classify_pid_at(pid, Instant::now(), |_| Some(path.to_string()))
        };
        assert_eq!(classify(1, r"D:\y\A.exe"), Some(TargetApp { profile: Some(0) }));
        assert_eq!(classify(2, r"C:\x\a.exe"), Some(TargetApp { profile: Some(1) }));
        assert_eq!(classify(3, r"C:\b.exe"), Some(TargetApp { profile: None }));
        assert_eq!(classify(4, r"C:\c.exe"), None);
    }

    #[test]
    fn adds_each_target_once() {
        let mut targets = vec!["Discord.exe".to_string()];
        add_target(&mut targets, " discord.EXE ");
        add_target(&mut targets, r"C:\Apps\a.exe");
        assert_eq!(targets, ["Discord.exe", r"C:\Apps\a.exe"]);
    }

    #[test]
    fn offers_only_running_apps_that_are_not_covered() {
        let running = [r"C:\b\Zed.exe", r"C:\a\chrome.exe", r"C:\c\code.exe", r"D:\c\Code.exe"]
            .map(String::from);
        let targets = ["chrome.exe".to_string()];
        assert_eq!(addable_names(&running, &targets), ["code.exe", "Zed.exe"]);
    }

    #[test]
    fn normalizes_case_and_slashes_and_rejects_other_chrome_paths() {
        let matcher = matcher(AppFilterMode::OnlyListed, &[
            "C:/Program Files/imput/Helium/Application/chrome.exe",
        ]);

        assert!(matcher.is_pid_matched_with(101, |_| {
            Some(r"c:\program files\imput\helium\application\chrome.exe".to_string())
        }));
        assert!(!matcher.is_pid_matched_with(102, |_| {
            Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe".to_string())
        }));
        assert!(!matcher.is_pid_matched_with(103, |_| {
            Some(r"C:\Windows\System32\notepad.exe".to_string())
        }));
    }

    #[test]
    fn caches_pid_results_and_clears_above_limit() {
        let matcher = matcher(AppFilterMode::OnlyListed, &[
            r"C:\Program Files\imput\Helium\Application\chrome.exe",
        ]);

        let mut query_calls = 0usize;
        for _ in 0..3 {
            let matched = matcher.is_pid_matched_with(500, |_| {
                query_calls += 1;
                Some(r"C:\Program Files\imput\Helium\Application\chrome.exe".to_string())
            });
            assert!(matched);
        }
        assert_eq!(query_calls, 1);

        for pid in 1..=70 {
            let _ = matcher.is_pid_matched_with(pid, |_| {
                Some(r"C:\Windows\System32\notepad.exe".to_string())
            });
        }
        assert!(matcher.cache_len() <= MAX_PID_CACHE_ENTRIES);

        matcher.update_filter(&config(AppFilterMode::OnlyListed, &[r"C:\Other\helium.exe"]));
        assert_eq!(matcher.cache_len(), 0);
    }

    #[test]
    fn expired_cache_entry_is_refreshed_after_ttl() {
        let matcher = matcher(AppFilterMode::OnlyListed, &[
            r"C:\Program Files\imput\Helium\Application\chrome.exe",
        ]);
        let t0 = Instant::now();
        let mut calls = 0usize;

        assert!(matcher.classify_pid_at(77, t0, |_| {
            calls += 1;
            Some(r"C:\Program Files\imput\Helium\Application\chrome.exe".to_string())
        }).is_some());
        assert!(matcher.classify_pid_at(77, t0 + Duration::from_secs(5), |_| {
            calls += 1;
            Some(r"C:\Windows\System32\notepad.exe".to_string())
        }).is_some());
        assert_eq!(calls, 1);

        let refreshed = matcher.classify_pid_at(
            77,
            t0 + Duration::from_secs(PID_CACHE_TTL_SECS),
            |_| {
                calls += 1;
                Some(r"C:\Windows\System32\notepad.exe".to_string())
            },
        );
        assert!(refreshed.is_none());
        assert_eq!(calls, 2);
    }

    #[test]
    fn all_except_listed_smooths_everything_else() {
        let matcher =
            matcher(AppFilterMode::AllExceptListed, &["Game.exe"]);
        let path = |path: &str| Some(path.to_string());
        assert!(matcher.is_pid_matched_with(1, |_| path(r"C:\Apps\notes.exe")));
        assert!(!matcher.is_pid_matched_with(2, |_| path(r"C:\Games\game.exe")));
        assert!(!matcher.is_pid_matched_with(3, |_| None));
        assert!(!matcher.is_pid_matched_with(0, |_| path("a.exe")));
    }

    #[test]
    fn empty_list_means_nothing_or_everything() {
        let matcher = matcher(AppFilterMode::OnlyListed, &[]);
        assert!(!matcher.is_pid_matched_with(1, |_| Some("a.exe".to_string())));
        matcher.update_filter(&config(AppFilterMode::AllExceptListed, &[]));
        assert!(matcher.is_pid_matched_with(1, |_| Some("a.exe".to_string())));
        matcher.update_filter(&config(AppFilterMode::OnlyListed, &[]));
        assert!(!matcher.is_pid_matched_with(1, |_| Some("a.exe".to_string())));
    }

    #[test]
    fn own_windows_are_never_smoothed() {
        assert_eq!(scrollable_process_path(std::process::id()), None);
    }
}
