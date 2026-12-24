use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::config::{
    ScrollConfig, MAX_TARGET_HZ, MAX_VBLANK_PHASE_RATIO, MIN_TARGET_HZ, MIN_VBLANK_PHASE_RATIO,
};
use crate::physics::ScrollEngine;
use crate::traits::{
    DisplayRefreshProvider, FramePacer, ModifierStateProvider, ScrollEmitter, TargetApp,
    TargetWindowMatcher, WheelLinesProvider,
};

const MIN_FRAME_DT_SECS: f64 = 0.0001;
const MAX_FRAME_DT_SECS: f64 = 0.05;
const NANOS_PER_SECOND: u64 = 1_000_000_000;
const VBLANK_DT_MIN_RATIO: f64 = 0.65;
const VBLANK_DT_MAX_RATIO: f64 = 1.45;

struct RuntimeState {
    engine: ScrollEngine,
    config: ScrollConfig,
    app_configs: Vec<ScrollConfig>,
    active_app: TargetApp,
    detected_hz: u32,
}

impl RuntimeState {
    fn engine_and_config(&mut self) -> (&mut ScrollEngine, &ScrollConfig) {
        let config = self
            .active_app
            .profile
            .and_then(|index| self.app_configs.get(index))
            .unwrap_or(&self.config);
        (&mut self.engine, config)
    }

    fn switch_app(&mut self, app: TargetApp) {
        if self.active_app != app {
            self.active_app = app;
            self.engine.cancel_all();
        }
    }
}

fn resolve_app_configs(config: &ScrollConfig) -> Vec<ScrollConfig> {
    config
        .app_profiles
        .iter()
        .map(|profile| profile.resolve(config))
        .collect()
}

pub struct ScrollRuntime {
    enabled: AtomicBool,
    cancel_on_click: AtomicBool,
    vsync_lock: AtomicBool,
    has_momentum: AtomicBool,
    stop_flag: AtomicBool,
    target_hz: AtomicU32,
    active_hmonitor: AtomicUsize,
    state: Mutex<RuntimeState>,
    wake_cv: Condvar,
    emitter: Arc<dyn ScrollEmitter>,
    matcher: Arc<dyn TargetWindowMatcher>,
    modifiers: Arc<dyn ModifierStateProvider>,
    refresh_provider: Arc<dyn DisplayRefreshProvider>,
    wheel_lines_provider: Arc<dyn WheelLinesProvider>,
}

impl ScrollRuntime {
    pub fn new(
        config: ScrollConfig,
        detected_hz: u32,
        emitter: Arc<dyn ScrollEmitter>,
        matcher: Arc<dyn TargetWindowMatcher>,
        modifiers: Arc<dyn ModifierStateProvider>,
        refresh_provider: Arc<dyn DisplayRefreshProvider>,
        wheel_lines_provider: Arc<dyn WheelLinesProvider>,
    ) -> Arc<Self> {
        let enabled = config.enabled;
        let cancel_on_click = config.cancel_on_click;
        let vsync_lock = config.vsync_lock;
        let target_hz = config.target_hz;
        Arc::new(Self {
            enabled: AtomicBool::new(enabled),
            cancel_on_click: AtomicBool::new(cancel_on_click),
            vsync_lock: AtomicBool::new(vsync_lock),
            has_momentum: AtomicBool::new(false),
            stop_flag: AtomicBool::new(false),
            target_hz: AtomicU32::new(target_hz),
            active_hmonitor: AtomicUsize::new(0),
            state: Mutex::new(RuntimeState {
                engine: ScrollEngine::default(),
                app_configs: resolve_app_configs(&config),
                active_app: TargetApp::default(),
                config,
                detected_hz,
            }),
            wake_cv: Condvar::new(),
            emitter,
            matcher,
            modifiers,
            refresh_provider,
            wheel_lines_provider,
        })
    }

    pub fn set_active_hmonitor(&self, hmonitor: usize) {
        if hmonitor != 0 {
            self.active_hmonitor.store(hmonitor, Ordering::Release);
        }
    }

