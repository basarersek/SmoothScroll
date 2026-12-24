use core::mem::size_of;
use core::ptr::null;
use std::fs;
use std::io::ErrorKind;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use crate::http;
use crate::json::{self, JsonValue};
use crate::settings::SettingsStore;
use crate::win32;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const SELF_CHECK_ARG: &str = "--self-check";
pub const UPDATED_ARG: &str = "--updated";

const RELEASE_URL: &str =
    "https://api.github.com/repos/basarersek/SmoothScroll/releases/latest";
const DOWNLOAD_PREFIX: &str =
    "https://github.com/basarersek/SmoothScroll/releases/download/";
const ASSET_NAME: &str = "SmoothScroll.exe";
const DIGEST_PREFIX: &str = "sha256:";
const MAX_RELEASE_INFO_LEN: usize = 4 * 1024 * 1024;
const MAX_EXE_LEN: usize = 64 * 1024 * 1024;

const FIRST_CHECK_DELAY: Duration = Duration::from_secs(30);
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const RETRY_INTERVAL: Duration = Duration::from_secs(60 * 60);
const IDLE_POLL_INTERVAL: Duration = Duration::from_secs(15);
const MIN_IDLE_BEFORE_RESTART: Duration = Duration::from_secs(60);
const SELF_CHECK_TIMEOUT: Duration = Duration::from_secs(10);
const SELF_CHECK_POLL: Duration = Duration::from_millis(50);
const CLEAN_UP_ATTEMPTS: u32 = 20;
const CLEAN_UP_POLL: Duration = Duration::from_millis(250);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const DOS_SIGNATURE: &[u8] = b"MZ";
const PE_SIGNATURE: &[u8] = b"PE\0\0";
const PE_OFFSET_POSITION: usize = 0x3C;

const BCRYPT_SHA256_ALG_HANDLE: usize = 0x41;
const SHA256_LEN: usize = 32;

#[link(name = "bcrypt")]
extern "system" {
    fn BCryptHash(
        algorithm: usize,
        secret: *const u8,
        secret_len: u32,
        input: *const u8,
        input_len: u32,
        output: *mut u8,
        output_len: u32,
    ) -> i32;
}

type Version = [u32; 3];

#[derive(Debug, PartialEq, Eq)]
struct Release {
    version: Version,
    download_url: String,
    sha256: String,
}

impl Release {
    fn parse(text: &str) -> Option<Self> {
        let root = json::parse(text).ok()?;
        let is_flagged = |key| root.get(key).and_then(JsonValue::as_bool) == Some(true);
        if is_flagged("draft") || is_flagged("prerelease") {
            return None;
        }
        let version = parse_version(root.get("tag_name")?.as_str()?)?;
        let asset = root
            .get("assets")?
            .as_array()?
            .iter()
            .find(|asset| asset.get("name").and_then(JsonValue::as_str) == Some(ASSET_NAME))?;
        let download_url = asset.get("browser_download_url")?.as_str()?;
        let sha256 = asset.get("digest")?.as_str()?.strip_prefix(DIGEST_PREFIX)?;
        download_url.starts_with(DOWNLOAD_PREFIX).then(|| Self {
            version,
            download_url: download_url.to_string(),
            sha256: sha256.to_ascii_lowercase(),
        })
    }

    fn is_newer_than_current(&self) -> bool {
        parse_version(CURRENT_VERSION).is_some_and(|current| self.version > current)
    }

    fn download(&self) -> Option<Vec<u8>> {
        let exe = http::get(&self.download_url, MAX_EXE_LEN)?;
        (sha256_hex(&exe)? == self.sha256 && is_windows_program(&exe)).then_some(exe)
    }

    fn version_text(&self) -> String {
        self.version.map(|part| part.to_string()).join(".")
    }
}

struct ExeFiles {
    current: PathBuf,
    staged: PathBuf,
    previous: PathBuf,
}

