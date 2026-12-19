use std::time::Instant;

use crate::config::ScrollConfig;

#[derive(Debug, Clone, Default)]
pub struct AxisPhysics {
    velocity: f64,
    remainder: f64,
    last_tick_time: Option<Instant>,
    last_direction: i8,
}

impl AxisPhysics {
    #[cfg(test)]
    pub fn velocity(&self) -> f64 {
        self.velocity
    }

    pub fn is_active(&self) -> bool {
        self.velocity != 0.0
    }

    pub fn reset(&mut self) {
        self.velocity = 0.0;
        self.remainder = 0.0;
        self.last_tick_time = None;
        self.last_direction = 0;
    }

    pub fn on_impulse(
        &mut self,
        raw_delta: i32,
        step_multiplier: f64,
        now: Instant,
        config: &ScrollConfig,
    ) {
        if raw_delta == 0 {
            return;
        }

        let opposing = (raw_delta > 0 && self.velocity < 0.0)
            || (raw_delta < 0 && self.velocity > 0.0);
        if opposing {
            self.velocity = 0.0;
            self.remainder = 0.0;
            self.last_tick_time = None;
            self.last_direction = 0;
        }

        let direction = raw_delta.signum() as i8;
        let mut accel_multiplier = 1.0_f64;

        if raw_delta.abs() >= config.accel_min_raw_delta && config.accel_window_ms > 0.0 {
            if let Some(prev_time) = self.last_tick_time {
                if self.last_direction == direction {
                    let elapsed_ms =
                        now.saturating_duration_since(prev_time).as_secs_f64() * 1000.0;
                    if elapsed_ms < config.accel_window_ms {
                        let ratio = ((config.accel_window_ms - elapsed_ms)
                            / config.accel_window_ms)
                            .clamp(0.0, 1.0);
                        accel_multiplier = 1.0
                            + (config.accel_max_multiplier - 1.0)
                                * ratio.powf(config.accel_exponent);
                    }
                }
            }
        }

        self.last_tick_time = Some(now);
        self.last_direction = direction;

        let target_distance = (raw_delta as f64) * step_multiplier * accel_multiplier;
        let added_velocity = target_distance * config.friction;
        self.velocity =
            (self.velocity + added_velocity).clamp(-config.max_velocity, config.max_velocity);
    }

    pub fn step(&mut self, dt: f64, config: &ScrollConfig) -> i32 {
        if dt <= 0.0 || self.velocity == 0.0 {
            return 0;
        }

        let decay = (-config.friction * dt).exp();
        let delta_s = self.velocity * (1.0 - decay) / config.friction;
        self.velocity *= decay;

        self.remainder += delta_s;
        let emit = self.remainder.trunc() as i32;
        self.remainder -= emit as f64;

        if self.velocity.abs() < config.stop_velocity {
            self.velocity = 0.0;
            self.remainder = 0.0;
        }

        emit
    }
}

#[derive(Debug, Clone, Default)]
pub struct ScrollEngine {
    vertical: AxisPhysics,
    horizontal: AxisPhysics,
}

impl ScrollEngine {
    pub fn ingest_vertical(
        &mut self,
        raw_delta: i32,
        shift_held: bool,
        now: Instant,
        config: &ScrollConfig,
    ) {
        if raw_delta == 0 {
            return;
        }

        if shift_held && config.shift_horizontal_enabled {
            let base = raw_delta.saturating_neg();
            let directed = if config.invert_shift_horizontal {
                base.saturating_neg()
            } else {
                base
            };
            self.horizontal.on_impulse(
                directed,
                config.horizontal_step_multiplier,
                now,
                config,
            );
        } else {
            let directed = if config.invert_vertical {
                raw_delta.saturating_neg()
            } else {
                raw_delta
            };
            self.vertical
                .on_impulse(directed, config.step_multiplier, now, config);
        }
    }

    pub fn ingest_horizontal(&mut self, raw_delta: i32, now: Instant, config: &ScrollConfig) {
        if raw_delta == 0 {
            return;
        }
        let directed = if config.invert_horizontal {
            raw_delta.saturating_neg()
        } else {
            raw_delta
        };
        self.horizontal
            .on_impulse(directed, config.horizontal_step_multiplier, now, config);
    }

    pub fn step(&mut self, dt: f64, config: &ScrollConfig) -> (i32, i32) {
        let v = self.vertical.step(dt, config);
        let h = self.horizontal.step(dt, config);
        (v, h)
    }

    pub fn cancel_all(&mut self) {
        self.vertical.reset();
        self.horizontal.reset();
    }

    pub fn cancel_vertical(&mut self) {
        self.vertical.reset();
    }

    pub fn has_active_momentum(&self) -> bool {
        self.vertical.is_active() || self.horizontal.is_active()
    }

    pub fn has_vertical_momentum(&self) -> bool {
        self.vertical.is_active()
    }

