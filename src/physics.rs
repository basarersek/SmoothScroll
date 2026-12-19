use std::time::Instant;

use crate::config::ScrollConfig;

const DEFAULT_WHEEL_LINES: u32 = 3;
const MIN_WHEEL_LINES: u32 = 1;
const MAX_WHEEL_LINES: u32 = 100;

fn wheel_scale(config: &ScrollConfig, wheel_lines: u32) -> f64 {
    if config.normalize_wheel_lines {
        (DEFAULT_WHEEL_LINES as f64)
            / (wheel_lines.clamp(MIN_WHEEL_LINES, MAX_WHEEL_LINES) as f64)
    } else {
        1.0
    }
}

#[derive(Debug, Clone, Default)]
pub struct AxisPhysics {
    velocity: f64,
    impulse_bank: f64,
    remainder: f64,
    last_tick_time: Option<Instant>,
    last_direction: i8,
}

impl AxisPhysics {
    #[cfg(test)]
    pub fn velocity(&self) -> f64 {
        self.velocity
    }

    #[cfg(test)]
    pub fn impulse_bank(&self) -> f64 {
        self.impulse_bank
    }

    pub fn is_active(&self) -> bool {
        self.velocity != 0.0 || self.impulse_bank != 0.0
    }

    pub fn reset(&mut self) {
        self.velocity = 0.0;
        self.impulse_bank = 0.0;
        self.remainder = 0.0;
        self.last_tick_time = None;
        self.last_direction = 0;
    }

    #[cfg(test)]
    pub fn on_impulse(
        &mut self,
        raw_delta: i32,
        step_multiplier: f64,
        now: Instant,
        config: &ScrollConfig,
    ) {
        self.on_impulse_scaled(raw_delta, step_multiplier, 1.0, now, config);
    }

