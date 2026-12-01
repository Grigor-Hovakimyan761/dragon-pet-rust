use crate::art::{FIRE_START, SLEEP_START};

pub const BEDTIME_DURATION: f64 = 4.7;
pub const WAKE_DURATION: f64 = 1.2;

#[derive(Clone, Copy, Debug)]
pub enum WakeAction {
    Idle,
    Fire,
    Walk,
}

#[derive(Clone, Copy, Debug)]
pub enum RestAction {
    Sleep,
    Wake,
}

pub fn bedtime_frame(elapsed: f64) -> usize {
    if elapsed < 1.85 {
        FIRE_START
            + crate::fire::sample_bedtime(elapsed)
                .expect("Bedtime fire timeline")
                .column
    } else {
        SLEEP_START + (((elapsed - 1.85) / 2.25 * 4.0) as usize).min(3)
    }
}

pub fn waking_frame(elapsed: f64) -> usize {
    SLEEP_START + 3 - ((elapsed / WAKE_DURATION * 4.0) as usize).min(3)
}

pub fn breathing_scale(elapsed: f64, visible_height: f64, dpi_scale: f64) -> f64 {
    let inhale = 0.5 * (1.0 - (elapsed * std::f64::consts::TAU / 4.8).cos());
    1.0 + 4.0 * dpi_scale * inhale / visible_height
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bedtime_retains_the_last_lying_pose_and_wake_reverses_it() {
        assert_eq!(bedtime_frame(0.0), FIRE_START);
        assert_eq!(bedtime_frame(0.4), FIRE_START + 1);
        assert_eq!(bedtime_frame(0.7), FIRE_START + 2);
        assert_eq!(bedtime_frame(1.5), FIRE_START + 3);
        assert_eq!(bedtime_frame(1.85), SLEEP_START);
        assert_eq!(bedtime_frame(3.6), SLEEP_START + 3);
        assert_eq!(bedtime_frame(4.69), SLEEP_START + 3);
        for (time, frame) in [(0.0, 3), (0.31, 2), (0.61, 1), (0.91, 0)] {
            assert_eq!(waking_frame(time), SLEEP_START + frame);
        }
        assert_eq!(breathing_scale(0.0, 60.0, 1.0), 1.0);
        assert!(((breathing_scale(2.4, 60.0, 1.0) - 1.0) * 60.0 - 4.0).abs() < 0.0001);
        assert!((breathing_scale(4.8, 60.0, 1.0) - 1.0).abs() < 0.0001);
    }
}
