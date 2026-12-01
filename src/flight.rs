use crate::{
    motion::Point,
    surfaces::{Rect, Surface},
};

#[derive(Clone, Copy, Debug)]
pub struct Plan {
    pub target: Surface,
    pub start: Point,
    pub target_x: f64,
    pub duration: f64,
    apex: f64,
    margin: f64,
    width: f64,
}

impl Plan {
    /// Positions are center/feet in screen pixels, as in the WPF flight reference.
    pub fn choose(
        start: Point,
        area: Rect,
        width: f64,
        scale: f64,
        surfaces: &[Surface],
    ) -> Option<Self> {
        if (start.y - area.bottom).abs() > 0.5
            || start.x < area.left + width / 2.0
            || start.x > area.right - width / 2.0
        {
            return None;
        }
        let margin = width / 2.0 + 8.0 * scale;
        let mut best: Option<(f64, Surface, f64)> = None;
        for surface in surfaces {
            if surface.id.0 == 0
                || surface.top < area.top + width
                || surface.top > area.bottom - 48.0 * scale
            {
                continue;
            }
            let low = (area.left + width / 2.0).max(surface.left + margin);
            let high = (area.right - width / 2.0).min(surface.right - margin);
            if low > high {
                continue;
            }
            let x = start.x.clamp(low, high);
            let distance = (x - start.x).powi(2) + (surface.top - start.y).powi(2);
            if best.as_ref().is_none_or(|(score, _, _)| distance < *score) {
                best = Some((distance, *surface, x));
            }
        }
        let (distance, target, target_x) = best?;
        Some(Self {
            target,
            start,
            target_x,
            duration: (distance.sqrt() / (220.0 * scale) + 0.9).clamp(2.0, 4.5),
            apex: target.top - (width * 0.3).min((target.top - area.top - width).max(0.0)),
            margin,
            width,
        })
    }

    pub fn available(&self, surfaces: &[Surface], area: Rect) -> bool {
        let half = self.width / 2.0;
        if self.start.x < area.left + half
            || self.start.x > area.right - half
            || self.target_x < area.left + half
            || self.target_x > area.right - half
            || self.apex < area.top + self.width
            || self.start.y > area.bottom + 0.5
            || self.target.top > area.bottom
        {
            return false;
        }
        surfaces.iter().any(|s| {
            s.id == self.target.id
                && (s.top - self.target.top).abs() < 0.01
                && (s.origin_left - self.target.origin_left).abs() < 0.01
                && self.target_x >= s.left + self.margin
                && self.target_x <= s.right - self.margin
        })
    }

    pub fn position(&self, elapsed: f64) -> Point {
        let p = (elapsed / self.duration).clamp(0.0, 1.0);
        let q = 1.0 - p;
        Point {
            x: self.start.x + (self.target_x - self.start.x) * p * p * (3.0 - 2.0 * p),
            y: q * q * q * self.start.y
                + 3.0 * q * q * p * self.apex
                + 3.0 * q * p * p * self.apex
                + p * p * p * self.target.top,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surfaces::WindowId;

    fn ledge(id: usize, left: f64, top: f64, right: f64) -> Surface {
        Surface {
            id: WindowId(id),
            left,
            top,
            right,
            origin_left: left,
        }
    }

    #[test]
    fn flight_chooses_nearest_roomy_ledge_and_follows_the_reference_arc() {
        for scale in [1.0, 1.5, 2.0] {
            for logical_size in [190.0, 260.0, 320.0] {
                let width = logical_size * scale;
                let area = Rect {
                    left: -1920.0 * scale,
                    top: -100.0 * scale,
                    right: 0.0,
                    bottom: 980.0 * scale,
                };
                let start = Point {
                    x: -1500.0 * scale,
                    y: area.bottom,
                };
                let near = ledge(1, -1300.0 * scale, 700.0 * scale, -700.0 * scale);
                let far = ledge(2, -1300.0 * scale, 400.0 * scale, -700.0 * scale);
                let plan = Plan::choose(start, area, width, scale, &[far, near]).unwrap();
                assert_eq!(plan.target.id, near.id);
                assert!((2.0..=4.5).contains(&plan.duration));
                assert_eq!(plan.position(0.0), start);
                assert_eq!(
                    plan.position(plan.duration),
                    Point {
                        x: plan.target_x,
                        y: near.top
                    }
                );
                assert!(plan.target_x - width / 2.0 >= near.left + 8.0 * scale);
                assert!(plan.target_x + width / 2.0 <= near.right - 8.0 * scale);
                let mut previous = start;
                for sample in 0..=120 {
                    let point = plan.position(plan.duration * sample as f64 / 120.0);
                    assert!(point.x - width / 2.0 >= area.left - 0.001);
                    assert!(point.x + width / 2.0 <= area.right + 0.001);
                    assert!(point.y - width >= area.top - 0.001);
                    assert!(point.y <= area.bottom);
                    assert!(
                        ((point.x - previous.x).powi(2) + (point.y - previous.y).powi(2)).sqrt()
                            < (area.right - area.left) / 30.0
                    );
                    previous = point;
                }
            }
        }
    }

    #[test]
    fn cramped_high_offscreen_or_too_low_targets_cannot_start_a_flight() {
        let area = Rect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1080.0,
        };
        let start = Point {
            x: 300.0,
            y: 1080.0,
        };
        for target in [
            ledge(1, 100.0, 600.0, 290.0),
            ledge(1, 100.0, 100.0, 700.0),
            ledge(1, 1900.0, 600.0, 2300.0),
            ledge(1, 100.0, 1060.0, 700.0),
        ] {
            assert!(Plan::choose(start, area, 190.0, 1.0, &[target]).is_none());
        }
        assert!(
            Plan::choose(
                Point { y: 700.0, ..start },
                area,
                190.0,
                1.0,
                &[ledge(1, 100.0, 600.0, 700.0)]
            )
            .is_none()
        );
    }

    #[test]
    fn changing_or_covering_the_target_invalidates_it_before_landing() {
        let area = Rect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1080.0,
        };
        let target = ledge(1, 300.0, 600.0, 800.0);
        let plan = Plan::choose(
            Point {
                x: 500.0,
                y: 1080.0,
            },
            area,
            190.0,
            1.0,
            &[target],
        )
        .unwrap();
        assert!(plan.available(&[target], area));
        for changed in [
            vec![],
            vec![Surface {
                top: 620.0,
                ..target
            }],
            vec![ledge(1, 320.0, 600.0, 820.0)],
            vec![Surface {
                left: 550.0,
                ..target
            }],
            vec![Surface {
                right: 550.0,
                ..target
            }],
        ] {
            assert!(!plan.available(&changed, area));
        }
        assert!(!plan.available(&[target], Rect { top: 500.0, ..area }));
        assert!(
            plan.available(
                &[Surface {
                    left: 350.0,
                    ..target
                }],
                area
            ),
            "Harmless clipping should not cancel an otherwise roomy target"
        );
    }
}
