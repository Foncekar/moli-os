//! What to change on a heating curve, from days of heating (pure, no I/O).
//!
//! A curve gives the water's temperature from the outside's: its *slope*
//! says how much more the cold calls for, its *shift* moves it all. So the
//! rooms tell which to touch: too warm or too cold the same whatever the
//! weather, the shift; warmer when it is mild than when it freezes (or the
//! other way), the slope. One small step at a time (0.1 of slope, 1 or 2 of
//! shift), then days to see its effect: a curve moves slowly, a floor even
//! more. Comfort first: never a step down while the rooms are already below
//! the target in the cold.

/// Fewer days of heating than this say nothing.
pub const MIN_DAYS: usize = 5;
/// The outside must have moved this much (K) to judge the slope.
const SPREAD: f64 = 4.0;
/// Closer to the target than this (K) is right.
const DEADBAND: f64 = 0.3;
/// The rooms' gap between mild and cold days (K) that calls for the slope.
const SLOPE_GAP: f64 = 0.6;
const SLOPE_STEP: f64 = 0.1;
/// A room moves about half as much as its water (rule of thumb).
const ROOM_PER_FLOW: f64 = 0.5;
/// The flow a slope of 1 adds per degree below the target (about).
const FLOW_PER_SLOPE: f64 = 1.43;

/// One day of heating: the outside's and the rooms' mean temperature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Day {
    pub outside: f64,
    pub room: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    /// Not enough days of heating yet (since the curve last moved).
    NotEnough,
    /// The rooms are where they should be.
    Right,
    /// Move the curve to `slope` and `shift`.
    Change,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Advice {
    pub verdict: Verdict,
    pub days: usize,
    /// The rooms on the coldest and the mildest days (fitted), °C.
    pub cold: Option<f64>,
    pub mild: Option<f64>,
    pub slope: f64,
    pub shift: f64,
    /// Heating saved by the change, in % (negative: more heating).
    pub saving_pct: Option<f64>,
}

/// The advice for a curve (`slope`, `shift`) aiming at `target` °C.
#[must_use]
pub fn advise(days: &[Day], target: f64, slope: f64, shift: f64) -> Advice {
    let mut advice = Advice {
        verdict: Verdict::NotEnough,
        days: days.len(),
        cold: None,
        mild: None,
        slope,
        shift,
        saving_pct: None,
    };
    if days.len() < MIN_DAYS {
        return advice;
    }
    #[allow(clippy::cast_precision_loss)]
    let n = days.len() as f64;
    let mean = |f: fn(&Day) -> f64| days.iter().map(f).sum::<f64>() / n;
    let (out_mean, room_mean) = (mean(|d| d.outside), mean(|d| d.room));
    let coldest = days.iter().map(|d| d.outside).fold(f64::INFINITY, f64::min);
    let mildest = days
        .iter()
        .map(|d| d.outside)
        .fold(f64::NEG_INFINITY, f64::max);
    let spread = mildest - coldest >= SPREAD;
    let (cold, mild) = if spread {
        let sxx: f64 = days.iter().map(|d| (d.outside - out_mean).powi(2)).sum();
        let sxy: f64 = days
            .iter()
            .map(|d| (d.outside - out_mean) * (d.room - room_mean))
            .sum();
        let b = sxy / sxx;
        (
            room_mean + b * (coldest - out_mean),
            room_mean + b * (mildest - out_mean),
        )
    } else {
        (room_mean, room_mean)
    };
    advice.cold = Some(cold);
    advice.mild = Some(mild);
    let (cold_gap, mild_gap) = (cold - target, mild - target);

    // Steps: tenths of slope, degrees of shift.
    let mut slope_steps = 0i8;
    if spread && mild_gap - cold_gap > SLOPE_GAP {
        slope_steps = 1; // cooler in the cold: more slope
    } else if spread && cold_gap - mild_gap > SLOPE_GAP && cold_gap > 0.0 {
        slope_steps = -1; // warmer in the cold, never below target
    }
    // The slope moves the cold end most: the mild end says the level.
    let level = if slope_steps == 0 {
        f64::midpoint(cold_gap, mild_gap)
    } else {
        mild_gap
    };
    let mut shift_steps: i8 = if level.abs() <= DEADBAND {
        0
    } else if level > 1.2 {
        -2
    } else if level < -1.2 {
        2
    } else if level > 0.0 {
        -1
    } else {
        1
    };
    if shift_steps < 0 && cold_gap < -DEADBAND {
        shift_steps = 0; // already too cold when it freezes
    }
    if slope_steps == 0 && shift_steps == 0 {
        advice.verdict = Verdict::Right;
        return advice;
    }
    advice.verdict = Verdict::Change;
    advice.slope =
        ((slope + SLOPE_STEP * f64::from(slope_steps)).clamp(0.2, 3.5) * 10.0).round() / 10.0;
    advice.shift = (shift + f64::from(shift_steps)).clamp(-13.0, 40.0);
    let flow = (advice.shift - shift)
        + (advice.slope - slope) * FLOW_PER_SLOPE * (target - out_mean).max(0.0);
    let losses = room_mean - out_mean;
    if losses > 1.0 {
        advice.saving_pct = Some(-ROOM_PER_FLOW * flow / losses * 100.0);
    }
    advice
}