    #[cfg(test)]
    pub fn active_hmonitor(&self) -> usize {
        self.active_hmonitor.load(Ordering::Acquire)
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    pub fn effective_hz(&self) -> u32 {
        let guard = match self.state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.config.resolve_hz(guard.detected_hz)
    }

    pub fn config_snapshot(&self) -> ScrollConfig {
        let guard = match self.state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.config.clone()
    }

    pub fn update_config(&self, new_config: ScrollConfig) {
        self.enabled.store(new_config.enabled, Ordering::Release);
        self.cancel_on_click
            .store(new_config.cancel_on_click, Ordering::Release);
        self.vsync_lock
            .store(new_config.vsync_lock, Ordering::Release);
        self.target_hz.store(new_config.target_hz, Ordering::Release);
        {
            let mut guard = match self.state.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if !new_config.enabled {
                guard.engine.cancel_all();
                self.has_momentum.store(false, Ordering::Release);
            }
            guard.app_configs = resolve_app_configs(&new_config);
            guard.config = new_config;
        }
        self.matcher.invalidate_cache();
    }

    pub fn update_detected_hz_at(&self, x: i32, y: i32) {
        if let Some((hmon, hz)) = self.refresh_provider.monitor_and_hz_at_point(x, y) {
            if hmon != 0 {
                self.active_hmonitor.store(hmon, Ordering::Release);
            }
            if self.target_hz.load(Ordering::Acquire) == 0 {
                let clamped = hz.clamp(MIN_TARGET_HZ, MAX_TARGET_HZ);
                let mut guard = match self.state.lock() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                if guard.config.target_hz == 0 && guard.detected_hz != clamped {
                    guard.detected_hz = clamped;
                }
            }
        }
    }

    pub fn cancel_if_modifier_down(&self) -> bool {
        if self.modifiers.is_cancel_modifier_down() {
            if self.has_momentum.load(Ordering::Acquire) {
                self.on_cancel_momentum();
            }
            return true;
        }
        false
    }

    pub fn should_intercept_at(&self, x: i32, y: i32) -> bool {
        if !self.is_enabled() {
            return false;
        }
        if self.cancel_if_modifier_down() {
            return false;
        }
        let Some(app) = self.matcher.target_at_point(x, y) else {
            return false;
        };
        let mut guard = match self.state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.switch_app(app);
        true
    }

    pub fn should_cancel_on_click_at(&self, x: i32, y: i32) -> bool {
        self.has_momentum.load(Ordering::Acquire)
            && self.is_enabled()
            && self.cancel_on_click.load(Ordering::Acquire)
            && self.matcher.target_at_point(x, y).is_some()
    }

    pub fn on_vertical_wheel(&self, raw_delta: i32, now: Instant) {
        let shift_held = self.modifiers.is_shift_down();
        let wheel_lines = self.wheel_lines_provider.wheel_lines();
        {
            let mut guard = match self.state.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            let (engine, config) = guard.engine_and_config();
            engine.ingest_vertical_with_wheel_lines(
                raw_delta,
                shift_held,
                now,
                config,
                wheel_lines,
            );
            self.has_momentum
                .store(engine.has_active_momentum(), Ordering::Release);
        }
        self.wake_cv.notify_one();
    }

    pub fn on_horizontal_wheel(&self, raw_delta: i32, now: Instant) {
        let wheel_lines = self.wheel_lines_provider.wheel_lines();
        {
            let mut guard = match self.state.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            let (engine, config) = guard.engine_and_config();
            engine.ingest_horizontal_with_wheel_lines(raw_delta, now, config, wheel_lines);
            self.has_momentum
                .store(engine.has_active_momentum(), Ordering::Release);
        }
        self.wake_cv.notify_one();
    }

    pub fn on_cancel_momentum(&self) {
        let mut guard = match self.state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.engine.cancel_all();
        self.has_momentum.store(false, Ordering::Release);
    }

    pub fn has_active_momentum(&self) -> bool {
        self.has_momentum.load(Ordering::Acquire)
    }

    pub fn step_once(&self, dt: f64) -> (i32, i32) {
        let enabled = self.is_enabled();
        let cancel_modifier = self.modifiers.is_cancel_modifier_down();
        let target = self.matcher.target_at_cursor();
        let shift_down = self.modifiers.is_shift_down();
        let wheel_lines = self.wheel_lines_provider.wheel_lines();

        let (v_emit, h_emit) = {
            let mut guard = match self.state.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if !enabled || cancel_modifier || target != Some(guard.active_app) {
                guard.engine.cancel_all();
                self.has_momentum.store(false, Ordering::Release);
                return (0, 0);
            }
            let (engine, config) = guard.engine_and_config();
            let (mut v, h) = engine.step_with_wheel_lines(dt, config, wheel_lines);
            if shift_down && (v != 0 || engine.has_vertical_momentum()) {
                engine.cancel_vertical();
                v = 0;
            }
            self.has_momentum
                .store(engine.has_active_momentum(), Ordering::Release);
            (v, h)
        };

        if v_emit != 0 || h_emit != 0 {
            self.emitter.emit_scroll(v_emit, h_emit);
        }

        (v_emit, h_emit)
    }

    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::Release);
        {
            let mut guard = match self.state.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.engine.cancel_all();
            self.has_momentum.store(false, Ordering::Release);
        }
        self.wake_cv.notify_all();
    }

    pub fn run_loop(&self, pacer: &dyn FramePacer) {
        loop {
            let (period_ns, mut phase_ratio) = {
                let mut guard = match self.state.lock() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                while !self.stop_flag.load(Ordering::Acquire)
                    && !guard.engine.has_active_momentum()
                {
                    guard = match self.wake_cv.wait(guard) {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                }
                if self.stop_flag.load(Ordering::Acquire) {
                    return;
                }
                (
                    frame_period_ns(guard.config.resolve_hz(guard.detected_hz)),
                    guard.config.vblank_phase_ratio,
                )
            };

            let _ = self.wheel_lines_provider.wheel_lines();
            let mut last_frame = Instant::now();
            let mut period = Duration::from_nanos(period_ns);
            let mut next_deadline = last_frame + period;
            let mut is_first_frame = true;

            loop {
                let vsync_lock = self.vsync_lock.load(Ordering::Acquire);
                let hmonitor = self.active_hmonitor.load(Ordering::Acquire);
                let phase_offset = vblank_phase_offset(phase_ratio, period);
                let vblank_used = if vsync_lock {
                    pacer.wait_for_vblank(
                        hmonitor,
                        last_frame,
                        next_deadline,
                        period,
                        phase_offset,
                        is_first_frame,
                    )
                } else {
                    pacer.wait_until(next_deadline);
                    false
                };
                if self.stop_flag.load(Ordering::Acquire) {
                    return;
                }

                let now = Instant::now();
                let actual_dt = now.saturating_duration_since(last_frame).as_secs_f64();
                let period_secs = period.as_secs_f64();
                let dt = if vblank_used
                    && (is_first_frame
                        || (actual_dt >= period_secs * VBLANK_DT_MIN_RATIO
                            && actual_dt <= period_secs * VBLANK_DT_MAX_RATIO))
                {
                    period_secs
                } else {
                    actual_dt.clamp(MIN_FRAME_DT_SECS, MAX_FRAME_DT_SECS)
                };
                is_first_frame = false;
                last_frame = now;

                self.step_once(dt);

                let (still_active, next_period_ns, next_phase_ratio) = {
                    let guard = match self.state.lock() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    (
                        guard.engine.has_active_momentum(),
                        frame_period_ns(guard.config.resolve_hz(guard.detected_hz)),
                        guard.config.vblank_phase_ratio,
                    )
                };

                if !still_active {
                    break;
                }

                period = Duration::from_nanos(next_period_ns);
                phase_ratio = next_phase_ratio;
                if vblank_used {
                    next_deadline = now + period;
                } else {
                    next_deadline += period;
                    if now > next_deadline + period * 2 {
                        next_deadline = now + period;
                    }
                }
            }
        }
    }
}