    pub fn on_impulse_scaled(
        &mut self,
        raw_delta: i32,
        step_multiplier: f64,
        scale: f64,
        now: Instant,
        config: &ScrollConfig,
    ) {
        if raw_delta == 0 {
            return;
        }

        let opposing = (raw_delta > 0 && (self.velocity < 0.0 || self.impulse_bank < 0.0))
            || (raw_delta < 0 && (self.velocity > 0.0 || self.impulse_bank > 0.0));
        if opposing {
            self.velocity = 0.0;
            self.impulse_bank = 0.0;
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

        let target_distance = (raw_delta as f64) * (step_multiplier * scale) * accel_multiplier;
        let added_velocity = target_distance * config.friction;
        let max_v = config.max_velocity * scale;
        if config.attack_ms <= 0.0 || config.attack_instant_ratio >= 1.0 {
            self.velocity =
                (self.velocity + self.impulse_bank + added_velocity).clamp(-max_v, max_v);
            self.impulse_bank = 0.0;
        } else {
            let instant_ratio = config.attack_instant_ratio.clamp(0.0, 1.0);
            self.velocity = (self.velocity + added_velocity * instant_ratio).clamp(-max_v, max_v);
            let bank_candidate = self.impulse_bank + added_velocity * (1.0 - instant_ratio);
            let total = (self.velocity + bank_candidate).clamp(-max_v, max_v);
            self.impulse_bank = total - self.velocity;
        }
    }

    #[cfg(test)]
    pub fn step(&mut self, dt: f64, config: &ScrollConfig) -> i32 {
        self.step_scaled(dt, 1.0, config)
    }

    pub fn step_scaled(&mut self, dt: f64, scale: f64, config: &ScrollConfig) -> i32 {
        if dt <= 0.0 || !self.is_active() {
            return 0;
        }

        let max_v = config.max_velocity * scale;
        let f = config.friction;
        let ef = (-f * dt).exp();
        let delta_s = if self.impulse_bank == 0.0 || config.attack_ms <= 0.0 {
            if config.attack_ms <= 0.0 && self.impulse_bank != 0.0 {
                self.velocity = (self.velocity + self.impulse_bank).clamp(-max_v, max_v);
                self.impulse_bank = 0.0;
            }
            let ds = self.velocity * (1.0 - ef) / f;
            self.velocity *= ef;
            ds
        } else {
            let a = 1000.0 / config.attack_ms;
            let v0 = self.velocity;
            let b0 = self.impulse_bank;
            let ds = if (a - f).abs() < 1e-4 {
                self.velocity = ef * (v0 + b0 * f * dt);
                self.impulse_bank = b0 * ef;
                v0 * (1.0 - ef) / f + b0 * (1.0 - ef - f * dt * ef) / f
            } else {
                let ea = (-a * dt).exp();
                let ratio = a / (a - f);
                self.velocity = v0 * ef + b0 * ratio * (ef - ea);
                self.impulse_bank = b0 * ea;
                v0 * (1.0 - ef) / f + b0 * ratio * ((1.0 - ef) / f - (1.0 - ea) / a)
            };
            self.velocity = self.velocity.clamp(-max_v, max_v);
            ds
        };

        self.remainder += delta_s;
        let mut emit = self.remainder.round() as i32;
        if (delta_s > 0.0 && emit < 0) || (delta_s < 0.0 && emit > 0) {
            emit = 0;
        }
        self.remainder -= emit as f64;

        let stop_v = config.stop_velocity * scale;
        if self.velocity.abs() < stop_v && self.impulse_bank.abs() < stop_v {
            self.velocity = 0.0;
            self.impulse_bank = 0.0;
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
    #[cfg(test)]
    pub fn ingest_vertical(
        &mut self,
        raw_delta: i32,
        shift_held: bool,
        now: Instant,
        config: &ScrollConfig,
    ) {
        self.ingest_vertical_with_wheel_lines(
            raw_delta,
            shift_held,
            now,
            config,
            DEFAULT_WHEEL_LINES,
        );
    }

    pub fn ingest_vertical_with_wheel_lines(
        &mut self,
        raw_delta: i32,
        shift_held: bool,
        now: Instant,
        config: &ScrollConfig,
        wheel_lines: u32,
    ) {
        if raw_delta == 0 {
            return;
        }
        let scale = wheel_scale(config, wheel_lines);

        if shift_held && config.shift_horizontal_enabled {
            let base = raw_delta.saturating_neg();
            let directed = if config.invert_shift_horizontal {
                base.saturating_neg()
            } else {
                base
            };
            self.horizontal.on_impulse_scaled(
                directed,
                config.horizontal_step_multiplier,
                scale,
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
                .on_impulse_scaled(directed, config.step_multiplier, scale, now, config);
        }
    }

    #[cfg(test)]
    pub fn ingest_horizontal(&mut self, raw_delta: i32, now: Instant, config: &ScrollConfig) {
        self.ingest_horizontal_with_wheel_lines(raw_delta, now, config, DEFAULT_WHEEL_LINES);
    }

    pub fn ingest_horizontal_with_wheel_lines(
        &mut self,
        raw_delta: i32,
        now: Instant,
        config: &ScrollConfig,
        wheel_lines: u32,
    ) {
        if raw_delta == 0 {
            return;
        }
        let scale = wheel_scale(config, wheel_lines);
        let directed = if config.invert_horizontal {
            raw_delta.saturating_neg()
        } else {
            raw_delta
        };
        self.horizontal.on_impulse_scaled(
            directed,
            config.horizontal_step_multiplier,
            scale,
            now,
            config,
        );
    }

    #[cfg(test)]
    pub fn step(&mut self, dt: f64, config: &ScrollConfig) -> (i32, i32) {
        self.step_with_wheel_lines(dt, config, DEFAULT_WHEEL_LINES)
    }

    pub fn step_with_wheel_lines(
        &mut self,
        dt: f64,
        config: &ScrollConfig,
        wheel_lines: u32,
    ) -> (i32, i32) {
        let scale = wheel_scale(config, wheel_lines);
        let v = self.vertical.step_scaled(dt, scale, config);
        let h = self.horizontal.step_scaled(dt, scale, config);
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
        let total_120 = total_emitted_over_seconds(120, 2.0, &cfg);
        let total_165 = total_emitted_over_seconds(165, 2.0, &cfg);
        let total_180 = total_emitted_over_seconds(180, 2.0, &cfg);
        let total_240 = total_emitted_over_seconds(240, 2.0, &cfg);

        let expected = (120.0 * cfg.step_multiplier).round() as i32;
        assert!((total_60 - expected).abs() <= 2);
        assert!((total_120 - expected).abs() <= 2);
        assert!((total_165 - expected).abs() <= 2);
        assert!((total_180 - expected).abs() <= 2);
        assert!((total_240 - expected).abs() <= 2);
    }

    #[test]
    fn instant_direction_reversal_zeros_previous_momentum() {
        let cfg = ScrollConfig::default();
        let mut axis = AxisPhysics::default();
        let t0 = Instant::now();
        axis.on_impulse(120, cfg.step_multiplier, t0, &cfg);
        assert!(axis.velocity() > 0.0);
        assert!(axis.impulse_bank() > 0.0);

        axis.on_impulse(-120, cfg.step_multiplier, t0 + Duration::from_millis(20), &cfg);
        let expected_neg = -120.0 * cfg.step_multiplier * cfg.friction;
        assert!((axis.velocity() - expected_neg * cfg.attack_instant_ratio).abs() < 1e-6);
        assert!(
            (axis.impulse_bank() - expected_neg * (1.0 - cfg.attack_instant_ratio)).abs() < 1e-6
        );
        assert!(((axis.velocity() + axis.impulse_bank()) - expected_neg).abs() < 1e-6);

        let mut zero_instant_cfg = cfg.clone();
        zero_instant_cfg.attack_instant_ratio = 0.0;
        let mut banked_only = AxisPhysics::default();
        banked_only.on_impulse(120, zero_instant_cfg.step_multiplier, t0, &zero_instant_cfg);
        assert_eq!(banked_only.velocity(), 0.0);
        assert!(banked_only.impulse_bank() > 0.0);
        banked_only.on_impulse(
            -120,
            zero_instant_cfg.step_multiplier,
            t0 + Duration::from_millis(5),
            &zero_instant_cfg,
        );
        let expected_banked = -120.0 * zero_instant_cfg.step_multiplier * zero_instant_cfg.friction;
        assert_eq!(banked_only.velocity(), 0.0);
        assert!((banked_only.impulse_bank() - expected_banked).abs() < 1e-6);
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
        let after_first_total = axis.velocity() + axis.impulse_bank();
        axis.on_impulse(
            30,
            cfg.step_multiplier,
            t0 + Duration::from_millis(20),
            &cfg,
        );
        let expected = after_first_total + 30.0 * cfg.step_multiplier * cfg.friction;
        let actual = axis.velocity() + axis.impulse_bank();
        assert!((actual - expected).abs() < 1e-6);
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

    #[test]
    fn wheel_scroll_lines_normalization_preserves_emitted_pixels() {
        let mut cfg = ScrollConfig::default();
        cfg.step_multiplier = 1.83;
        cfg.friction = 7.2;
        cfg.max_velocity = 4000.0;
        cfg.stop_velocity = 23.0;
        cfg.normalize_wheel_lines = true;

        let dt = 1.0 / 165.0;
        let run_for_lines = |wheel_lines: u32| -> (i32, f64, usize) {
            let mut engine = ScrollEngine::default();
            let t0 = Instant::now();
            engine.ingest_vertical_with_wheel_lines(120, false, t0, &cfg, wheel_lines);
            let mut total_units = 0i32;
            let mut frames = 0usize;
            for _ in 0..400 {
                if !engine.has_active_momentum() {
                    break;
                }
                let (v, _) = engine.step_with_wheel_lines(dt, &cfg, wheel_lines);
                total_units += v;
                frames += 1;
            }
            let pixels = (total_units as f64) * (wheel_lines as f64) * 100.0 / 3.0 / 120.0;
            (total_units, pixels, frames)
        };

        let (u1, p1, f1) = run_for_lines(1);
        let (u3, p3, f3) = run_for_lines(3);
        let (u7, p7, f7) = run_for_lines(7);

        assert!(u1 > u3 && u3 > u7);
        assert!((p1 - p3).abs() < 2.5);
        assert!((p3 - p7).abs() < 2.5);
        assert!((p1 - p7).abs() < 3.0);
        assert_eq!(f1, f3);
        assert_eq!(f3, f7);
    }

    #[test]
    fn attack_envelope_produces_smooth_s_curve_and_conserves_distance() {
        let mut cfg = ScrollConfig::default();
        cfg.friction = 7.2;
        cfg.step_multiplier = 1.83;
        cfg.max_velocity = 4000.0;
        cfg.stop_velocity = 0.5;
        cfg.attack_ms = 20.0;
        cfg.attack_instant_ratio = 0.25;

        let expected = 120.0 * cfg.step_multiplier;
        for hz in [60u32, 120, 165, 180, 240] {
            let total = total_emitted_over_seconds(hz, 2.5, &cfg);
            assert!(
                ((total as f64) - expected).abs() <= 2.0,
                "hz={hz} total={total} expected={expected:.3}"
            );
        }

        let mut axis = AxisPhysics::default();
        axis.on_impulse(120, cfg.step_multiplier, Instant::now(), &cfg);
        let dt = 1.0 / 165.0;
        let mut frames = Vec::with_capacity(12);
        for _ in 0..12 {
            frames.push(axis.step(dt, &cfg));
        }
        println!("SCURVE_165HZ_FIRST_12={frames:?}");
        assert!(frames[0] < frames[1], "expected rising onset: {frames:?}");
        let peak_idx = frames
            .iter()
            .enumerate()
            .max_by_key(|&(_, v)| *v)
            .map(|(i, _)| i)
            .unwrap();
        assert!(peak_idx >= 2, "expected delayed peak: {frames:?}");

        let mut clamped_cfg = cfg.clone();
        clamped_cfg.max_velocity = 500.0;
        let mut clamped = AxisPhysics::default();
        clamped.on_impulse(120, clamped_cfg.step_multiplier, Instant::now(), &clamped_cfg);
        assert!(clamped.velocity().abs() <= 500.0);
        assert!((clamped.velocity() + clamped.impulse_bank()).abs() <= 500.0 + 1e-9);
    }

    #[test]
    fn attack_envelope_degenerate_branch_matches_exact_distance() {
        let mut cfg = ScrollConfig::default();
        cfg.friction = 10.0;
        cfg.attack_ms = 1000.0 / cfg.friction;
        cfg.attack_instant_ratio = 0.25;
        cfg.step_multiplier = 1.83;
        cfg.stop_velocity = 0.2;
        cfg.max_velocity = 20_000.0;

        let mut axis = AxisPhysics::default();
        axis.on_impulse(120, cfg.step_multiplier, Instant::now(), &cfg);
        let dt = 1.0 / 165.0;
        let mut total = 0i32;
        for _ in 0..600 {
            let emitted = axis.step(dt, &cfg);
            assert!(axis.velocity().is_finite());
            assert!(axis.impulse_bank().is_finite());
            total += emitted;
        }
        let expected = 120.0 * cfg.step_multiplier;
        assert!(
            ((total as f64) - expected).abs() <= 2.0,
            "degenerate a=f total={total} expected={expected:.3}"
        );
    }

    #[test]
    fn round_quantization_is_sign_safe_near_half_remainder() {
        let mut cfg = ScrollConfig::default();
        cfg.friction = 7.2;
        cfg.step_multiplier = 1.83;
        cfg.stop_velocity = 0.1;
        cfg.attack_ms = 0.0;

        let mut pos_axis = AxisPhysics::default();
        pos_axis.velocity = 10.0;
        pos_axis.remainder = -0.6;
        let pos_emit = pos_axis.step(1.0 / 180.0, &cfg);
        assert_eq!(pos_emit, 0);

        let mut neg_axis = AxisPhysics::default();
        neg_axis.velocity = -10.0;
        neg_axis.remainder = 0.6;
        let neg_emit = neg_axis.step(1.0 / 180.0, &cfg);
        assert_eq!(neg_emit, 0);

        let mut pos_small = AxisPhysics::default();
        pos_small.velocity = 5.0;
        pos_small.remainder = -0.5;
        assert!(pos_small.step(1.0 / 180.0, &cfg) >= 0);

        let mut neg_small = AxisPhysics::default();
        neg_small.velocity = -5.0;
        neg_small.remainder = 0.5;
        assert!(neg_small.step(1.0 / 180.0, &cfg) <= 0);
    }

    #[test]
    fn single_notch_s_curve_at_180hz_has_max_jump_of_one() {
        let mut cfg = ScrollConfig::default();
        cfg.friction = 7.2;
        cfg.step_multiplier = 1.83;
        cfg.max_velocity = 4000.0;
        cfg.stop_velocity = 23.0;
        cfg.attack_ms = 20.0;
        cfg.attack_instant_ratio = 0.25;

        let mut axis = AxisPhysics::default();
        axis.on_impulse(120, cfg.step_multiplier, Instant::now(), &cfg);
        let dt = 1.0 / 180.0;
        let mut frames = Vec::new();
        for _ in 0..120 {
            if !axis.is_active() {
                break;
            }
            frames.push(axis.step(dt, &cfg));
        }
        let first_15: Vec<i32> = frames.iter().copied().take(15).collect();
        println!("SCURVE_180HZ_FIRST_15={first_15:?}");
        let max_jump = frames
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .max()
            .unwrap_or(0);
        assert!(
            max_jump <= 1,
            "expected max frame jump <= 1 at 180Hz, got {max_jump}: {first_15:?}"
        );
    }
}
