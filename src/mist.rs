use crate::{
    art::{FLIGHT_START, MIST_SHOT_START},
    motion::{Direction, Point},
    surfaces::Rect,
};

pub const DURATION: f64 = 6.9;
pub const SHOT_AT: f64 = 1.1 + 0.95 / 4.0;

fn ease(t: f64) -> f64 {
    let p = t.clamp(0.0, 1.0);
    p * p * (3.0 - 2.0 * p)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Takeoff,
    Shot,
    Cloud,
    Enter,
    Vanish,
    Emerge,
    Land,
}

#[derive(Clone, Copy, Debug)]
pub struct Plan {
    origin: Point,
    air: f64,
    source: Point,
    destination: Point,
    dest_air: f64,
    portal: Point,
    size: f64,
    foot: f64,
    mouth_from_feet: Point,
    pub direction: Direction,
}

pub struct Orb {
    pub center: Point,
    pub width: f64,
    pub height: f64,
    pub opacity: f64,
}

pub struct Frame {
    pub phase: Phase,
    pub feet: Point,
    pub pose: usize,
    pub opacity: u8,
    pub center: Point,
    pub cloud: f64,
    pub orb: Option<Orb>,
    clock: f64,
}

impl Plan {
    // Work in a fixed idle-foot coordinate system; changing wing poses must
    // not shift the trajectory or the final contact baseline.
    pub fn new(
        feet: Point,
        area: Rect,
        size: f64,
        foot: f64,
        scale: f64,
        mouth_from_feet: Point,
    ) -> Option<Self> {
        if area.right - area.left < size * 2.0 || area.bottom - area.top < size + 10.0 * scale {
            return None;
        }
        let d = if feet.x > (area.left + area.right) / 2.0 {
            -1.0
        } else {
            1.0
        };
        let origin = Point {
            x: feet.x - size / 2.0,
            y: feet.y - foot,
        };
        let air = (origin.y - size * 0.65).max(area.top + 10.0 * scale);
        let clamp_x = |x: f64| x.clamp(area.left + size / 2.0, area.right - size / 2.0);
        let source = Point {
            x: clamp_x(feet.x + d * (size * 1.5).min(330.0 * scale)),
            y: air + size * 0.48,
        };
        let destination = Point {
            x: (area.left + (area.right - area.left) * if d < 0.0 { 0.15 } else { 0.70 })
                .clamp(area.left, area.right - size),
            y: area.bottom - foot,
        };
        let dest_air = (destination.y - size * 0.65).max(area.top + 10.0 * scale);
        Some(Self {
            origin,
            air,
            source,
            destination,
            dest_air,
            portal: Point {
                x: clamp_x(destination.x + size / 2.0 - d * size * 0.55),
                y: dest_air + size * 0.55,
            },
            size,
            foot,
            mouth_from_feet,
            direction: if d < 0.0 {
                Direction::Left
            } else {
                Direction::Right
            },
        })
    }

