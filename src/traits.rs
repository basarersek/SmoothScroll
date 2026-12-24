use std::time::{Duration, Instant};

pub trait ScrollEmitter: Send + Sync {
    fn emit_scroll(&self, vertical_delta: i32, horizontal_delta: i32);
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TargetApp {
    pub profile: Option<usize>,
}

pub trait TargetWindowMatcher: Send + Sync {
    fn target_at_point(&self, x: i32, y: i32) -> Option<TargetApp>;
    fn target_at_cursor(&self) -> Option<TargetApp>;
    fn invalidate_cache(&self);
}

pub trait ModifierStateProvider: Send + Sync {
    fn is_shift_down(&self) -> bool;
    fn is_cancel_modifier_down(&self) -> bool;
}

pub trait FramePacer: Send {
    fn wait_until(&self, deadline: Instant);

    fn wait_for_vblank(
        &self,
        _hmonitor: usize,
        _last_frame: Instant,
        fallback_deadline: Instant,
        _period: Duration,
        _phase_offset: Duration,
        _is_first_frame: bool,
    ) -> bool {
        self.wait_until(fallback_deadline);
        false
    }
}

pub trait DisplayRefreshProvider: Send + Sync {
    fn refresh_hz_at_point(&self, x: i32, y: i32) -> Option<u32>;

    fn monitor_and_hz_at_point(&self, x: i32, y: i32) -> Option<(usize, u32)> {
        self.refresh_hz_at_point(x, y).map(|hz| (0, hz))
    }
}

pub trait WheelLinesProvider: Send + Sync {
    fn wheel_lines(&self) -> u32;
}
