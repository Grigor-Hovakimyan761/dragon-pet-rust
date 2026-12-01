use crate::surfaces::{Rect, Window, WindowId};
use std::collections::HashMap;

struct Pending {
    target: WindowId,
    due: f64,
}

#[derive(Default)]
pub struct Watch {
    previous: Option<HashMap<WindowId, Rect>>,
    pending: Option<Pending>,
}

impl Watch {
    pub fn reset(&mut self) {
        self.previous = None;
        self.pending = None;
    }

    pub fn observe(&mut self, windows: &[Window], now: f64, scale: f64) {
        let current: HashMap<_, _> = windows.iter().map(|w| (w.id, w.bounds)).collect();
        let epsilon = 0.5 * scale;
        if let Some(previous) = &self.previous {
            for window in windows {
                let r = window.bounds;
                let old = previous.get(&window.id);
                let shrank_or_appeared = old.is_none_or(|old| {
                    r.right - r.left < old.right - old.left - epsilon
                        || r.bottom - r.top < old.bottom - old.top - epsilon
                });
                let pending_changed = self.pending.as_ref().is_some_and(|p| p.target == window.id)
                    && old.is_some_and(|old| {
                        (r.left - old.left).abs() > epsilon
                            || (r.top - old.top).abs() > epsilon
                            || (r.right - old.right).abs() > epsilon
                            || (r.bottom - old.bottom).abs() > epsilon
                    });
                if shrank_or_appeared || pending_changed {
                    self.pending = Some(Pending {
                        target: window.id,
                        due: now + 3.0,
                    });
                }
            }
            if self
                .pending
                .as_ref()
                .is_some_and(|p| !current.contains_key(&p.target))
            {
                self.pending = None;
            }
        }
        // The first snapshot is a baseline, not a restore event at app startup.
        self.previous = Some(current);
    }

    pub fn is_due(&self, now: f64) -> bool {
        self.pending.as_ref().is_some_and(|p| now >= p.due)
    }

    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn take_due(&mut self, now: f64) -> Option<WindowId> {
        if self.is_due(now) {
            self.pending.take().map(|p| p.target)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: usize, left: f64, top: f64, right: f64, bottom: f64) -> Window {
        Window {
            id: WindowId(id),
            bounds: Rect {
                left,
                top,
                right,
                bottom,
            },
        }
    }

    #[test]
    fn startup_is_quiet_then_a_shrink_fires_once_after_three_seconds() {
        let mut watch = Watch::default();
        let large = window(1, 0.0, 0.0, 1200.0, 800.0);
        let small = window(1, 200.0, 250.0, 900.0, 700.0);
        watch.observe(&[large], 0.0, 1.0);
        assert!(watch.take_due(100.0).is_none());
        watch.observe(&[small], 101.0, 1.0);
        assert!(!watch.is_due(103.999));
        assert_eq!(watch.take_due(104.0), Some(WindowId(1)));
        assert!(watch.take_due(1000.0).is_none());
        watch.observe(&[small], 1001.0, 1.0);
        assert!(watch.take_due(2000.0).is_none());
    }

    #[test]
    fn any_geometry_change_during_the_wait_restarts_the_stability_delay() {
        let mut watch = Watch::default();
        watch.observe(&[window(1, 0.0, 0.0, 1200.0, 800.0)], 0.0, 1.0);
        watch.observe(&[window(1, 200.0, 250.0, 900.0, 700.0)], 1.0, 1.0);
        watch.observe(&[window(1, 230.0, 280.0, 930.0, 730.0)], 2.0, 1.0);
        watch.observe(&[window(1, 230.0, 280.0, 950.0, 740.0)], 2.5, 1.0);
        assert!(watch.take_due(5.499).is_none());
        assert_eq!(watch.take_due(5.5), Some(WindowId(1)));
    }

    #[test]
    fn moving_or_growing_alone_never_triggers_a_flight() {
        let mut watch = Watch::default();
        watch.observe(&[window(1, 200.0, 250.0, 900.0, 700.0)], 0.0, 1.0);
        watch.observe(&[window(1, 230.0, 280.0, 930.0, 730.0)], 1.0, 1.0);
        watch.observe(&[window(1, 230.0, 280.0, 950.0, 740.0)], 2.0, 1.0);
        assert!(watch.take_due(100.0).is_none());
    }

    #[test]
    fn disappearing_cancels_and_restoring_schedules_a_new_single_attempt() {
        let mut watch = Watch::default();
        let small = window(1, 200.0, 250.0, 900.0, 700.0);
        watch.observe(&[], 0.0, 1.0);
        watch.observe(&[small], 1.0, 1.0);
        watch.observe(&[], 2.0, 1.0);
        assert!(watch.take_due(10.0).is_none());
        watch.observe(&[small], 11.0, 1.0);
        assert!(watch.take_due(13.999).is_none());
        assert_eq!(watch.take_due(14.0), Some(WindowId(1)));
        watch.reset();
        watch.observe(&[small], 20.0, 1.0);
        assert!(
            watch.take_due(100.0).is_none(),
            "Busy-state reset must not queue a stale restore"
        );
    }

    #[test]
    fn latest_changed_window_wins_and_subpixel_noise_is_ignored_at_each_dpi() {
        for scale in [1.0, 1.5, 2.0] {
            let mut watch = Watch::default();
            let a = window(1, 0.0, 0.0, 1200.0 * scale, 800.0 * scale);
            let b = window(2, 0.0, 0.0, 1200.0 * scale, 800.0 * scale);
            watch.observe(&[a, b], 0.0, scale);
            let a = Window {
                bounds: Rect {
                    right: 1100.0 * scale,
                    ..a.bounds
                },
                ..a
            };
            watch.observe(&[a, b], 1.0, scale);
            let b = Window {
                bounds: Rect {
                    right: 1100.0 * scale,
                    ..b.bounds
                },
                ..b
            };
            watch.observe(&[a, b], 2.0, scale);
            let b = Window {
                bounds: Rect {
                    left: 0.1 * scale,
                    right: 1100.1 * scale,
                    ..b.bounds
                },
                ..b
            };
            watch.observe(&[a, b], 3.0, scale);
            assert!(watch.take_due(4.999).is_none());
            assert_eq!(watch.take_due(5.0), Some(WindowId(2)));
        }
    }
}
