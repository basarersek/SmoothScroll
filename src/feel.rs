use crate::config::ScrollConfig;

const PERCENT: f64 = 100.0;
const BOOST_TICKS: f64 = 10.0;
const STORED_PRECISION: f64 = 1e6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeelControl {
    Speed,
    Glide,
    FlickBoost,
    Softness,
}

impl FeelControl {
    pub const ALL: [Self; 4] = [Self::Speed, Self::Glide, Self::FlickBoost, Self::Softness];

    pub fn label(self) -> &'static str {
        match self {
            Self::Speed => "Speed",
            Self::Glide => "Glide length",
            Self::FlickBoost => "Flick boost",
            Self::Softness => "Softness",
        }
    }

    pub fn range(self) -> (i32, i32) {
        match self {
            Self::Speed => (20, 300),
            Self::Glide => (25, 300),
            Self::FlickBoost => (10, 50),
            Self::Softness => (0, 100),
        }
    }

    pub fn position(self, config: &ScrollConfig) -> i32 {
        let (min, max) = self.range();
        self.value(config).clamp(min, max)
    }

    pub fn value_text(self, config: &ScrollConfig) -> String {
        let value = self.value(config);
        match self {
            Self::Speed | Self::Glide => format!("{value}%"),
            Self::FlickBoost if value <= self.range().0 => "Off".to_string(),
            Self::FlickBoost => format!("{:.1}x", f64::from(value) / BOOST_TICKS),
            Self::Softness if value <= 0 => "Off".to_string(),
            Self::Softness => format!("{value} ms"),
        }
    }

    pub fn apply(self, config: &mut ScrollConfig, position: i32) {
        let (min, max) = self.range();
        let position = f64::from(position.clamp(min, max));
        let defaults = ScrollConfig::default();
        match self {
            Self::Speed => {
                let ratio = config.horizontal_step_multiplier / config.step_multiplier;
                let vertical = defaults.step_multiplier * position / PERCENT;
                config.step_multiplier = round_stored(vertical);
                config.horizontal_step_multiplier = round_stored(vertical * ratio);
            }
            Self::Glide => config.friction = round_stored(defaults.friction * PERCENT / position),
            Self::FlickBoost => config.accel_max_multiplier = position / BOOST_TICKS,
            Self::Softness => config.attack_ms = position,
        }
    }

    fn value(self, config: &ScrollConfig) -> i32 {
        let defaults = ScrollConfig::default();
        let value = match self {
            Self::Speed => config.step_multiplier / defaults.step_multiplier * PERCENT,
            Self::Glide => defaults.friction / config.friction * PERCENT,
            Self::FlickBoost => config.accel_max_multiplier * BOOST_TICKS,
            Self::Softness => config.attack_ms,
        };
        value.round() as i32
    }
}

pub fn reset_feel(config: &mut ScrollConfig) {
    let defaults = ScrollConfig::default();
    config.friction = defaults.friction;
    config.step_multiplier = defaults.step_multiplier;
    config.horizontal_step_multiplier = defaults.horizontal_step_multiplier;
    config.accel_window_ms = defaults.accel_window_ms;
    config.accel_max_multiplier = defaults.accel_max_multiplier;
    config.accel_exponent = defaults.accel_exponent;
    config.accel_min_raw_delta = defaults.accel_min_raw_delta;
    config.max_velocity = defaults.max_velocity;
    config.stop_velocity = defaults.stop_velocity;
    config.attack_ms = defaults.attack_ms;
    config.attack_instant_ratio = defaults.attack_instant_ratio;
}

fn round_stored(value: f64) -> f64 {
    (value * STORED_PRECISION).round() / STORED_PRECISION
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_slider_position_survives_a_round_trip() {
        for control in FeelControl::ALL {
            let (min, max) = control.range();
            for position in min..=max {
                let mut config = ScrollConfig::default();
                control.apply(&mut config, position);
                assert_eq!(control.position(&config.clone().validated()), position, "{control:?}");
                assert_eq!(config.clone().validated(), config, "{control:?} {position}");
            }
        }
    }

    #[test]
    fn defaults_read_as_plain_values() {
        let config = ScrollConfig::default();
        let texts = FeelControl::ALL.map(|control| control.value_text(&config));
        assert_eq!(texts, ["100%", "100%", "2.0x", "20 ms"]);
    }

    #[test]
    fn speed_keeps_the_horizontal_ratio() {
        let mut config = ScrollConfig {
            step_multiplier: 1.0,
            horizontal_step_multiplier: 2.0,
            ..ScrollConfig::default()
        };
        for position in [20, 300, 57, 200] {
            FeelControl::Speed.apply(&mut config, position);
        }
        let ratio = config.horizontal_step_multiplier / config.step_multiplier;
        assert!((ratio - 2.0).abs() < 1e-4);
    }

    #[test]
    fn values_outside_the_slider_are_shown_but_not_changed() {
        let config = ScrollConfig {
            step_multiplier: 10.0,
            ..ScrollConfig::default()
        };
        assert_eq!(FeelControl::Speed.position(&config), 300);
        assert_eq!(FeelControl::Speed.value_text(&config), "800%");
    }

    #[test]
    fn reset_keeps_apps_and_direction() {
        let mut config = ScrollConfig {
            friction: 3.0,
            invert_vertical: true,
            target_exe_paths: vec!["Discord.exe".to_string()],
            ..ScrollConfig::default()
        };
        reset_feel(&mut config);
        assert_eq!(config.friction, ScrollConfig::default().friction);
        assert!(config.invert_vertical);
        assert_eq!(config.target_exe_paths, ["Discord.exe"]);
    }
}
