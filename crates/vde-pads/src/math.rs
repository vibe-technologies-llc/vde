use vde_config::{AxisRange, StickSettings, TriggerRange, TriggerSettings};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StickPoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AxisBounds {
    pub min: i32,
    pub center: i32,
    pub max: i32,
}

impl AxisBounds {
    pub const fn new(min: i32, max: i32) -> Self {
        let center = (min as i64 + max as i64) / 2;

        Self {
            min,
            center: center as i32,
            max,
        }
    }

    pub const fn from_range(range: AxisRange) -> Self {
        Self {
            min: range.min,
            center: range.center,
            max: range.max,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TriggerBounds {
    pub min: i32,
    pub max: i32,
}

impl TriggerBounds {
    pub const fn new(min: i32, max: i32) -> Self {
        Self { min, max }
    }

    pub const fn from_range(range: TriggerRange) -> Self {
        Self {
            min: range.min,
            max: range.max,
        }
    }
}

pub fn normalize_axis(value: i32, bounds: AxisBounds) -> f64 {
    if bounds.min >= bounds.max {
        return 0.0;
    }

    let min = f64::from(bounds.min);
    let max = f64::from(bounds.max);

    let center = if bounds.center > bounds.min && bounds.center < bounds.max {
        f64::from(bounds.center)
    } else {
        0.5 * (min + max)
    };
    let sample = f64::from(value);

    if sample >= center {
        let span = max - center;

        if span <= 0.0 {
            return 0.0;
        }

        ((sample - center) / span).clamp(0.0, 1.0)
    } else {
        let span = center - min;

        if span <= 0.0 {
            return 0.0;
        }

        -((center - sample) / span).clamp(0.0, 1.0)
    }
}

pub fn normalize_trigger(value: i32, bounds: TriggerBounds) -> f64 {
    if bounds.min >= bounds.max {
        return 0.0;
    }

    let min = f64::from(bounds.min);
    let max = f64::from(bounds.max);

    let span = max - min;

    if span <= 0.0 {
        return 0.0;
    }

    ((f64::from(value) - min) / span).clamp(0.0, 1.0)
}

pub fn shape_stick(raw_x: f64, raw_y: f64, settings: &StickSettings) -> StickPoint {
    let clean = settings.sanitized();
    let x = if raw_x.is_finite() {
        raw_x.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let y = if raw_y.is_finite() {
        raw_y.clamp(-1.0, 1.0)
    } else {
        0.0
    };

    let x = if clean.invert_x { -x } else { x };
    let y = if clean.invert_y { -y } else { y };

    let radius = x.hypot(y);
    let inner = clean.inner_dead_zone;
    let outer_radius = (1.0 - clean.outer_dead_zone).max(inner + 1e-6);

    if !radius.is_finite() || radius <= inner {
        return StickPoint::default();
    }

    let scaled = ((radius - inner) / (outer_radius - inner)).clamp(0.0, 1.0);
    let curved = scaled.powf(clean.curve);
    let unit_x = x / radius;
    let unit_y = y / radius;

    StickPoint {
        x: (unit_x * curved).clamp(-1.0, 1.0) as f32,
        y: (unit_y * curved).clamp(-1.0, 1.0) as f32,
    }
}

pub fn evaluate_stick(
    raw_x: i32,
    raw_y: i32,
    hardware_x: AxisBounds,
    hardware_y: AxisBounds,
    settings: &StickSettings,
) -> (StickPoint, StickPoint) {
    let clean = settings.sanitized();
    let raw_point = StickPoint {
        x: normalize_axis(raw_x, hardware_x) as f32,
        y: normalize_axis(raw_y, hardware_y) as f32,
    };
    let effective_x = clean.range_x.map_or(hardware_x, AxisBounds::from_range);
    let effective_y = clean.range_y.map_or(hardware_y, AxisBounds::from_range);

    let calibrated = shape_stick(
        normalize_axis(raw_x, effective_x),
        normalize_axis(raw_y, effective_y),
        &clean,
    );

    (raw_point, calibrated)
}

pub fn shape_trigger(raw: f64, settings: &TriggerSettings) -> f32 {
    let clean = settings.sanitized();
    let value = if raw.is_finite() {
        raw.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let inner = clean.inner_dead_zone;

    let outer_top = (1.0 - clean.outer_dead_zone).max(inner + 1e-6);

    let scaled = if value <= inner {
        0.0
    } else {
        ((value - inner) / (outer_top - inner)).clamp(0.0, 1.0)
    };
    let curved = scaled.powf(clean.curve).clamp(0.0, 1.0);
    let result = if clean.invert { 1.0 - curved } else { curved };

    result as f32
}

pub fn evaluate_trigger(
    raw: i32,
    hardware: TriggerBounds,
    settings: &TriggerSettings,
) -> (f32, f32) {
    let clean = settings.sanitized();
    let raw_unit = normalize_trigger(raw, hardware) as f32;
    let effective = clean.range.map_or(hardware, TriggerBounds::from_range);

    let calibrated = shape_trigger(normalize_trigger(raw, effective), &clean);

    (raw_unit, calibrated)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StickCalibrator {
    center_x_sum: i64,
    center_y_sum: i64,
    center_samples: u32,
    min_x: i32,
    max_x: i32,
    min_y: i32,
    max_y: i32,
    seen_motion: bool,
}

impl Default for StickCalibrator {
    fn default() -> Self {
        Self::new()
    }
}

impl StickCalibrator {
    pub const fn new() -> Self {
        Self {
            center_x_sum: 0,
            center_y_sum: 0,
            center_samples: 0,
            min_x: i32::MAX,
            max_x: i32::MIN,
            min_y: i32::MAX,
            max_y: i32::MIN,
            seen_motion: false,
        }
    }

    pub fn record_rest(&mut self, x: i32, y: i32) {
        self.center_x_sum = self.center_x_sum.saturating_add(i64::from(x));
        self.center_y_sum = self.center_y_sum.saturating_add(i64::from(y));
        self.center_samples = self.center_samples.saturating_add(1);
        self.record_range(x, y);
    }

    pub fn record_range(&mut self, x: i32, y: i32) {
        self.min_x = self.min_x.min(x);
        self.max_x = self.max_x.max(x);
        self.min_y = self.min_y.min(y);
        self.max_y = self.max_y.max(y);
        self.seen_motion = true;
    }

    pub fn finish(&self) -> Option<(AxisRange, AxisRange)> {
        if !self.seen_motion || self.center_samples == 0 {
            return None;
        }

        let count = i64::from(self.center_samples);
        let center_x = (self.center_x_sum / count) as i32;
        let center_y = (self.center_y_sum / count) as i32;
        let range_x = AxisRange {
            min: self.min_x,
            center: center_x,
            max: self.max_x,
        };
        let range_y = AxisRange {
            min: self.min_y,
            center: center_y,
            max: self.max_y,
        };

        (range_x.is_valid() && range_y.is_valid()).then_some((range_x, range_y))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TriggerCalibrator {
    min: i32,
    max: i32,
    seen: bool,
}

impl Default for TriggerCalibrator {
    fn default() -> Self {
        Self::new()
    }
}

impl TriggerCalibrator {
    pub const fn new() -> Self {
        Self {
            min: i32::MAX,
            max: i32::MIN,
            seen: false,
        }
    }

    pub fn record(&mut self, value: i32) {
        self.min = self.min.min(value);
        self.max = self.max.max(value);
        self.seen = true;
    }

    pub fn finish(&self) -> Option<TriggerRange> {
        let range = TriggerRange {
            min: self.min,
            max: self.max,
        };

        (self.seen && range.is_valid()).then_some(range)
    }
}

#[cfg(test)]
mod tests {
    use vde_config::{AxisRange, StickSettings, TriggerRange, TriggerSettings};

    use super::{
        AxisBounds, StickCalibrator, StickPoint, TriggerBounds, TriggerCalibrator, evaluate_stick,
        evaluate_trigger, normalize_axis, normalize_trigger, shape_stick, shape_trigger,
    };

    #[test]
    fn dead_zone_is_round_and_not_square() {
        let settings = StickSettings {
            inner_dead_zone: 0.2,
            ..StickSettings::default()
        };

        let inside_diagonal = shape_stick(0.14, 0.14, &settings);
        let outside_diagonal = shape_stick(0.15, 0.15, &settings);
        let cardinal = shape_stick(0.2, 0.0, &settings);

        assert_eq!(inside_diagonal, StickPoint::default());
        assert_eq!(cardinal, StickPoint::default());
        assert!(outside_diagonal.x > 0.0 && outside_diagonal.y > 0.0);
        assert!((outside_diagonal.x - outside_diagonal.y).abs() < 1e-6);

        let a = shape_stick(0.6, 0.0, &settings);
        let b = shape_stick(
            0.6 * std::f64::consts::FRAC_1_SQRT_2,
            0.6 * std::f64::consts::FRAC_1_SQRT_2,
            &settings,
        );
        let radius_a = f64::from(a.x).hypot(f64::from(a.y));
        let radius_b = f64::from(b.x).hypot(f64::from(b.y));

        assert!((radius_a - radius_b).abs() < 1e-5);
    }

    #[test]
    fn leaving_the_dead_zone_has_no_jump_at_the_edge() {
        let settings = StickSettings {
            inner_dead_zone: 0.25,
            outer_dead_zone: 0.1,
            curve: 1.0,
            ..StickSettings::default()
        };

        let just_inside = shape_stick(0.25, 0.0, &settings);
        let just_outside = shape_stick(0.251, 0.0, &settings);

        assert_eq!(just_inside, StickPoint::default());
        assert!(just_outside.x > 0.0 && just_outside.x < 0.005);

        let trigger = TriggerSettings {
            inner_dead_zone: 0.2,
            outer_dead_zone: 0.1,
            curve: 1.0,
            ..TriggerSettings::default()
        };

        assert_eq!(shape_trigger(0.2, &trigger), 0.0);

        let just_past = shape_trigger(0.201, &trigger);

        assert!(just_past > 0.0 && just_past < 0.005);
    }

    #[test]
    fn full_deflection_is_reached_even_with_dead_zones_and_curves() {
        let settings = StickSettings {
            inner_dead_zone: 0.2,
            outer_dead_zone: 0.1,
            curve: 2.0,
            ..StickSettings::default()
        };

        let at_outer_edge = shape_stick(0.9, 0.0, &settings);
        let past_outer_edge = shape_stick(1.0, 0.0, &settings);
        let half_way = shape_stick(0.55, 0.0, &settings);

        assert!((at_outer_edge.x - 1.0).abs() < 1e-6);
        assert!((past_outer_edge.x - 1.0).abs() < 1e-6);
        assert!((half_way.x - 0.25).abs() < 1e-5);

        let trigger = TriggerSettings {
            inner_dead_zone: 0.1,
            outer_dead_zone: 0.1,
            curve: 2.0,
            ..TriggerSettings::default()
        };

        assert!((shape_trigger(0.9, &trigger) - 1.0).abs() < 1e-6);
        assert!((shape_trigger(1.0, &trigger) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_worn_stick_whose_middle_is_off_zeros_at_rest_and_reaches_both_edges() {
        let hardware = AxisBounds::new(-32768, 32767);
        let worn = StickSettings {
            inner_dead_zone: 0.05,
            range_x: Some(AxisRange {
                min: -28000,
                center: 4500,
                max: 29500,
            }),
            range_y: Some(AxisRange {
                min: -30000,
                center: -3200,
                max: 27000,
            }),
            ..StickSettings::default()
        };

        let (raw_rest, cal_rest) = evaluate_stick(4500, -3200, hardware, hardware, &worn);
        let (_, cal_right) = evaluate_stick(29500, -3200, hardware, hardware, &worn);
        let (_, cal_left) = evaluate_stick(-28000, -3200, hardware, hardware, &worn);
        let (_, cal_down) = evaluate_stick(4500, 27000, hardware, hardware, &worn);
        let (_, cal_up) = evaluate_stick(4500, -30000, hardware, hardware, &worn);

        assert!(raw_rest.x > 0.1);
        assert_eq!(cal_rest, StickPoint::default());
        assert!((cal_right.x - 1.0).abs() < 1e-6);
        assert!((cal_left.x + 1.0).abs() < 1e-6);
        assert!((cal_down.y - 1.0).abs() < 1e-6);
        assert!((cal_up.y + 1.0).abs() < 1e-6);
    }

    #[test]
    fn calibrators_measure_stick_and_trigger_ranges() {
        let mut stick = StickCalibrator::new();

        stick.record_rest(1200, -800);
        stick.record_rest(1400, -600);
        stick.record_range(-29000, 28000);
        stick.record_range(30500, -31000);

        let (rx, ry) = stick.finish().unwrap();

        assert_eq!(
            rx,
            AxisRange {
                min: -29000,
                center: 1300,
                max: 30500,
            }
        );
        assert_eq!(
            ry,
            AxisRange {
                min: -31000,
                center: -700,
                max: 28000,
            }
        );

        let mut trigger = TriggerCalibrator::new();

        trigger.record(12);
        trigger.record(240);

        assert_eq!(trigger.finish(), Some(TriggerRange { min: 12, max: 240 }));
    }

    #[test]
    fn hostile_bounds_and_out_of_range_samples_never_panic_or_produce_nan() {
        for bounds in [
            AxisBounds {
                min: 0,
                center: 0,
                max: 0,
            },
            AxisBounds {
                min: 100,
                center: 50,
                max: -100,
            },
            AxisBounds {
                min: i32::MIN,
                center: 0,
                max: i32::MAX,
            },
        ] {
            for sample in [i32::MIN, -100_000, 0, 100_000, i32::MAX] {
                let value = normalize_axis(sample, bounds);

                assert!(value.is_finite() && (-1.0..=1.0).contains(&value));
            }
        }

        for bounds in [
            TriggerBounds::new(0, 0),
            TriggerBounds::new(255, 0),
            TriggerBounds::new(i32::MIN, i32::MAX),
        ] {
            for sample in [i32::MIN, -5, 0, 9999, i32::MAX] {
                let value = normalize_trigger(sample, bounds);

                assert!(value.is_finite() && (0.0..=1.0).contains(&value));
            }
        }

        let (raw, cal) = evaluate_trigger(
            5000,
            TriggerBounds::new(0, 255),
            &TriggerSettings {
                invert: true,
                ..TriggerSettings::default()
            },
        );

        assert_eq!(raw, 1.0);
        assert_eq!(cal, 0.0);

        let point = shape_stick(f64::NAN, f64::INFINITY, &StickSettings::default());

        assert_eq!(point, StickPoint::default());
    }
}