    pub fn sample(&self, t: f64) -> Frame {
        let s = self.size;
        let scale = s / 190.0;
        let d = if self.direction == Direction::Left {
            -1.0
        } else {
            1.0
        };
        let mut f = Frame {
            phase: Phase::Takeoff,
            feet: Point {
                x: self.origin.x + s / 2.0,
                y: self.air + self.foot,
            },
            pose: FLIGHT_START + (t.max(0.0) / 0.13) as usize % 4,
            opacity: 255,
            center: self.source,
            cloud: 0.0,
            orb: None,
            clock: t,
        };
        if t < 1.1 {
            f.feet.y = self.origin.y + (self.air - self.origin.y) * ease(t / 1.1) + self.foot;
        } else if t < 2.05 {
            f.phase = Phase::Shot;
            let p = ((t - 1.1) / 0.95).clamp(0.0, 1.0);
            f.pose = MIST_SHOT_START + ((p * 4.0) as usize).min(3);
            if t >= SHOT_AT {
                f.pose = f.pose.max(MIST_SHOT_START + 1);
                let travel = ((t - SHOT_AT) / (2.05 - SHOT_AT)).clamp(0.0, 1.0);
                let mouth = Point {
                    x: self.origin.x + s / 2.0 - d * self.mouth_from_feet.x,
                    y: self.air + self.foot + self.mouth_from_feet.y,
                };
                f.orb = Some(Orb {
                    center: Point {
                        x: mouth.x + (self.source.x - mouth.x) * travel,
                        y: mouth.y + (self.source.y - mouth.y) * travel,
                    },
                    width: 38.0 * scale,
                    height: 24.0 * scale,
                    opacity: 1.0,
                });
            }
        } else if t < 2.5 {
            f.phase = Phase::Cloud;
            f.cloud = ease((t - 2.05) / 0.45);
            f.orb = Some(Orb {
                center: f.center,
                width: (38.0 + 100.0 * f.cloud) * scale,
                height: (24.0 + 65.0 * f.cloud) * scale,
                opacity: 1.0 - f.cloud,
            });
        } else if t < 3.2 {
            f.phase = Phase::Enter;
            let p = ((t - 2.5) / 0.7).clamp(0.0, 1.0).powf(2.4);
            f.cloud = 1.0;
            f.pose = FLIGHT_START + (t / 0.08) as usize % 4;
            f.feet = Point {
                x: self.origin.x + s / 2.0 + (self.source.x - s / 2.0 - self.origin.x) * p,
                y: self.air + (self.source.y - s / 2.0 - self.air) * p + self.foot,
            };
            f.opacity = (255.0 * (1.0 - ease((p - 0.65) / 0.35))).round() as u8;
        } else if t < 3.75 {
            f.phase = Phase::Vanish;
            f.feet = Point {
                x: self.source.x,
                y: self.source.y - s / 2.0 + self.foot,
            };
            f.opacity = 0;
            f.cloud = 1.0 - ease((t - 3.2) / 0.55);
        } else if t < 5.35 {
            f.phase = Phase::Emerge;
            f.center = self.portal;
            let p = ease((t - 4.15) / 1.2);
            f.cloud = ease((t - 3.75) / 0.4) * (1.0 - 0.55 * p);
            f.feet = Point {
                x: self.portal.x + (self.destination.x + s / 2.0 - self.portal.x) * p,
                y: self.portal.y - s / 2.0
                    + (self.dest_air - (self.portal.y - s / 2.0)) * p
                    + self.foot,
            };
            f.opacity = (255.0 * ease(p / 0.65)).round() as u8;
        } else {
            f.phase = Phase::Land;
            f.center = self.portal;
            f.cloud = 0.45 * (1.0 - ease((t - 5.35) / 0.65));
            let p = ease((t - 5.35) / 1.55);
            f.feet = Point {
                x: self.destination.x + s / 2.0,
                y: self.dest_air + (self.destination.y - self.dest_air) * p + self.foot,
            };
            if p > 0.85 {
                f.pose = 0;
            }
        }
        f
    }
}

pub fn fade(pixels: &mut [u8], opacity: u8) {
    if opacity == 255 {
        return;
    }
    for p in pixels.as_chunks_mut::<4>().0 {
        for c in p.iter_mut() {
            *c = ((*c as u16 * opacity as u16 + 127) / 255) as u8;
        }
        if p[3] < 24 {
            *p = [0; 4];
        }
    }
}

pub struct Renderer {
    pub side: usize,
    size: f64,
    pixels: Vec<u8>,
}

impl Renderer {
    pub fn new(size: usize) -> Self {
        let side = size * 3;
        Self {
            side,
            size: size as f64,
            pixels: vec![0; side * side * 4],
        }
    }