    #[cfg(test)]
    pub fn has_horizontal_momentum(&self) -> bool {
        self.horizontal.is_active()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn total_emitted_over_seconds(hz: u32, seconds: f64, config: &ScrollConfig) -> i32 {
        let mut axis = AxisPhysics::default();
        let t0 = Instant::now();
        axis.on_impulse(120, config.step_multiplier, t0, config);
        let dt = 1.0 / hz as f64;
        let frames = (seconds * hz as f64).round() as usize;
        let mut sum = 0;
        for _ in 0..frames {
            sum += axis.step(dt, config);
        }
        sum
    }

    #[test]
    fn framerate_independence_across_refresh_rates() {
        let mut cfg = ScrollConfig::default();
        cfg.stop_velocity = 0.5;
        let total_60 = total_emitted_over_seconds(60, 2.0, &cfg);
        let total_165 = total_emitted_over_seconds(165, 2.0, &cfg);
        let total_240 = total_emitted_over_seconds(240, 2.0, &cfg);

        assert!((total_60 - total_165).abs() <= 2);
        assert!((total_165 - total_240).abs() <= 2);
        let expected = (120.0 * cfg.step_multiplier).round() as i32;
        assert!((total_165 - expected).abs() <= 2);
    }

    #[test]
    fn instant_direction_reversal_zeros_previous_momentum() {
        let cfg = ScrollConfig::default();
        let mut axis = AxisPhysics::default();
        let t0 = Instant::now();
        axis.on_impulse(120, cfg.step_multiplier, t0, &cfg);
        assert!(axis.velocity() > 0.0);

        axis.on_impulse(-120, cfg.step_multiplier, t0 + Duration::from_millis(20), &cfg);
        let expected_neg = -120.0 * cfg.step_multiplier * cfg.friction;
        assert!((axis.velocity() - expected_neg).abs() < 1e-6);
    }

    #[test]
    fn flick_acceleration_scales_with_rapid_same_direction_ticks() {
        let cfg = ScrollConfig::default();
        let t0 = Instant::now();

        let mut slow = AxisPhysics::default();
        slow.on_impulse(120, cfg.step_multiplier, t0, &cfg);
        slow.on_impulse(
            120,
            cfg.step_multiplier,
            t0 + Duration::from_millis(300),
            &cfg,
        );

        let mut fast = AxisPhysics::default();
        fast.on_impulse(120, cfg.step_multiplier, t0, &cfg);
        fast.on_impulse(
            120,
            cfg.step_multiplier,
            t0 + Duration::from_millis(30),
            &cfg,
        );

        assert!(fast.velocity() > slow.velocity());
    }

    #[test]
    fn sub_threshold_raw_delta_does_not_trigger_acceleration() {
        let mut cfg = ScrollConfig::default();
        cfg.accel_min_raw_delta = 60;
        let t0 = Instant::now();

        let mut axis = AxisPhysics::default();
        axis.on_impulse(30, cfg.step_multiplier, t0, &cfg);
        let after_first = axis.velocity();
        axis.on_impulse(
            30,
            cfg.step_multiplier,
            t0 + Duration::from_millis(20),
            &cfg,
        );
        let expected = after_first + 30.0 * cfg.step_multiplier * cfg.friction;
        assert!((axis.velocity() - expected).abs() < 1e-6);
    }

    #[test]
    fn velocity_is_capped_and_stops_cleanly() {
        let mut cfg = ScrollConfig::default();
        cfg.max_velocity = 500.0;
        cfg.stop_velocity = 50.0;
        let t0 = Instant::now();

        let mut axis = AxisPhysics::default();
        for i in 0..20 {
            axis.on_impulse(
                120,
                cfg.step_multiplier,
                t0 + Duration::from_millis(i * 10),
                &cfg,
            );
        }
        assert_eq!(axis.velocity(), 500.0);

        for _ in 0..200 {
            axis.step(1.0 / 165.0, &cfg);
        }
        assert!(!axis.is_active());
        assert_eq!(axis.velocity(), 0.0);
    }

    #[test]
    fn shift_vertical_routes_to_horizontal_with_default_inversion() {
        let cfg = ScrollConfig::default();
        let mut engine = ScrollEngine::default();
        let t0 = Instant::now();

        engine.ingest_vertical(-120, true, t0, &cfg);
        assert!(!engine.has_vertical_momentum());
        assert!(engine.has_horizontal_momentum());

        let (v, h) = engine.step(1.0 / 60.0, &cfg);
        assert_eq!(v, 0);
        assert!(h > 0);
    }

    #[test]
    fn invert_flags_flip_axis_directions() {
        let mut cfg = ScrollConfig::default();
        cfg.invert_vertical = true;
        cfg.invert_horizontal = true;
        cfg.invert_shift_horizontal = true;
        let t0 = Instant::now();

        let mut engine = ScrollEngine::default();
        engine.ingest_vertical(120, false, t0, &cfg);
        let (v, _) = engine.step(1.0 / 60.0, &cfg);
        assert!(v < 0);

        engine.cancel_all();
        engine.ingest_horizontal(120, t0, &cfg);
        let (_, h) = engine.step(1.0 / 60.0, &cfg);
        assert!(h < 0);

        engine.cancel_all();
        engine.ingest_vertical(-120, true, t0, &cfg);
        let (_, h_shift) = engine.step(1.0 / 60.0, &cfg);
        assert!(h_shift < 0);
    }
}
