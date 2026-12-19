use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::config::ScrollConfig;
use crate::physics::ScrollEngine;
use crate::traits::{FramePacer, ModifierStateProvider, ScrollEmitter, TargetWindowMatcher};

const MIN_FRAME_DT_SECS: f64 = 0.0001;
const MAX_FRAME_DT_SECS: f64 = 0.05;
const NANOS_PER_SECOND: u64 = 1_000_000_000;

struct RuntimeState {
    engine: ScrollEngine,
    config: ScrollConfig,
    detected_hz: u32,
}

pub struct ScrollRuntime {
    enabled: AtomicBool,
    cancel_on_click: AtomicBool,
    has_momentum: AtomicBool,
    stop_flag: AtomicBool,
    state: Mutex<RuntimeState>,
    wake_cv: Condvar,
    emitter: Arc<dyn ScrollEmitter>,
    matcher: Arc<dyn TargetWindowMatcher>,
    modifiers: Arc<dyn ModifierStateProvider>,
}

impl ScrollRuntime {
    pub fn new(
        config: ScrollConfig,
        detected_hz: u32,
        emitter: Arc<dyn ScrollEmitter>,
        matcher: Arc<dyn TargetWindowMatcher>,
        modifiers: Arc<dyn ModifierStateProvider>,
    ) -> Arc<Self> {
        let enabled = config.enabled;
        let cancel_on_click = config.cancel_on_click;
        Arc::new(Self {
            enabled: AtomicBool::new(enabled),
            cancel_on_click: AtomicBool::new(cancel_on_click),
            has_momentum: AtomicBool::new(false),
            stop_flag: AtomicBool::new(false),
            state: Mutex::new(RuntimeState {
                engine: ScrollEngine::default(),
                config,
                detected_hz,
            }),
            wake_cv: Condvar::new(),
            emitter,
            matcher,
            modifiers,
        })
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    pub fn toggle_enabled(&self) -> bool {
        let previous = self.enabled.fetch_xor(true, Ordering::AcqRel);
        let next = !previous;
        if !next {
            self.on_cancel_momentum();
        }
        next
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
        {
            let mut guard = match self.state.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if !new_config.enabled {
                guard.engine.cancel_all();
                self.has_momentum.store(false, Ordering::Release);
            }
            guard.config = new_config;
        }
        self.matcher.invalidate_cache();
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
        self.matcher.is_target_at_point(x, y)
    }

    pub fn should_cancel_on_click_at(&self, x: i32, y: i32) -> bool {
        self.has_momentum.load(Ordering::Acquire)
            && self.is_enabled()
            && self.cancel_on_click.load(Ordering::Acquire)
            && self.matcher.is_target_at_point(x, y)
    }

    pub fn on_vertical_wheel(&self, raw_delta: i32, now: Instant) {
        let shift_held = self.modifiers.is_shift_down();
        {
            let mut guard = match self.state.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            let cfg = guard.config.clone();
            guard.engine.ingest_vertical(raw_delta, shift_held, now, &cfg);
            self.has_momentum
                .store(guard.engine.has_active_momentum(), Ordering::Release);
        }
        self.wake_cv.notify_one();
    }

    pub fn on_horizontal_wheel(&self, raw_delta: i32, now: Instant) {
        {
            let mut guard = match self.state.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            let cfg = guard.config.clone();
            guard.engine.ingest_horizontal(raw_delta, now, &cfg);
            self.has_momentum
                .store(guard.engine.has_active_momentum(), Ordering::Release);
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

    #[cfg(test)]
    pub fn has_active_momentum(&self) -> bool {
        self.has_momentum.load(Ordering::Acquire)
    }

    pub fn step_once(&self, dt: f64) -> (i32, i32) {
        let enabled = self.is_enabled();
        let cancel_modifier = self.modifiers.is_cancel_modifier_down();
        let over_target = self.matcher.is_target_at_cursor();
        let shift_down = self.modifiers.is_shift_down();

        let (v_emit, h_emit) = {
            let mut guard = match self.state.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if !enabled || cancel_modifier || !over_target {
                guard.engine.cancel_all();
                self.has_momentum.store(false, Ordering::Release);
                return (0, 0);
            }
            let cfg = guard.config.clone();
            let (mut v, h) = guard.engine.step(dt, &cfg);
            if shift_down && (v != 0 || guard.engine.has_vertical_momentum()) {
                guard.engine.cancel_vertical();
                v = 0;
            }
            self.has_momentum
                .store(guard.engine.has_active_momentum(), Ordering::Release);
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
            let period_ns = {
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
                frame_period_ns(guard.config.resolve_hz(guard.detected_hz))
            };

            let mut last_frame = Instant::now();
            let mut period = Duration::from_nanos(period_ns);
            let mut next_deadline = last_frame + period;

            loop {
                pacer.wait_until(next_deadline);
                if self.stop_flag.load(Ordering::Acquire) {
                    return;
                }

                let now = Instant::now();
                let dt = now
                    .saturating_duration_since(last_frame)
                    .as_secs_f64()
                    .clamp(MIN_FRAME_DT_SECS, MAX_FRAME_DT_SECS);
                last_frame = now;

                self.step_once(dt);

                let (still_active, next_period_ns) = {
                    let guard = match self.state.lock() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    (
                        guard.engine.has_active_momentum(),
                        frame_period_ns(guard.config.resolve_hz(guard.detected_hz)),
                    )
                };

                if !still_active {
                    break;
                }

                period = Duration::from_nanos(next_period_ns);
                next_deadline += period;
                if now > next_deadline + period * 2 {
                    next_deadline = now + period;
                }
            }
        }
    }
}

fn frame_period_ns(hz: u32) -> u64 {
    NANOS_PER_SECOND / (hz.max(1) as u64)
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
        calls: AtomicUsize,
    }

    impl MockMatcher {
        fn new(initial: bool) -> Arc<Self> {
            Arc::new(Self {
                matched: AtomicBool::new(initial),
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
        fn is_target_at_point(&self, _x: i32, _y: i32) -> bool {
            self.calls.fetch_add(1, Ordering::AcqRel);
            self.matched.load(Ordering::Acquire)
        }

        fn is_target_at_cursor(&self) -> bool {
            self.calls.fetch_add(1, Ordering::AcqRel);
            self.matched.load(Ordering::Acquire)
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

    #[test]
    fn emits_vertical_scroll_and_cancels_when_cursor_leaves_target() {
        let emitter = MockEmitter::new();
        let matcher = MockMatcher::new(true);
        let mods = MockModifiers::new();
        let runtime = ScrollRuntime::new(
            ScrollConfig::default(),
            165,
            emitter.clone(),
            matcher.clone(),
            mods,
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
        let runtime = ScrollRuntime::new(
            ScrollConfig::default(),
            165,
            emitter.clone(),
            matcher,
            mods.clone(),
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
        let runtime = ScrollRuntime::new(
            ScrollConfig::default(),
            165,
            emitter.clone(),
            matcher,
            mods.clone(),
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
        let runtime = ScrollRuntime::new(
            ScrollConfig::default(),
            165,
            emitter.clone(),
            matcher,
            mods,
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
        let runtime = ScrollRuntime::new(
            ScrollConfig::default(),
            165,
            emitter,
            matcher.clone(),
            mods,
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
        let runtime = ScrollRuntime::new(
            ScrollConfig::default(),
            165,
            emitter.clone(),
            matcher,
            mods,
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
}