fn frame_period_ns(hz: u32) -> u64 {
    NANOS_PER_SECOND / (hz.max(1) as u64)
}

fn vblank_phase_offset(phase_ratio: f64, period: Duration) -> Duration {
    if !phase_ratio.is_finite() || phase_ratio <= 0.0 {
        return Duration::ZERO;
    }
    period.mul_f64(phase_ratio.clamp(MIN_VBLANK_PHASE_RATIO, MAX_VBLANK_PHASE_RATIO))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::thread;

    struct MockEmitter {
        events: Mutex<Vec<(i32, i32)>>,
    }

    impl MockEmitter {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                events: Mutex::new(Vec::new()),
            })
        }

        fn take_all(&self) -> Vec<(i32, i32)> {
            let mut guard = self.events.lock().unwrap();
            std::mem::take(&mut *guard)
        }
    }

    impl ScrollEmitter for MockEmitter {
        fn emit_scroll(&self, vertical_delta: i32, horizontal_delta: i32) {
            self.events
                .lock()
                .unwrap()
                .push((vertical_delta, horizontal_delta));
        }
    }

    struct MockMatcher {
        matched: AtomicBool,
        profile: Mutex<Option<usize>>,
        calls: AtomicUsize,
    }

    impl MockMatcher {
        fn new(initial: bool) -> Arc<Self> {
            Arc::new(Self {
                matched: AtomicBool::new(initial),
                profile: Mutex::new(None),
                calls: AtomicUsize::new(0),
            })
        }

        fn set(&self, val: bool) {
            self.matched.store(val, Ordering::Release);
        }

        fn call_count(&self) -> usize {
            self.calls.load(Ordering::Acquire)
        }
    }

    impl TargetWindowMatcher for MockMatcher {
        fn target_at_point(&self, _x: i32, _y: i32) -> Option<TargetApp> {
            self.target_at_cursor()
        }

        fn target_at_cursor(&self) -> Option<TargetApp> {
            self.calls.fetch_add(1, Ordering::AcqRel);
            let profile = *self.profile.lock().unwrap();
            self.matched
                .load(Ordering::Acquire)
                .then_some(TargetApp { profile })
        }

        fn invalidate_cache(&self) {}
    }

    struct MockModifiers {
        shift: AtomicBool,
        cancel: AtomicBool,
    }

    impl MockModifiers {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                shift: AtomicBool::new(false),
                cancel: AtomicBool::new(false),
            })
        }

        fn set_shift(&self, val: bool) {
            self.shift.store(val, Ordering::Release);
        }

        fn set_cancel(&self, val: bool) {
            self.cancel.store(val, Ordering::Release);
        }
    }

    impl ModifierStateProvider for MockModifiers {
        fn is_shift_down(&self) -> bool {
            self.shift.load(Ordering::Acquire)
        }

        fn is_cancel_modifier_down(&self) -> bool {
            self.cancel.load(Ordering::Acquire)
        }
    }

    struct MockPacer;

    impl FramePacer for MockPacer {
        fn wait_until(&self, deadline: Instant) {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if !remaining.is_zero() {
                thread::sleep(remaining.min(Duration::from_millis(2)));
            }
        }
    }

    struct MockWheelLines(AtomicU32);

    impl MockWheelLines {
        fn new(lines: u32) -> Arc<Self> {
            Arc::new(Self(AtomicU32::new(lines)))
        }
    }

    impl WheelLinesProvider for MockWheelLines {
        fn wheel_lines(&self) -> u32 {
            self.0.load(Ordering::Acquire)
        }
    }

    struct TrackingPacer {
        wait_until_calls: Arc<AtomicUsize>,
        vblank_calls: Arc<AtomicUsize>,
        last_hmonitor: Arc<AtomicUsize>,
        last_phase_offset_us: Arc<AtomicUsize>,
        vblank_succeeds: Arc<AtomicBool>,
    }

    impl FramePacer for TrackingPacer {
        fn wait_until(&self, deadline: Instant) {
            self.wait_until_calls.fetch_add(1, Ordering::AcqRel);
            let remaining = deadline.saturating_duration_since(Instant::now());
            if !remaining.is_zero() {
                thread::sleep(remaining.min(Duration::from_millis(2)));
            }
        }

        fn wait_for_vblank(
            &self,
            hmonitor: usize,
            _last_frame: Instant,
            fallback_deadline: Instant,
            _period: Duration,
            phase_offset: Duration,
            _is_first_frame: bool,
        ) -> bool {
            self.vblank_calls.fetch_add(1, Ordering::AcqRel);
            self.last_hmonitor.store(hmonitor, Ordering::Release);
            self.last_phase_offset_us
                .store(phase_offset.as_micros() as usize, Ordering::Release);
            let remaining = fallback_deadline.saturating_duration_since(Instant::now());
            if !remaining.is_zero() {
                thread::sleep(remaining.min(Duration::from_millis(2)));
            }
            if !self.vblank_succeeds.load(Ordering::Acquire) {
                self.wait_until_calls.fetch_add(1, Ordering::AcqRel);
                return false;
            }
            true
        }
    }

    struct MockRefreshProvider {
        calls: AtomicUsize,
    }

    impl MockRefreshProvider {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                calls: AtomicUsize::new(0),
            })
        }

        fn call_count(&self) -> usize {
            self.calls.load(Ordering::Acquire)
        }
    }

    impl DisplayRefreshProvider for MockRefreshProvider {
        fn refresh_hz_at_point(&self, x: i32, _y: i32) -> Option<u32> {
            self.calls.fetch_add(1, Ordering::AcqRel);
            if x >= 2560 {
                Some(180)
            } else {
                Some(165)
            }
        }

        fn monitor_and_hz_at_point(&self, x: i32, y: i32) -> Option<(usize, u32)> {
            let hz = self.refresh_hz_at_point(x, y)?;
            let hmon = if x >= 2560 { 0x2000 } else { 0x1000 };
            Some((hmon, hz))
        }
    }

    #[test]
    fn emits_vertical_scroll_and_cancels_when_cursor_leaves_target() {
        let emitter = MockEmitter::new();
        let matcher = MockMatcher::new(true);
        let mods = MockModifiers::new();
        let refresh = MockRefreshProvider::new();
        let runtime = ScrollRuntime::new(
            ScrollConfig::default(),
            165,
            emitter.clone(),
            matcher.clone(),
            mods,
            refresh,
            MockWheelLines::new(3),
        );

        runtime.on_vertical_wheel(-120, Instant::now());
        let (v, h) = runtime.step_once(1.0 / 165.0);
        assert!(v < 0);
        assert_eq!(h, 0);
        assert_eq!(emitter.take_all(), vec![(v, 0)]);

        matcher.set(false);
        let (v2, h2) = runtime.step_once(1.0 / 165.0);
        assert_eq!((v2, h2), (0, 0));
        assert!(!runtime.has_active_momentum());
        assert!(emitter.take_all().is_empty());
    }

    #[test]
    fn cancel_modifier_stops_coasting_immediately_in_hook_and_step() {
        let emitter = MockEmitter::new();
        let matcher = MockMatcher::new(true);
        let mods = MockModifiers::new();
        let refresh = MockRefreshProvider::new();
        let runtime = ScrollRuntime::new(
            ScrollConfig::default(),
            165,
            emitter.clone(),
            matcher,
            mods.clone(),
            refresh,
            MockWheelLines::new(3),
        );

        runtime.on_vertical_wheel(120, Instant::now());
        assert!(runtime.should_intercept_at(10, 10));
        assert!(runtime.has_active_momentum());

        mods.set_cancel(true);
        assert!(!runtime.should_intercept_at(10, 10));
        assert!(!runtime.has_active_momentum());

        let emitted = runtime.step_once(1.0 / 165.0);
        assert_eq!(emitted, (0, 0));
        assert!(emitter.take_all().is_empty());
    }

    #[test]
    fn shift_cancels_vertical_coast_but_allows_shift_horizontal_coast() {
        let emitter = MockEmitter::new();
        let matcher = MockMatcher::new(true);
        let mods = MockModifiers::new();
        let refresh = MockRefreshProvider::new();
        let runtime = ScrollRuntime::new(
            ScrollConfig::default(),
            165,
            emitter.clone(),
            matcher,
            mods.clone(),
            refresh,
            MockWheelLines::new(3),
        );

        runtime.on_vertical_wheel(-120, Instant::now());
        mods.set_shift(true);
        let (v, h) = runtime.step_once(1.0 / 165.0);
        assert_eq!((v, h), (0, 0));
        assert!(!runtime.has_active_momentum());

        runtime.on_vertical_wheel(-120, Instant::now());
        let (v2, h2) = runtime.step_once(1.0 / 165.0);
        assert_eq!(v2, 0);
        assert!(h2 > 0);
        assert_eq!(emitter.take_all(), vec![(0, h2)]);
    }

    #[test]
    fn run_loop_emits_frames_and_stops_cleanly() {
        let emitter = MockEmitter::new();
        let matcher = MockMatcher::new(true);
        let mods = MockModifiers::new();
        let refresh = MockRefreshProvider::new();
        let runtime = ScrollRuntime::new(
            ScrollConfig::default(),
            165,
            emitter.clone(),
            matcher,
            mods,
            refresh,
            MockWheelLines::new(3),
        );

        let loop_runtime = Arc::clone(&runtime);
        let handle = thread::spawn(move || {
            let pacer = MockPacer;
            loop_runtime.run_loop(&pacer);
        });

        runtime.on_vertical_wheel(-120, Instant::now());
        thread::sleep(Duration::from_millis(30));
        runtime.stop();
        handle.join().expect("worker thread should exit cleanly");

        let emitted = emitter.take_all();
        assert!(!emitted.is_empty());
        assert!(emitted.iter().all(|(v, h)| *v <= 0 && *h == 0));
    }

    #[test]
    fn should_cancel_on_click_skips_target_lookup_when_idle() {
        let emitter = MockEmitter::new();
        let matcher = MockMatcher::new(true);
        let mods = MockModifiers::new();
        let refresh = MockRefreshProvider::new();
        let runtime = ScrollRuntime::new(
            ScrollConfig::default(),
            165,
            emitter,
            matcher.clone(),
            mods,
            refresh,
            MockWheelLines::new(3),
        );

        assert!(!runtime.should_cancel_on_click_at(10, 10));
        assert_eq!(matcher.call_count(), 0);

        runtime.on_vertical_wheel(120, Instant::now());
        assert!(runtime.should_cancel_on_click_at(10, 10));
        assert_eq!(matcher.call_count(), 1);
    }

    #[test]
    fn horizontal_wheel_and_click_cancel_work_properly() {
        let emitter = MockEmitter::new();
        let matcher = MockMatcher::new(true);
        let mods = MockModifiers::new();
        let refresh = MockRefreshProvider::new();
        let runtime = ScrollRuntime::new(
            ScrollConfig::default(),
            165,
            emitter.clone(),
            matcher,
            mods,
            refresh,
            MockWheelLines::new(3),
        );

        runtime.on_horizontal_wheel(120, Instant::now());
        let (v, h) = runtime.step_once(1.0 / 165.0);
        assert_eq!(v, 0);
        assert!(h > 0);
        assert_eq!(emitter.take_all(), vec![(0, h)]);

        assert!(runtime.should_cancel_on_click_at(10, 10));
        runtime.on_cancel_momentum();
        assert!(!runtime.has_active_momentum());
        assert_eq!(runtime.step_once(1.0 / 165.0), (0, 0));
    }

    #[test]
    fn per_monitor_refresh_switches_in_auto_mode_and_respects_override() {
        let emitter = MockEmitter::new();
        let matcher = MockMatcher::new(true);
        let mods = MockModifiers::new();
        let refresh = MockRefreshProvider::new();
        let runtime = ScrollRuntime::new(
            ScrollConfig::default(),
            165,
            emitter,
            matcher,
            mods,
            refresh.clone(),
            MockWheelLines::new(3),
        );

        assert_eq!(runtime.effective_hz(), 165);
        runtime.update_detected_hz_at(2800, 500);
        assert_eq!(runtime.effective_hz(), 180);
        assert_eq!(runtime.active_hmonitor(), 0x2000);
        assert_eq!(refresh.call_count(), 1);

        runtime.update_detected_hz_at(400, 500);
        assert_eq!(runtime.effective_hz(), 165);
        assert_eq!(runtime.active_hmonitor(), 0x1000);
        assert_eq!(refresh.call_count(), 2);

        let mut pinned = ScrollConfig::default();
        pinned.target_hz = 120;
        runtime.update_config(pinned);
        runtime.update_detected_hz_at(2800, 500);
        assert_eq!(runtime.effective_hz(), 120);
        assert_eq!(runtime.active_hmonitor(), 0x2000);
        assert_eq!(refresh.call_count(), 3);

        let mut auto_cfg = ScrollConfig::default();
        auto_cfg.target_hz = 0;
        runtime.update_config(auto_cfg);
        runtime.update_detected_hz_at(2800, 500);
        assert_eq!(runtime.effective_hz(), 180);
        assert_eq!(refresh.call_count(), 4);
    }

    #[test]
    fn vsync_toggle_and_fallback_route_pacer_calls() {
        let emitter = MockEmitter::new();
        let matcher = MockMatcher::new(true);
        let mods = MockModifiers::new();
        let refresh = MockRefreshProvider::new();
        let mut cfg = ScrollConfig::default();
        cfg.vsync_lock = true;
        let runtime = ScrollRuntime::new(
            cfg.clone(),
            165,
            emitter.clone(),
            matcher,
            mods,
            refresh,
            MockWheelLines::new(3),
        );
        runtime.set_active_hmonitor(0x1234);

        let wait_until_calls = Arc::new(AtomicUsize::new(0));
        let vblank_calls = Arc::new(AtomicUsize::new(0));
        let last_hmonitor = Arc::new(AtomicUsize::new(0));
        let last_phase_offset_us = Arc::new(AtomicUsize::new(0));
        let vblank_succeeds = Arc::new(AtomicBool::new(true));

        let pacer = TrackingPacer {
            wait_until_calls: Arc::clone(&wait_until_calls),
            vblank_calls: Arc::clone(&vblank_calls),
            last_hmonitor: Arc::clone(&last_hmonitor),
            last_phase_offset_us: Arc::clone(&last_phase_offset_us),
            vblank_succeeds: Arc::clone(&vblank_succeeds),
        };

        let loop_runtime = Arc::clone(&runtime);
        let handle = thread::spawn(move || {
            loop_runtime.run_loop(&pacer);
        });

        runtime.on_vertical_wheel(-120, Instant::now());
        thread::sleep(Duration::from_millis(25));
        assert!(vblank_calls.load(Ordering::Acquire) > 0);
        assert_eq!(last_hmonitor.load(Ordering::Acquire), 0x1234);
        let expected_offset_us = Duration::from_nanos(frame_period_ns(165))
            .mul_f64(cfg.vblank_phase_ratio)
            .as_micros() as usize;
        assert_eq!(last_phase_offset_us.load(Ordering::Acquire), expected_offset_us);
        assert_eq!(wait_until_calls.load(Ordering::Acquire), 0);

        vblank_succeeds.store(false, Ordering::Release);
        runtime.on_vertical_wheel(-120, Instant::now());
        thread::sleep(Duration::from_millis(25));
        assert!(wait_until_calls.load(Ordering::Acquire) > 0);

        let prev_vblank = vblank_calls.load(Ordering::Acquire);
        let prev_wait = wait_until_calls.load(Ordering::Acquire);
        let mut disabled_vsync = cfg;
        disabled_vsync.vsync_lock = false;
        runtime.update_config(disabled_vsync);
        runtime.on_vertical_wheel(-120, Instant::now());
        thread::sleep(Duration::from_millis(25));
        assert_eq!(vblank_calls.load(Ordering::Acquire), prev_vblank);
        assert!(wait_until_calls.load(Ordering::Acquire) > prev_wait);

        runtime.stop();
        handle.join().expect("worker thread should exit cleanly");
        assert!(!emitter.take_all().is_empty());
    }

    #[test]
    fn vblank_phase_offset_scales_with_period_and_clamps_ratio() {
        let p165 = Duration::from_nanos(frame_period_ns(165));
        assert_eq!(vblank_phase_offset(0.0, p165), Duration::ZERO);
        assert_eq!(vblank_phase_offset(-0.5, p165), Duration::ZERO);
        assert_eq!(vblank_phase_offset(f64::NAN, p165), Duration::ZERO);
        assert_eq!(vblank_phase_offset(0.78, p165), p165.mul_f64(0.78));
        assert_eq!(vblank_phase_offset(0.85, p165), p165.mul_f64(0.85));
        assert_eq!(
            vblank_phase_offset(1.2, p165),
            p165.mul_f64(MAX_VBLANK_PHASE_RATIO)
        );

        let p360 = Duration::from_nanos(frame_period_ns(360));
        assert_eq!(vblank_phase_offset(0.78, p360), p360.mul_f64(0.78));
        assert_eq!(
            vblank_phase_offset(0.95, p360),
            p360.mul_f64(MAX_VBLANK_PHASE_RATIO)
        );
    }

    #[test]
    fn vblank_loop_uses_constant_period_dt_despite_wake_jitter() {
        struct JitteryVBlankPacer {
            step: AtomicUsize,
            runtime: Arc<ScrollRuntime>,
        }

        impl FramePacer for JitteryVBlankPacer {
            fn wait_until(&self, _deadline: Instant) {}

            fn wait_for_vblank(
                &self,
                _hmonitor: usize,
                last_frame: Instant,
                _fallback_deadline: Instant,
                period: Duration,
                _phase_offset: Duration,
                is_first_frame: bool,
            ) -> bool {
                let idx = self.step.fetch_add(1, Ordering::AcqRel);
                if idx == 0 {
                    assert!(is_first_frame);
                } else {
                    assert!(!is_first_frame);
                }
                if idx >= 12 {
                    self.runtime.stop();
                    return true;
                }
                let jitter_target = if idx == 0 {
                    period.mul_f64(0.2)
                } else if idx == 6 {
                    period.mul_f64(1.8)
                } else if idx % 2 == 0 {
                    period.mul_f64(0.85)
                } else {
                    period.mul_f64(1.15)
                };
                let deadline = last_frame + jitter_target;
                while Instant::now() < deadline {
                    core::hint::spin_loop();
                }
                true
            }
        }

        let emitter = MockEmitter::new();
        let matcher = MockMatcher::new(true);
        let mods = MockModifiers::new();
        let refresh = MockRefreshProvider::new();
        let mut cfg = ScrollConfig::default();
        cfg.vsync_lock = true;
        cfg.friction = 10.0;
        cfg.step_multiplier = 2.0;
        cfg.max_velocity = 200_000.0;
        cfg.stop_velocity = 0.1;
        cfg.accel_window_ms = 0.0;
        cfg.attack_ms = 0.0;

        let runtime = ScrollRuntime::new(
            cfg.clone(),
            165,
            emitter.clone(),
            matcher,
            mods,
            refresh,
            MockWheelLines::new(3),
        );
        runtime.set_active_hmonitor(0x1234);

        let loop_runtime = Arc::clone(&runtime);
        let pacer = JitteryVBlankPacer {
            step: AtomicUsize::new(0),
            runtime: Arc::clone(&runtime),
        };
        let handle = thread::spawn(move || {
            loop_runtime.run_loop(&pacer);
        });

        runtime.on_vertical_wheel(-120, Instant::now());
        handle.join().expect("worker thread should exit cleanly");

        let emitted: Vec<i32> = emitter.take_all().into_iter().map(|(v, _)| v.abs()).collect();
        assert_eq!(emitted.len(), 12);

        let mut expected_engine = crate::physics::ScrollEngine::default();
        expected_engine.ingest_vertical_with_wheel_lines(-120, false, Instant::now(), &cfg, 3);
        let period_secs = Duration::from_nanos(frame_period_ns(165)).as_secs_f64();
        let mut expected_normal = Vec::new();
        for _ in 0..6 {
            let (v, _) = expected_engine.step_with_wheel_lines(period_secs, &cfg, 3);
            expected_normal.push(v.abs());
        }
        assert_eq!(&emitted[..6], &expected_normal[..]);
        for pair in emitted[..6].windows(2) {
            assert!(
                pair[1] <= pair[0],
                "expected smooth non increasing deltas, got {:?}",
                &emitted[..6]
            );
        }
        assert!(
            emitted[6] > emitted[5],
            "expected skipped vblank catch up delta, got {:?}",
            emitted
        );
    }

    #[test]
    fn each_app_scrolls_with_its_own_settings() {
        let mut config = ScrollConfig {
            attack_ms: 0.0,
            ..ScrollConfig::default()
        };
        config.update_settings_for(Some("reversed.exe"), |settings| {
            settings.invert_vertical = true;
            settings.step_multiplier *= 2.0;
        });
        let matcher = MockMatcher::new(true);
        let runtime = ScrollRuntime::new(
            config,
            60,
            MockEmitter::new(),
            matcher.clone(),
            MockModifiers::new(),
            MockRefreshProvider::new(),
            MockWheelLines::new(3),
        );
        let scroll = |profile: Option<usize>| {
            *matcher.profile.lock().unwrap() = profile;
            assert!(runtime.should_intercept_at(0, 0));
            runtime.on_vertical_wheel(120, Instant::now());
            runtime.step_once(0.01).0
        };

        let shared = scroll(None);
        let own = scroll(Some(0));
        assert!(shared > 0);
        assert!((own + shared * 2).abs() <= 1, "shared {shared} own {own}");

        *matcher.profile.lock().unwrap() = None;
        assert_eq!(runtime.step_once(0.01), (0, 0));
        assert!(!runtime.has_active_momentum());
        assert_eq!(scroll(Some(99)), shared);
    }
}