    pub fn render(&mut self, f: &Frame) -> &[u8] {
        self.pixels.fill(0);
        let s = self.size;
        let scale = s / 190.0;
        let center = self.side as f64 / 2.0;
        if f.cloud > 0.0 {
            for i in 0..22 {
                let angle = i as f64 * 2.39996 + f.clock * 0.28;
                let radius = if i < 5 {
                    0.13
                } else {
                    0.34 + 0.08 * (i as f64 * 1.7).sin()
                };
                let spread = 0.35 + 0.65 * f.cloud;
                let width = s * (0.58 + (i % 4) as f64 * 0.08) * spread;
                let height = width * (0.75 + 0.12 * (i as f64).sin());
                let x = center
                    + angle.cos() * s * radius * spread
                    + 5.0 * scale * (f.clock * 1.3 + i as f64).sin();
                let y = center
                    + angle.sin() * s * radius * spread
                    + 4.0 * scale * (f.clock + i as f64).cos();
                let amount = f.cloud * (0.84 + 0.12 * (f.clock * 1.2 + i as f64).sin());
                let color = if i % 3 == 0 {
                    [125, 137, 150, 232]
                } else {
                    [77, 92, 112, 236]
                };
                self.ellipse(Point { x, y }, width, height, color, color, amount);
            }
        }
        if let Some(orb) = &f.orb {
            self.ellipse(
                Point {
                    x: center + orb.center.x - f.center.x,
                    y: center + orb.center.y - f.center.y,
                },
                orb.width,
                orb.height,
                [180, 233, 255, 242],
                [20, 159, 255, 0],
                orb.opacity,
            );
        }
        &self.pixels
    }

