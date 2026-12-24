use crate::registry;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const ENTRY_NAME: &str = "SmoothScroll";

pub struct StartupEntry {
    run_key: String,
    approved_key: String,
    command: String,
}

impl StartupEntry {
    pub fn for_current_exe() -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        Some(Self::new(RUN_KEY, APPROVED_KEY, &exe.to_string_lossy()))
    }

    fn new(run_key: &str, approved_key: &str, exe: &str) -> Self {
        Self {
            run_key: run_key.to_string(),
            approved_key: approved_key.to_string(),
            command: format!("\"{exe}\""),
        }
    }

    pub fn is_enabled(&self) -> bool {
        registry::read_string(&self.run_key, ENTRY_NAME).is_some() && !self.is_blocked_by_user()
    }

    pub fn set_enabled(&self, enabled: bool) -> bool {
        if enabled {
            registry::write_string(&self.run_key, ENTRY_NAME, &self.command)
                && registry::delete_value(&self.approved_key, ENTRY_NAME)
        } else {
            registry::delete_value(&self.run_key, ENTRY_NAME)
        }
    }

    pub fn repair_path(&self) {
        let is_stale = registry::read_string(&self.run_key, ENTRY_NAME)
            .is_some_and(|command| command != self.command);
        if is_stale {
            registry::write_string(&self.run_key, ENTRY_NAME, &self.command);
        }
    }

    fn is_blocked_by_user(&self) -> bool {
        registry::read_binary(&self.approved_key, ENTRY_NAME)
            .and_then(|state| state.first().copied())
            .is_some_and(|flag| flag & 1 == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::test_support;

    struct TestKey(String);

    impl TestKey {
        fn new(name: &str) -> Self {
            Self(format!(r"Software\SmoothScrollTests\{name}_{}", std::process::id()))
        }

        fn entry(&self, exe: &str) -> StartupEntry {
            StartupEntry::new(&format!(r"{}\Run", self.0), &format!(r"{}\Approved", self.0), exe)
        }
    }

    impl Drop for TestKey {
        fn drop(&mut self) {
            test_support::delete_tree(&self.0);
        }
    }

    #[test]
    fn enables_and_disables_with_quoted_path() {
        let key = TestKey::new("toggle");
        let entry = key.entry(r"C:\My Apps\SmoothScroll.exe");
        assert!(!entry.is_enabled());
        assert!(entry.set_enabled(true));
        assert!(entry.is_enabled());
        assert_eq!(
            registry::read_string(&entry.run_key, ENTRY_NAME).as_deref(),
            Some("\"C:\\My Apps\\SmoothScroll.exe\"")
        );
        assert!(entry.set_enabled(false));
        assert!(!entry.is_enabled());
        assert!(entry.set_enabled(false));
    }

    #[test]
    fn respects_and_clears_task_manager_block() {
        let key = TestKey::new("blocked");
        let entry = key.entry(r"C:\SmoothScroll.exe");
        assert!(entry.set_enabled(true));
        assert!(test_support::write_binary(&entry.approved_key, ENTRY_NAME, &[3, 0, 0, 0]));
        assert!(!entry.is_enabled());
        assert!(entry.set_enabled(true));
        assert!(entry.is_enabled());
    }

    #[test]
    fn repairs_moved_exe_but_never_enables_by_itself() {
        let key = TestKey::new("moved");
        let moved = key.entry(r"D:\New\SmoothScroll.exe");
        moved.repair_path();
        assert!(!moved.is_enabled());

        assert!(key.entry(r"C:\Old\SmoothScroll.exe").set_enabled(true));
        moved.repair_path();
        assert_eq!(
            registry::read_string(&moved.run_key, ENTRY_NAME).as_deref(),
            Some("\"D:\\New\\SmoothScroll.exe\"")
        );
    }
}