/// The mean of a value held between changes, over `[from, to)`: `before` is
/// the value when the window opens, `changes` those inside it (in order).
/// `None` when nothing is known for most of the window.
#[must_use]
pub fn held_mean(before: Option<f64>, changes: &[(u64, f64)], from: u64, to: u64) -> Option<f64> {
    let (mut sum, mut known) = (0.0, 0u64);
    let (mut at, mut value) = (from, before);
    for &(ts, v) in changes.iter().filter(|(ts, _)| (from..to).contains(ts)) {
        if let Some(held) = value {
            #[allow(clippy::cast_precision_loss)]
            {
                sum += held * (ts - at) as f64;
            }
            known += ts - at;
        }
        (at, value) = (ts, Some(v));
    }
    if let Some(held) = value {
        #[allow(clippy::cast_precision_loss)]
        {
            sum += held * (to - at) as f64;
        }
        known += to - at;
    }
    #[allow(clippy::cast_precision_loss)]
    (known * 2 > to - from).then(|| sum / known as f64)
}

/// The middle value (the rooms of a circuit: one odd room does not move it).
#[must_use]
pub fn median(mut values: Vec<f64>) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    Some(if values.len().is_multiple_of(2) {
        f64::midpoint(values[mid - 1], values[mid])
    } else {
        values[mid]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Days from -2 to 12 °C outside, the rooms following `room(outside)`.
    fn days(room: impl Fn(f64) -> f64) -> Vec<Day> {
        (0..8)
            .map(|i| {
                let outside = -2.0 + 2.0 * f64::from(i);
                Day {
                    outside,
                    room: room(outside),
                }
            })
            .collect()
    }

    #[test]
    fn few_days_say_nothing() {
        let a = advise(&days(|_| 21.0)[..4], 20.0, 0.5, 0.0);
        assert_eq!((a.verdict, a.days), (Verdict::NotEnough, 4));
    }

    #[test]
    fn rooms_at_the_target_need_nothing() {
        let a = advise(&days(|_| 20.1), 20.0, 0.5, 0.0);
        assert_eq!(a.verdict, Verdict::Right);
        assert_eq!((a.slope, a.shift), (0.5, 0.0));
    }

    #[test]
    fn too_warm_everywhere_lowers_the_shift() {
        let a = advise(&days(|_| 21.0), 20.0, 0.3, 0.0);
        assert_eq!(a.verdict, Verdict::Change);
        assert_eq!((a.slope, a.shift), (0.3, -1.0));
        assert!(a.saving_pct.unwrap() > 0.0);
        let far = advise(&days(|_| 22.0), 20.0, 0.3, 0.0);
        assert_eq!(far.shift, -2.0);
    }

    #[test]
    fn too_cold_everywhere_raises_the_shift() {
        let a = advise(&days(|_| 19.4), 20.0, 0.3, 0.0);
        assert_eq!((a.slope, a.shift), (0.3, 1.0));
        assert!(a.saving_pct.unwrap() < 0.0, "costs heating");
    }

    #[test]
    fn cooler_in_the_cold_raises_the_slope_and_sets_the_level_by_the_mild_days() {
        // 19.8 °C at -2, 21.2 °C at 12: one step of slope, then the mild
        // days (1.2 K too warm) take the shift down.
        let a = advise(&days(|o| 20.0 + 0.1 * o), 20.0, 0.5, 0.0);
        assert_eq!(a.verdict, Verdict::Change);
        assert_eq!((a.slope, a.shift), (0.6, -1.0));
    }

    #[test]
    fn never_a_step_down_while_the_cold_days_are_too_cold() {
        // Too warm on average, but below the target when it freezes.
        let a = advise(&days(|o| 19.5 + 0.08 * o), 20.0, 0.5, 0.0);
        assert_eq!((a.slope, a.shift), (0.6, 0.0));
        // Warmer in the cold, but under the target there: the slope stays.
        let b = advise(&days(|o| 19.8 - 0.1 * o), 20.0, 0.5, 0.0);
        assert!(b.slope >= 0.5);
    }

    #[test]
    fn warmer_in_the_cold_lowers_the_slope() {
        let a = advise(&days(|o| 21.0 - 0.1 * o), 20.0, 0.5, 0.0);
        assert_eq!(a.slope, 0.4);
    }

    #[test]
    fn a_narrow_spell_of_weather_leaves_the_slope() {
        let narrow: Vec<Day> = (0..6)
            .map(|i| Day {
                outside: 8.0 + 0.5 * f64::from(i),
                room: 19.0 + 0.4 * f64::from(i),
            })
            .collect();
        let a = advise(&narrow, 20.0, 0.5, 0.0);
        assert_eq!(a.slope, 0.5);
    }

    #[test]
    fn a_value_is_held_until_it_changes() {
        // 18 for the first half, 20 for the second.
        assert_eq!(held_mean(Some(18.0), &[(50, 20.0)], 0, 100), Some(19.0));
        // Known only for the last 30 %: not a mean of the day.
        assert_eq!(held_mean(None, &[(70, 20.0)], 0, 100), None);
        assert_eq!(held_mean(Some(5.0), &[], 0, 100), Some(5.0));
    }

    #[test]
    fn the_median_ignores_one_odd_room() {
        assert_eq!(median(vec![20.0, 21.5, 19.8]), Some(20.0));
        assert_eq!(median(vec![20.0, 21.0]), Some(20.5));
        assert_eq!(median(Vec::new()), None);
    }
}