impl ExeFiles {
    fn beside(exe: &Path) -> Self {
        let with_suffix = |suffix: &str| {
            let mut name = exe.as_os_str().to_owned();
            name.push(suffix);
            PathBuf::from(name)
        };
        Self {
            current: exe.to_path_buf(),
            staged: with_suffix(".new.exe"),
            previous: with_suffix(".old"),
        }
    }

    fn clean_up(&self) -> bool {
        [&self.staged, &self.previous].into_iter().all(|path| {
            fs::remove_file(path).map_or_else(|error| error.kind() == ErrorKind::NotFound, |_| true)
        })
    }

    fn clean_up_with_patience(&self) {
        for _ in 0..CLEAN_UP_ATTEMPTS {
            if self.clean_up() {
                return;
            }
            thread::sleep(CLEAN_UP_POLL);
        }
    }

    fn is_folder_writable(&self) -> bool {
        fs::write(&self.staged, []).is_ok() && fs::remove_file(&self.staged).is_ok()
    }

    fn install(&self, exe: &[u8], accepts: impl FnOnce(&Path) -> bool) -> bool {
        let is_ready = fs::write(&self.staged, exe).is_ok() && accepts(&self.staged);
        let is_installed = is_ready && self.swap();
        if !is_installed {
            let _ = fs::remove_file(&self.staged);
        }
        is_installed
    }

