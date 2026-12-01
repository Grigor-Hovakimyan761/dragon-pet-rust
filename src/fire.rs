use crate::motion::Direction;
use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LinearGradient, Paint, PathBuilder, Pixmap, Point,
    SpreadMode, Stroke, Transform,
};

pub const DURATION: f64 = 1.45;

pub struct Frame {
    pub column: usize,
    clock: f32,
    warmth: f32,
    breath: bool,
}

fn ease(value: f64) -> f64 {
    let p = value.clamp(0.0, 1.0);
    p * p * (3.0 - 2.0 * p)
}

pub fn sample(elapsed: f64) -> Option<Frame> {
    if !(0.0..DURATION).contains(&elapsed) {
        return None;
    }
    // Effects.ps1 reuses the bedtime fire sequence, starting 0.4 s into it.
    let t = elapsed + 0.4;
    Some(frame_at(
        t,
        ease((t - 0.7) / 0.2) * (1.0 - ease((t - 1.4) / 0.4)),
    ))
}

pub fn sample_bedtime(elapsed: f64) -> Option<Frame> {
    if !(0.0..crate::rest::BEDTIME_DURATION).contains(&elapsed) {
        return None;
    }
    Some(frame_at(
        elapsed,
        ease((elapsed - 0.7) / 0.65) * (1.0 - ease((elapsed - 2.8) / 1.25)),
    ))
}

fn frame_at(t: f64, warmth: f64) -> Frame {
    Frame {
        column: if t < 0.4 {
            0
        } else if t < 0.7 {
            1
        } else if t < 1.5 {
            2
        } else {
            3
        },
        clock: t as f32,
        warmth: warmth as f32,
        breath: t > 0.7 && t < 1.5,
    }
}

pub struct Renderer {
    pub padding: usize,
    pub side: usize,
    pet_size: f32,
    pixmap: Pixmap,
    bgra: Vec<u8>,
}

impl Renderer {
    pub fn new(pet_size: usize) -> Result<Self, String> {
        let padding = (pet_size as f64 * 0.2).ceil() as usize;
        let side = pet_size + 2 * padding;
        let pixmap = Pixmap::new(side as u32, side as u32).ok_or("Cannot allocate fire canvas")?;
        Ok(Self {
            padding,
            side,
            pet_size: pet_size as f32,
            pixmap,
            bgra: vec![0; side * side * 4],
        })
    }

