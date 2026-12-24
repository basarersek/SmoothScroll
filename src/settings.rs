use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::config::{self, ScrollConfig};
use crate::engine_loop::ScrollRuntime;
use crate::process_filter::ProcessTargetMatcher;

type Observer = Box<dyn Fn() + Send + Sync>;

pub struct SettingsStore {
    runtime: Arc<ScrollRuntime>,
    matcher: Arc<ProcessTargetMatcher>,
    path: PathBuf,
    saved: Mutex<ScrollConfig>,
    observers: Mutex<Vec<Observer>>,
}

impl SettingsStore {
    pub fn new(
        runtime: Arc<ScrollRuntime>,
        matcher: Arc<ProcessTargetMatcher>,
        path: PathBuf,
    ) -> Self {
        let saved = Mutex::new(runtime.config_snapshot());
        Self {
            runtime,
            matcher,
            path,
            saved,
            observers: Mutex::new(Vec::new()),
        }
    }

    pub fn observe(&self, observer: impl Fn() + Send + Sync + 'static) {
        lock(&self.observers).push(Box::new(observer));
    }

    pub fn snapshot(&self) -> ScrollConfig {
        self.runtime.config_snapshot()
    }

    pub fn update(&self, change: impl FnOnce(&mut ScrollConfig)) {
        {
            let _guard = lock(&self.saved);
            let current = self.snapshot();
            let mut next = current.clone();
            change(&mut next);
            let next = next.validated();
            if next == current {
                return;
            }
            self.apply(next);
        }
        self.notify();
    }

    pub fn save_pending(&self) -> io::Result<()> {
        let mut saved = lock(&self.saved);
        let current = self.snapshot();
        if current == *saved {
            return Ok(());
        }
        config::save(&self.path, &current)?;
        *saved = current;
        Ok(())
    }

    pub fn reload_from_disk(&self) {
        {
            let mut saved = lock(&self.saved);
            let Some(loaded) = config::load_existing(&self.path) else {
                return;
            };
            if loaded == *saved {
                return;
            }
            self.apply(loaded.clone());
            *saved = loaded;
        }
        self.notify();
    }

    fn apply(&self, config: ScrollConfig) {
        self.matcher
            .update_filter(config.app_filter, config.listed_apps());
        self.runtime.update_config(config);
    }

    fn notify(&self) {
        for observer in lock(&self.observers).iter() {
            observer();
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win32::{
        CachedMonitorRefreshProvider, Win32ModifierProvider, Win32ScrollEmitter,
        Win32WheelLinesProvider,
    };
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TestStore {
        store: SettingsStore,
        path: PathBuf,
        changes: Arc<AtomicUsize>,
    }

    impl TestStore {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("smooth_scroll_settings_{name}_{}.json", std::process::id()));
            let _ = fs::remove_file(&path);
            let config = config::load_or_create(&path);
            let matcher = Arc::new(ProcessTargetMatcher::new(
                config.app_filter,
                config.listed_apps(),
            ));
            let runtime = ScrollRuntime::new(
                config,
                60,
                Arc::new(Win32ScrollEmitter),
                matcher.clone(),
                Arc::new(Win32ModifierProvider),
                Arc::new(CachedMonitorRefreshProvider::new()),
                Arc::new(Win32WheelLinesProvider::new()),
            );
            let store = SettingsStore::new(runtime, matcher, path.clone());
            let changes = Arc::new(AtomicUsize::new(0));
            let counter = Arc::clone(&changes);
            store.observe(move || {
                counter.fetch_add(1, Ordering::SeqCst);
            });
            Self { store, path, changes }
        }

        fn on_disk(&self) -> ScrollConfig {
            config::load_existing(&self.path).expect("settings file is readable")
        }
    }

    impl Drop for TestStore {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.path);
        }
    }

    #[test]
    fn update_applies_live_and_saves_only_on_request() {
        let test = TestStore::new("update");
        test.store.update(|config| config.enabled = false);
        assert!(!test.store.runtime.is_enabled());
        assert!(test.on_disk().enabled);
        test.store.save_pending().expect("save works");
        assert!(!test.on_disk().enabled);
        assert_eq!(test.changes.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn unchanged_update_does_not_notify() {
        let test = TestStore::new("unchanged");
        test.store.update(|_| {});
        assert_eq!(test.changes.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn own_save_never_reverts_newer_changes() {
        let test = TestStore::new("own_save");
        test.store.update(|config| config.friction = 3.1);
        test.store.save_pending().expect("save works");
        test.store.update(|config| config.friction = 4.7);
        test.store.reload_from_disk();
        assert_eq!(test.store.snapshot().friction, 4.7);
        test.store.save_pending().expect("save works");
        assert_eq!(test.on_disk().friction, 4.7);
    }

    #[test]
    fn outside_edit_is_picked_up() {
        let test = TestStore::new("outside");
        let mut edited = test.store.snapshot();
        edited.enabled = false;
        config::save(&test.path, &edited).expect("save works");
        test.store.reload_from_disk();
        assert!(!test.store.runtime.is_enabled());
        assert_eq!(test.changes.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn failed_save_keeps_changes_pending() {
        let test = TestStore::new("failed");
        fs::remove_file(&test.path).expect("file exists");
        fs::create_dir(&test.path).expect("folder blocks the file");
        test.store.update(|config| config.friction = 3.0);
        assert!(test.store.save_pending().is_err());
        fs::remove_dir(&test.path).expect("folder is empty");
        test.store.save_pending().expect("save works again");
        assert_eq!(test.on_disk().friction, 3.0);
    }
}
