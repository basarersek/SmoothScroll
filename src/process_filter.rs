use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::config::AppFilterMode;
use crate::traits::TargetWindowMatcher;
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
    cache: HashMap<u32, (bool, Instant)>,
}

pub struct ProcessTargetMatcher {
    state: Mutex<MatcherState>,
}

impl ProcessTargetMatcher {
    pub fn new(mode: AppFilterMode, listed_apps: &[String]) -> Self {
        Self {
            state: Mutex::new(MatcherState {
                mode,
                targets: compile_targets(listed_apps),
                cache: HashMap::new(),
            }),
        }
    }

    pub fn update_filter(&self, mode: AppFilterMode, listed_apps: &[String]) {
        let compiled = compile_targets(listed_apps);
        let mut guard = match self.state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.mode = mode;
        guard.targets = compiled;
        guard.cache.clear();
    }

    pub fn is_pid_matched_with<F>(&self, pid: u32, query_exe: F) -> bool
    where
        F: FnOnce(u32) -> Option<String>,
    {
        self.is_pid_matched_at(pid, Instant::now(), query_exe)
    }

    pub fn is_pid_matched_at<F>(&self, pid: u32, now: Instant, query_exe: F) -> bool
    where
        F: FnOnce(u32) -> Option<String>,
    {
        if pid == 0 {
            return false;
        }

        let ttl = Duration::from_secs(PID_CACHE_TTL_SECS);
        {
            let guard = match self.state.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if guard.mode == AppFilterMode::OnlyListed && guard.targets.is_empty() {
                return false;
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
            .is_some_and(|path| {
                let is_listed = matches_any_target(path, &guard.targets);
                is_listed == (guard.mode == AppFilterMode::OnlyListed)
            });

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
    fn is_target_at_point(&self, x: i32, y: i32) -> bool {
        match win32::window_pid_at_point(x, y) {
            Some(pid) => self.is_pid_matched_with(pid, scrollable_process_path),
            None => false,
        }
    }

    fn is_target_at_cursor(&self) -> bool {
        match win32::get_cursor_pos() {
            Some(pt) => self.is_target_at_point(pt.x, pt.y),
            None => false,
        }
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

pub fn add_target(targets: &mut Vec<String>, target: &str) {
    let normalized = normalize_windows_path(target);
    let is_known = targets.iter().any(|known| normalize_windows_path(known) == normalized);
    if !is_known {
        targets.push(target.trim().to_string());
    }
}

pub fn addable_names(running_paths: &[String], targets: &[String]) -> Vec<String> {
    let compiled = compile_targets(targets);
    let mut names: Vec<String> = running_paths
        .iter()
        .filter(|path| !matches_any_target(path, &compiled))
        .map(|path| file_name(path).to_string())
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup_by_key(|name| name.to_lowercase());
    names
}

fn compile_targets(paths: &[String]) -> Vec<NormalizedTarget> {
    paths
        .iter()
        .map(|raw| normalize_windows_path(raw))
        .filter(|norm| !norm.is_empty())
        .map(|norm| {
            let is_filename_only = !norm.contains('\\') && !norm.contains(':');
            NormalizedTarget {
                full_path: norm,
                is_filename_only,
            }
        })
        .collect()
}

fn matches_any_target(exe_path: &str, targets: &[NormalizedTarget]) -> bool {
    let normalized = normalize_windows_path(exe_path);
    let filename = file_name(&normalized);
    targets.iter().any(|target| {
        if target.is_filename_only {
            filename == target.full_path
        } else {
            normalized == target.full_path
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let matcher = ProcessTargetMatcher::new(AppFilterMode::OnlyListed, &[
            "C:/Program Files/imput/Helium/Application/chrome.exe".to_string(),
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
        let matcher = ProcessTargetMatcher::new(AppFilterMode::OnlyListed, &[
            r"C:\Program Files\imput\Helium\Application\chrome.exe".to_string(),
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

        matcher.update_filter(
            AppFilterMode::OnlyListed,
            &[r"C:\Other\helium.exe".to_string()],
        );
        assert_eq!(matcher.cache_len(), 0);
    }

    #[test]
    fn expired_cache_entry_is_refreshed_after_ttl() {
        let matcher = ProcessTargetMatcher::new(AppFilterMode::OnlyListed, &[
            r"C:\Program Files\imput\Helium\Application\chrome.exe".to_string(),
        ]);
        let t0 = Instant::now();
        let mut calls = 0usize;

        assert!(matcher.is_pid_matched_at(77, t0, |_| {
            calls += 1;
            Some(r"C:\Program Files\imput\Helium\Application\chrome.exe".to_string())
        }));
        assert!(matcher.is_pid_matched_at(77, t0 + Duration::from_secs(5), |_| {
            calls += 1;
            Some(r"C:\Windows\System32\notepad.exe".to_string())
        }));
        assert_eq!(calls, 1);

        let refreshed = matcher.is_pid_matched_at(
            77,
            t0 + Duration::from_secs(PID_CACHE_TTL_SECS),
            |_| {
                calls += 1;
                Some(r"C:\Windows\System32\notepad.exe".to_string())
            },
        );
        assert!(!refreshed);
        assert_eq!(calls, 2);
    }

    #[test]
    fn all_except_listed_smooths_everything_else() {
        let matcher =
            ProcessTargetMatcher::new(AppFilterMode::AllExceptListed, &["Game.exe".to_string()]);
        let path = |path: &str| Some(path.to_string());
        assert!(matcher.is_pid_matched_with(1, |_| path(r"C:\Apps\notes.exe")));
        assert!(!matcher.is_pid_matched_with(2, |_| path(r"C:\Games\game.exe")));
        assert!(!matcher.is_pid_matched_with(3, |_| None));
        assert!(!matcher.is_pid_matched_with(0, |_| path("a.exe")));
    }

    #[test]
    fn empty_list_means_nothing_or_everything() {
        let matcher = ProcessTargetMatcher::new(AppFilterMode::OnlyListed, &[]);
        assert!(!matcher.is_pid_matched_with(1, |_| Some("a.exe".to_string())));
        matcher.update_filter(AppFilterMode::AllExceptListed, &[]);
        assert!(matcher.is_pid_matched_with(1, |_| Some("a.exe".to_string())));
        matcher.update_filter(AppFilterMode::OnlyListed, &[]);
        assert!(!matcher.is_pid_matched_with(1, |_| Some("a.exe".to_string())));
    }

    #[test]
    fn own_windows_are_never_smoothed() {
        assert_eq!(scrollable_process_path(std::process::id()), None);
    }
}