    fn swap(&self) -> bool {
        if fs::rename(&self.current, &self.previous).is_err() {
            return false;
        }
        if fs::rename(&self.staged, &self.current).is_err() {
            let _ = fs::rename(&self.previous, &self.current);
            return false;
        }
        true
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum UpdateStatus {
    Unknown,
    Checking,
    UpToDate,
    Ready(String),
    Failed(&'static str),
}

pub struct Updates {
    status: Mutex<UpdateStatus>,
    is_requested: AtomicBool,
    thread: OnceLock<Thread>,
    observer: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl Updates {
    pub fn new() -> Self {
        Self {
            status: Mutex::new(UpdateStatus::Unknown),
            is_requested: AtomicBool::new(false),
            thread: OnceLock::new(),
            observer: OnceLock::new(),
        }
    }

    pub fn observe(&self, observer: impl Fn() + Send + Sync + 'static) {
        let _ = self.observer.set(Box::new(observer));
    }

    pub fn request_check(&self) {
        if !matches!(self.status(), UpdateStatus::Checking | UpdateStatus::Ready(_)) {
            self.is_requested.store(true, Ordering::Release);
            self.wake();
        }
    }

    pub fn status_text(&self) -> String {
        match self.status() {
            UpdateStatus::Unknown => String::new(),
            UpdateStatus::Checking => "Checking for updates".to_string(),
            UpdateStatus::UpToDate => "You have the latest version".to_string(),
            UpdateStatus::Ready(version) => {
                format!("Version {version} is ready and will start by itself")
            }
            UpdateStatus::Failed(reason) => reason.to_string(),
        }
    }

    pub fn start(
        self: &Arc<Self>,
        store: &Arc<SettingsStore>,
        is_in_use: impl Fn() -> bool + Send + 'static,
    ) {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let updates = Arc::clone(self);
        let settings = Arc::clone(store);
        let main_thread_id = win32::current_thread_id();
        let handle = thread::spawn(move || {
            win32::lower_current_thread_priority();
            let files = ExeFiles::beside(&exe);
            files.clean_up_with_patience();
            updates.install_next_release(&files, &settings);
            while is_in_use() || win32::time_since_last_input() < MIN_IDLE_BEFORE_RESTART {
                thread::sleep(IDLE_POLL_INTERVAL);
            }
            if Command::new(&files.current).arg(UPDATED_ARG).spawn().is_ok() {
                win32::post_quit_to_thread(main_thread_id);
            }
        });
        let _ = self.thread.set(handle.thread().clone());
        let updates = Arc::clone(self);
        store.observe(move || updates.wake());
    }

    fn install_next_release(&self, files: &ExeFiles, settings: &SettingsStore) {
        let mut next_check = Instant::now() + FIRST_CHECK_DELAY;
        loop {
            let is_automatic = settings.snapshot().auto_update;
            let wait = next_check.saturating_duration_since(Instant::now());
            let is_requested = self.is_requested.swap(false, Ordering::AcqRel);
            if is_requested || (is_automatic && wait.is_zero()) {
                self.set_status(UpdateStatus::Checking);
                let status = check_and_install(files);
                self.set_status(status.clone());
                next_check = Instant::now()
                    + match status {
                        UpdateStatus::Ready(_) => return,
                        UpdateStatus::Failed(_) => RETRY_INTERVAL,
                        _ => CHECK_INTERVAL,
                    };
            } else if is_automatic {
                thread::park_timeout(wait);
            } else {
                thread::park();
            }
        }
    }

    fn wake(&self) {
        if let Some(thread) = self.thread.get() {
            thread.unpark();
        }
    }

    fn status(&self) -> UpdateStatus {
        self.lock_status().clone()
    }

    fn set_status(&self, status: UpdateStatus) {
        *self.lock_status() = status;
        if let Some(observer) = self.observer.get() {
            observer();
        }
    }

    fn lock_status(&self) -> MutexGuard<'_, UpdateStatus> {
        self.status.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn check_and_install(files: &ExeFiles) -> UpdateStatus {
    let release = http::get(RELEASE_URL, MAX_RELEASE_INFO_LEN)
        .and_then(|body| String::from_utf8(body).ok())
        .and_then(|text| Release::parse(&text));
    let Some(release) = release else {
        return UpdateStatus::Failed("Could not check for updates on GitHub");
    };
    if !release.is_newer_than_current() {
        return UpdateStatus::UpToDate;
    }
    if !files.is_folder_writable() {
        return UpdateStatus::Failed("Cannot update. Move SmoothScroll to a folder you can write to");
    }
    let Some(exe) = release.download() else {
        return UpdateStatus::Failed("The update did not download correctly");
    };
    let version = release.version_text();
    if files.install(&exe, |staged| passes_self_check(staged, &version)) {
        UpdateStatus::Ready(version)
    } else {
        UpdateStatus::Failed("The update could not be installed")
    }
}

fn passes_self_check(exe: &Path, version: &str) -> bool {
    let _silence = win32::SilentErrors::new();
    let child = Command::new(exe)
        .args([SELF_CHECK_ARG, version])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    child.is_ok_and(|child| succeeds_in_time(child, SELF_CHECK_TIMEOUT))
}

fn succeeds_in_time(mut child: Child, timeout: Duration) -> bool {
    let started = Instant::now();
    while started.elapsed() < timeout {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => thread::sleep(SELF_CHECK_POLL),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

pub fn is_healthy(expected_version: &str) -> bool {
    expected_version == CURRENT_VERSION
        && win32::OwnedIcon::load_small(win32::ACTIVE_ICON_RESOURCE_ID).is_some()
        && win32::OwnedIcon::load_small(win32::PAUSED_ICON_RESOURCE_ID).is_some()
}

fn parse_version(text: &str) -> Option<Version> {
    let parts: Vec<u32> = text
        .trim_start_matches('v')
        .split('.')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    parts.try_into().ok()
}

fn is_windows_program(exe: &[u8]) -> bool {
    let pe_header = exe
        .get(PE_OFFSET_POSITION..PE_OFFSET_POSITION + size_of::<u32>())
        .and_then(|bytes| bytes.try_into().ok())
        .and_then(|bytes| exe.get(u32::from_le_bytes(bytes) as usize..));
    exe.starts_with(DOS_SIGNATURE) && pe_header.is_some_and(|pe| pe.starts_with(PE_SIGNATURE))
}

fn sha256_hex(data: &[u8]) -> Option<String> {
    let mut hash = [0u8; SHA256_LEN];
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            null(),
            0,
            data.as_ptr(),
            u32::try_from(data.len()).ok()?,
            hash.as_mut_ptr(),
            SHA256_LEN as u32,
        )
    };
    (status == 0).then(|| hash.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release_json(tag: &str, url: &str, digest: &str, prerelease: bool) -> String {
        format!(
            r#"{{"tag_name":"{tag}","draft":false,"prerelease":{prerelease},"assets":[
                {{"name":"notes.txt"}},
                {{"name":"SmoothScroll.exe","browser_download_url":"{url}","digest":{digest}}}]}}"#
        )
    }

    fn good_url() -> String {
        format!("{DOWNLOAD_PREFIX}v9.0.1/SmoothScroll.exe")
    }

    #[test]
    fn reads_a_release_and_compares_versions_as_numbers() {
        let text = release_json("v9.0.1", &good_url(), r#""sha256:AB12""#, false);
        let release = Release::parse(&text).expect("valid release");
        assert_eq!(release.version, [9, 0, 1]);
        assert_eq!(release.sha256, "ab12");
        assert_eq!(release.version_text(), "9.0.1");
        assert!(release.is_newer_than_current());
        assert!(parse_version("v0.10.0") > parse_version("0.9.9"));

        let same = release_json(CURRENT_VERSION, &good_url(), r#""sha256:ab""#, false);
        assert!(!Release::parse(&same).expect("valid").is_newer_than_current());
    }

    #[test]
    fn refuses_unsafe_or_incomplete_releases() {
        let digest = r#""sha256:ab""#;
        let refused = [
            release_json("v9.0.1", "https://evil.example/SmoothScroll.exe", digest, false),
            release_json("v9.0.1", &good_url(), "null", false),
            release_json("v9.0.1", &good_url(), r#""md5:ab""#, false),
            release_json("v9.0.1", &good_url(), digest, true),
            release_json("nightly", &good_url(), digest, false),
            r#"{"message":"rate limit"}"#.to_string(),
        ];
        for text in refused {
            assert_eq!(Release::parse(&text), None, "{text}");
        }
    }

    #[test]
    fn hashes_like_the_standard_says() {
        assert_eq!(
            sha256_hex(b"abc").as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
    }

    #[test]
    fn recognizes_windows_programs() {
        let own = fs::read(std::env::current_exe().expect("has a path")).expect("readable");
        assert!(is_windows_program(&own));
        assert!(!is_windows_program(&own[..PE_OFFSET_POSITION]));
        assert!(!is_windows_program(b"not a program"));
        assert!(!is_windows_program(&[b"MZ".as_slice(), &[0xFF; 100]].concat()));
    }

    struct TestFolder(PathBuf);

    impl TestFolder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("smooth_scroll_update_{name}_{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("folder is created");
            Self(path)
        }

        fn files(&self) -> ExeFiles {
            let exe = self.0.join("My App.exe");
            fs::write(&exe, "old").expect("exe is written");
            ExeFiles::beside(&exe)
        }
    }

    impl Drop for TestFolder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn installs_and_cleans_up() {
        let folder = TestFolder::new("install");
        let files = folder.files();
        assert!(files.install(b"new", |staged| fs::read(staged).is_ok_and(|exe| exe == b"new")));
        assert_eq!(fs::read(&files.current).expect("exists"), b"new");
        assert_eq!(fs::read(&files.previous).expect("exists"), b"old");
        assert!(files.clean_up());
        assert!(files.clean_up());
        assert!(files.is_folder_writable());
        assert_eq!(fs::read_dir(&folder.0).expect("readable").count(), 1);
    }

    #[test]
    fn rejected_exe_leaves_the_current_one() {
        let folder = TestFolder::new("reject");
        let files = folder.files();
        assert!(!files.install(b"broken", |_| false));
        assert_eq!(fs::read(&files.current).expect("exists"), b"old");
        assert_eq!(fs::read_dir(&folder.0).expect("readable").count(), 1);
    }

    #[test]
    fn failed_swap_restores_the_current_one() {
        let folder = TestFolder::new("swap");
        let files = folder.files();
        assert!(!files.swap());
        assert_eq!(fs::read(&files.current).expect("exists"), b"old");
    }

    #[test]
    fn health_check_needs_the_expected_version() {
        assert!(is_healthy(CURRENT_VERSION));
        assert!(!is_healthy("0.0.1"));
    }
}