    fn ellipse(
        &mut self,
        center: Point,
        width: f64,
        height: f64,
        color: [u8; 4],
        edge: [u8; 4],
        opacity: f64,
    ) {
        let rx = width / 2.0;
        let ry = height / 2.0;
        for y in ((center.y - ry).floor().max(0.0) as usize)
            ..((center.y + ry).ceil() as usize).min(self.side)
        {
            for x in ((center.x - rx).floor().max(0.0) as usize)
                ..((center.x + rx).ceil() as usize).min(self.side)
            {
                let r = (((x as f64 + 0.5 - center.x) / rx).powi(2)
                    + ((y as f64 + 0.5 - center.y) / ry).powi(2))
                .sqrt();
                if r >= 1.0 {
                    continue;
                }
                let p = ((r - 0.3) / 0.7).clamp(0.0, 1.0);
                let alpha = (color[3] as f64 * (1.0 - p) * opacity).round() as u16;
                let pixel = &mut self.pixels[(y * self.side + x) * 4..][..4];
                for (c, out) in pixel[..3].iter_mut().enumerate() {
                    let rgb = color[2 - c] as f64 * (1.0 - p) + edge[2 - c] as f64 * p;
                    *out = ((rgb.round() as u16 * alpha + *out as u16 * (255 - alpha) + 127) / 255)
                        as u8;
                }
                pixel[3] = (alpha + (pixel[3] as u16 * (255 - alpha) + 127) / 255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> Plan {
        Plan::new(
            Point { x: 200.0, y: 800.0 },
            Rect {
                left: 0.0,
                top: 0.0,
                right: 1920.0,
                bottom: 800.0,
            },
            190.0,
            160.0,
            1.0,
            Point { x: -70.0, y: -35.0 },
        )
        .unwrap()
    }

    #[test]
    fn original_seven_phases_have_a_traveling_shot_accelerating_entry_and_hidden_relocation() {
        let p = plan();
        for (time, phase) in [
            (0.5, Phase::Takeoff),
            (1.7, Phase::Shot),
            (2.3, Phase::Cloud),
            (2.85, Phase::Enter),
            (3.5, Phase::Vanish),
            (4.8, Phase::Emerge),
            (6.5, Phase::Land),
        ] {
            assert_eq!(p.sample(time).phase, phase);
        }
        assert!(p.sample(SHOT_AT - 0.000001).orb.is_none());
        let a = p.sample(SHOT_AT).orb.unwrap();
        let b = p.sample(2.04).orb.unwrap();
        assert!(b.center.x - a.center.x > 190.0);
        let speed = |t: f64| (p.sample(t + 0.05).feet.x - p.sample(t).feet.x).abs() / 0.05;
        assert!(speed(3.05) > speed(2.55) * 2.0);
        assert_eq!(p.sample(3.3).opacity, 0);
        assert_eq!(p.sample(3.74999).opacity, 0);
        assert_eq!(p.sample(3.75).opacity, 0);
        assert!(p.sample(3.74999).cloud < 0.00001);
        assert_eq!(p.sample(3.75).cloud, 0.0);
        let end = p.sample(DURATION);
        assert_eq!(end.opacity, 255);
        assert_eq!(end.feet.y, 800.0);
        assert_eq!(end.pose, 0);
        assert!((end.feet.x - p.sample(0.0).feet.x).abs() > 100.0);
    }

    #[test]
    fn paths_stay_in_the_work_area_at_screen_edges_negative_origins_and_scaled_sizes() {
        for scale in [1.0, 1.5, 2.0] {
            for offset in [0.0, -1920.0] {
                for (width, height) in [(1920.0, 1080.0), (700.0, 500.0)] {
                    let area = Rect {
                        left: offset,
                        top: -300.0,
                        right: offset + width * scale,
                        bottom: -300.0 + height * scale,
                    };
                    let size = 190.0 * scale;
                    let foot = 160.0 * scale;
                    for x in [area.left + size / 2.0, area.right - size / 2.0] {
                        for y in [area.bottom, area.top + size] {
                            let p = Plan::new(
                                Point { x, y },
                                area,
                                size,
                                foot,
                                scale,
                                Point {
                                    x: -70.0 * scale,
                                    y: -35.0 * scale,
                                },
                            )
                            .unwrap();
                            for tick in 0..=690 {
                                let f = p.sample(tick as f64 / 100.0);
                                assert!(f.feet.x - size / 2.0 >= area.left - 0.001);
                                assert!(f.feet.x + size / 2.0 <= area.right + 0.001);
                                assert!(f.feet.y - foot >= area.top - 0.001);
                                assert!(f.feet.y <= area.bottom + 0.001);
                            }
                        }
                    }
                }
            }
        }
        assert!(
            Plan::new(
                Point::default(),
                Rect {
                    left: 0.0,
                    top: 0.0,
                    right: 200.0,
                    bottom: 100.0
                },
                190.0,
                160.0,
                1.0,
                Point { x: -70.0, y: -35.0 }
            )
            .is_none()
        );
    }

    #[test]
    fn clouds_orb_and_fade_keep_premultiplied_transparency_and_clear_afterward() {
        for size in [190, 285] {
            let mut renderer = Renderer::new(size);
            let side = renderer.side;
            let p = plan();
            for time in [SHOT_AT, 1.9, 2.3, 2.85, 3.5, 4.8] {
                let pixels = renderer.render(&p.sample(time));
                assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 32));
                assert!(
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|p| p[..3].iter().all(|c| *c <= p[3]))
                );
                for x in 0..side {
                    assert_eq!(pixels[x * 4 + 3], 0);
                    assert_eq!(pixels[((side - 1) * side + x) * 4 + 3], 0);
                }
                for y in 0..side {
                    assert_eq!(pixels[(y * side) * 4 + 3], 0);
                    assert_eq!(pixels[(y * side + side - 1) * 4 + 3], 0);
                }
            }
            for time in [0.0, 3.75, DURATION] {
                assert!(renderer.render(&p.sample(time)).iter().all(|b| *b == 0));
            }
        }
        let original = [40, 70, 120, 128, 0, 0, 0, 0];
        let mut pixels = original;
        fade(&mut pixels, 128);
        assert_eq!(pixels, [20, 35, 60, 64, 0, 0, 0, 0]);
        fade(&mut pixels, 0);
        assert_eq!(pixels, [0; 8]);
        pixels = original;
        fade(&mut pixels, 255);
        assert_eq!(pixels, original);
    }
}
