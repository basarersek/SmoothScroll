use std::time::Instant;

pub trait ScrollEmitter: Send + Sync {
    fn emit_scroll(&self, vertical_delta: i32, horizontal_delta: i32);
}

pub trait TargetWindowMatcher: Send + Sync {
    fn is_target_at_point(&self, x: i32, y: i32) -> bool;
    fn is_target_at_cursor(&self) -> bool;
    fn invalidate_cache(&self);
}

pub trait ModifierStateProvider: Send + Sync {
    fn is_shift_down(&self) -> bool;
    fn is_cancel_modifier_down(&self) -> bool;
}

pub trait FramePacer: Send {
    fn wait_until(&self, deadline: Instant);
}

pub trait DisplayRefreshProvider: Send + Sync {
    fn refresh_hz_at_point(&self, x: i32, y: i32) -> Option<u32>;
}