    pub fn render(&mut self, frame: &Frame, foot: f64, direction: Direction) -> &[u8] {
        self.pixmap.fill(Color::TRANSPARENT);
        let s = self.pet_size;
        let p = self.padding as f32;
        let d = if direction == Direction::Left {
            -1.0
        } else {
            1.0
        };
        let x = p + s * (0.5 + d * 0.22);
        let y = p + foot as f32;
        let t = frame.clock;
        let warmth = frame.warmth;
        if warmth > 0.0 {
            for (index, pixel) in self
                .pixmap
                .data_mut()
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .enumerate()
            {
                let dx = (index % self.side) as f32 + 0.5 - x;
                let dy = (index / self.side) as f32 + 0.5 - y;
                let radius = ((dx / (s * 0.39)).powi(2) + (dy / (s * 0.14)).powi(2)).sqrt();
                let alpha =
                    (133.0 * warmth * ((1.0 - radius) / 0.7).clamp(0.0, 1.0)).round() as u16;
                *pixel = [
                    alpha as u8,
                    ((138 * alpha + 127) / 255) as u8,
                    ((24 * alpha + 127) / 255) as u8,
                    alpha as u8,
                ];
            }
            for i in 0..9 {
                let cx = x + (i as f32 - 4.0) * s * 0.042;
                let flicker = 0.72 + 0.28 * (t * 19.0 + i as f32 * 1.3).sin();
                let h = s * (0.09 + 0.035 * (i % 3) as f32) * flicker * warmth;
                if h < 0.0001 {
                    continue;
                }
                let w = s * 0.084;
                let lean = (t * 15.0 + i as f32).sin() * s * 0.025;
                let mut path = PathBuilder::new();
                path.move_to(cx - w / 2.0, y);
                path.cubic_to(
                    cx - w * 0.6,
                    y - h * 0.4,
                    cx + lean,
                    y - h * 0.6,
                    cx + lean,
                    y - h,
                );
                path.cubic_to(
                    cx + w * 0.8,
                    y - h * 0.55,
                    cx + w * 0.5,
                    y - h * 0.15,
                    cx + w / 2.0,
                    y,
                );
                path.close();
                let opacity = warmth * 0.95;
                let shader = LinearGradient::new(
                    Point::from_xy(cx, y),
                    Point::from_xy(cx, y - h),
                    vec![
                        GradientStop::new(
                            0.0,
                            Color::from_rgba8(255, 255, 224, (255.0 * opacity).round() as u8),
                        ),
                        GradientStop::new(
                            0.45,
                            Color::from_rgba8(255, 138, 24, (255.0 * opacity).round() as u8),
                        ),
                        GradientStop::new(
                            1.0,
                            Color::from_rgba8(242, 70, 8, (16.0 * opacity).round() as u8),
                        ),
                    ],
                    SpreadMode::Pad,
                    Transform::identity(),
                )
                .expect("Nonzero flame height");
                self.pixmap.fill_path(
                    &path.finish().expect("Closed flame path"),
                    &Paint {
                        shader,
                        anti_alias: true,
                        ..Default::default()
                    },
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
        if frame.breath {
            let mut path = PathBuilder::new();
            path.move_to(p + s * (0.5 + d * 0.34), p + s * 0.78);
            path.line_to(x, y);
            let mut paint = Paint::default();
            paint.set_color_rgba8(255, 165, 0, 217);
            let stroke = Stroke {
                width: s * (0.025 + 0.006 * (t * 22.0).sin()),
                line_cap: LineCap::Round,
                ..Default::default()
            };
            self.pixmap.stroke_path(
                &path.finish().expect("Breath segment"),
                &paint,
                &stroke,
                Transform::identity(),
                None,
            );
        }
        for (rgba, bgra) in self
            .pixmap
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .zip(self.bgra.as_chunks_mut::<4>().0.iter_mut())
        {
            *bgra = [rgba[2], rgba[1], rgba[0], rgba[3]];
        }
        &self.bgra
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::{Art, FIRE_START};

    fn write_evidence(
        art: &Art,
        frame: usize,
        direction: Direction,
        effects: &[u8],
        side: usize,
        padding: usize,
    ) {
        let Ok(folder) = std::env::var("DRAGON_RENDER_EVIDENCE") else {
            return;
        };
        let mut body = vec![0; art.size * art.size * 4];
        art.frames[frame].paint(&mut body, direction == Direction::Right, 1.0);
        for pixel in body.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let body = Pixmap::from_vec(
            body,
            tiny_skia::IntSize::from_wh(art.size as u32, art.size as u32).unwrap(),
        )
        .unwrap();
        let mut effect_pixels = effects.to_vec();
        for pixel in effect_pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let effect = Pixmap::from_vec(
            effect_pixels,
            tiny_skia::IntSize::from_wh(side as u32, side as u32).unwrap(),
        )
        .unwrap();
        let mut composed = Pixmap::new(side as u32, side as u32).unwrap();
        composed.draw_pixmap(
            padding as i32,
            padding as i32,
            body.as_ref(),
            &tiny_skia::PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        composed.draw_pixmap(
            0,
            0,
            effect.as_ref(),
            &tiny_skia::PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        let mut straight = composed.data().to_vec();
        for pixel in straight.as_chunks_mut::<4>().0 {
            if pixel[3] != 0 {
                for c in 0..3 {
                    pixel[c] = (pixel[c] as u16 * 255 / pixel[3] as u16) as u8;
                }
            }
        }
        let name = if direction == Direction::Left {
            "fire-left.png"
        } else {
            "fire-right.png"
        };
        let file = std::fs::File::create(std::path::Path::new(&folder).join(name)).unwrap();
        let mut encoder = png::Encoder::new(file, side as u32, side as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&straight)
            .unwrap();
    }

    #[test]
    fn real_fire_pose_keeps_the_flame_and_glow_at_the_paw_contact_line() {
        let art = Art::load(190).unwrap();
        let mut renderer = Renderer::new(art.size).unwrap();
        let side = renderer.side;
        let padding = renderer.padding;
        for direction in [Direction::Left, Direction::Right] {
            for time in [0.0, 0.3, 0.7, 1.1, 1.4] {
                let frame = sample(time).unwrap();
                let pose = FIRE_START + frame.column;
                let foot = art.foot(pose);
                let pixels = renderer.render(&frame, foot, direction);
                if time == 0.7 {
                    let d = if direction == Direction::Left {
                        -1.0
                    } else {
                        1.0
                    };
                    let x = padding + (190.0 * (0.5 + d * 0.22)) as usize;
                    let y = padding + foot as usize;
                    assert!(pixels[(y * side + x) * 4 + 3] > 100);
                    write_evidence(&art, pose, direction, pixels, side, padding);
                }
            }
        }
    }

    #[test]
    fn click_fire_uses_the_original_pose_and_effect_timing() {
        assert_eq!(sample(0.0).unwrap().column, 1);
        assert_eq!(sample(0.3).unwrap().column, 2);
        assert_eq!(sample(1.1).unwrap().column, 3);
        assert_eq!(sample(0.0).unwrap().warmth, 0.0);
        assert!(sample(0.5).unwrap().warmth > 0.99);
        assert_eq!(sample(1.4).unwrap().warmth, 0.0);
        assert!(sample(DURATION).is_none());
        assert!(sample(-0.1).is_none());
    }

    #[test]
    fn bedtime_has_the_original_slower_warmth_and_clears_before_sleep() {
        assert_eq!(sample_bedtime(0.0).unwrap().warmth, 0.0);
        assert!(sample_bedtime(1.35).unwrap().warmth > 0.99);
        assert!(sample_bedtime(2.0).unwrap().warmth > 0.99);
        assert!(sample_bedtime(3.5).unwrap().warmth > 0.0);
        assert_eq!(sample_bedtime(4.1).unwrap().warmth, 0.0);
        assert!(!sample_bedtime(4.1).unwrap().breath);
        assert!(sample_bedtime(crate::rest::BEDTIME_DURATION).is_none());
        assert!(
            sample(2.0).is_none(),
            "Click fire must not acquire bedtime's long flame"
        );
    }

    #[test]
    fn flames_follow_facing_at_the_paws_without_clipping_or_dirty_pixels() {
        for size in [190, 285, 380] {
            let mut renderer = Renderer::new(size).unwrap();
            let side = renderer.side;
            let foot = size as f64 * 0.85;
            for direction in [Direction::Left, Direction::Right] {
                let pixels = renderer.render(&sample(0.7).unwrap(), foot, direction);
                assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 200));
                assert!(
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|p| p[..3].iter().all(|&c| c <= p[3]))
                );
                for x in 0..side {
                    assert_eq!(pixels[x * 4 + 3], 0);
                    assert_eq!(pixels[((side - 1) * side + x) * 4 + 3], 0);
                }
                for y in 0..side {
                    assert_eq!(pixels[(y * side) * 4 + 3], 0);
                    assert_eq!(pixels[(y * side + side - 1) * 4 + 3], 0);
                }
                let (mut weighted_x, mut total) = (0u64, 0u64);
                for (i, p) in pixels.as_chunks::<4>().0.iter().enumerate() {
                    weighted_x += (i % side) as u64 * p[3] as u64;
                    total += p[3] as u64;
                }
                assert_eq!(
                    weighted_x / total < (side / 2) as u64,
                    direction == Direction::Left
                );
                assert!(
                    renderer
                        .render(&sample(0.0).unwrap(), foot, direction)
                        .iter()
                        .all(|&b| b == 0)
                );
            }
        }
    }
}
