use crate::motion::Point;
use std::io::Cursor;

pub const WALK_START: usize = 4;
pub const FLIGHT_START: usize = 8;
pub const HELD_FRAME: usize = 12;
pub const FIRE_START: usize = 13;
pub const SLEEP_START: usize = 17;
pub const MIST_SHOT_START: usize = 21;

pub struct Sprite {
    pub width: usize,
    pub height: usize,
    pub bgra: Vec<u8>,
}

impl Sprite {
    pub fn paint(&self, target: &mut [u8], mirrored: bool, stretch: f64) {
        if stretch != 1.0 {
            let foot = self.foot();
            for (index, pixel) in target.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let x = index % self.width;
                let y = index / self.width;
                let source_y = foot + (y as f64 + 0.5 - foot) / stretch - 0.5;
                if source_y < 0.0 || source_y > (self.height - 1) as f64 {
                    *pixel = [0; 4];
                    continue;
                }
                let x = if mirrored { self.width - 1 - x } else { x };
                let y0 = source_y.floor() as usize;
                let y1 = (y0 + 1).min(self.height - 1);
                let fraction = source_y.fract();
                for (channel, out) in pixel.iter_mut().enumerate() {
                    let a = self.bgra[(y0 * self.width + x) * 4 + channel] as f64;
                    let b = self.bgra[(y1 * self.width + x) * 4 + channel] as f64;
                    *out = (a * (1.0 - fraction) + b * fraction).round() as u8;
                }
                if pixel[3] < 24 {
                    *pixel = [0; 4];
                }
            }
            return;
        }
        if !mirrored {
            target.copy_from_slice(&self.bgra);
            return;
        }
        for (source, target) in self
            .bgra
            .chunks_exact(self.width * 4)
            .zip(target.chunks_exact_mut(self.width * 4))
        {
            for (source, target) in source
                .as_chunks::<4>()
                .0
                .iter()
                .rev()
                .zip(target.as_chunks_mut::<4>().0.iter_mut())
            {
                *target = *source;
            }
        }
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
        let mut buffer = vec![0; reader.output_buffer_size().ok_or("PNG is too large")?];
        let info = reader.next_frame(&mut buffer).map_err(|e| e.to_string())?;
        if info.color_type != png::ColorType::Rgba {
            return Err("Expected supplied RGBA artwork".into());
        }
        let mut bgra = buffer[..info.buffer_size()].to_vec();
        for pixel in bgra.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            for channel in 0..3 {
                pixel[channel] = ((pixel[channel] as u16 * pixel[3] as u16 + 127) / 255) as u8;
            }
        }
        Ok(Self {
            width: info.width as usize,
            height: info.height as usize,
            bgra,
        })
    }

    fn crop(&self, x: usize, y: usize, width: usize, height: usize) -> Self {
        let mut bgra = Vec::with_capacity(width * height * 4);
        for row in y..y + height {
            bgra.extend_from_slice(
                &self.bgra[(row * self.width + x) * 4..(row * self.width + x + width) * 4],
            );
        }
        Self {
            width,
            height,
            bgra,
        }
    }

    fn fit(&self, size: usize) -> Self {
        let scale = size as f64 / self.width.max(self.height) as f64;
        let width = (self.width as f64 * scale).round() as usize;
        let height = (self.height as f64 * scale).round() as usize;
        let resized = self.resize(width, height);
        let mut bgra = vec![0; size * size * 4];
        for y in 0..height {
            let start = ((y + (size - height) / 2) * size + (size - width) / 2) * 4;
            bgra[start..start + width * 4]
                .copy_from_slice(&resized.bgra[y * width * 4..(y + 1) * width * 4]);
        }
        // Match WPF's alpha >= 24 hit threshold. Almost invisible atlas noise
        // must not turn an otherwise empty part of a layered window clickable.
        for pixel in bgra.as_chunks_mut::<4>().0 {
            if pixel[3] < 24 {
                *pixel = [0; 4];
            }
        }
        Self {
            width: size,
            height: size,
            bgra,
        }
    }

    fn resize(&self, width: usize, height: usize) -> Self {
        let mut bgra = vec![0; width * height * 4];
        for y in 0..height {
            for x in 0..width {
                let sx = ((x as f64 + 0.5) * self.width as f64 / width as f64 - 0.5)
                    .clamp(0.0, (self.width - 1) as f64);
                let sy = ((y as f64 + 0.5) * self.height as f64 / height as f64 - 0.5)
                    .clamp(0.0, (self.height - 1) as f64);
                let x0 = sx.floor() as usize;
                let y0 = sy.floor() as usize;
                let x1 = (x0 + 1).min(self.width - 1);
                let y1 = (y0 + 1).min(self.height - 1);
                let fx = sx.fract();
                let fy = sy.fract();
                for c in 0..4 {
                    let p = |xx, yy| self.bgra[(yy * self.width + xx) * 4 + c] as f64;
                    let top = p(x0, y0) * (1.0 - fx) + p(x1, y0) * fx;
                    let bottom = p(x0, y1) * (1.0 - fx) + p(x1, y1) * fx;
                    let dest = (y * width + x) * 4 + c;
                    bgra[dest] = (top * (1.0 - fy) + bottom * fy).round() as u8;
                }
            }
        }
        Self {
            width,
            height,
            bgra,
        }
    }

    pub fn foot(&self) -> f64 {
        for y in (0..self.height).rev() {
            if (0..self.width)
                .filter(|&x| self.bgra[(y * self.width + x) * 4 + 3] >= 128)
                .count()
                >= 3
            {
                return (y + 1) as f64;
            }
        }
        0.0
    }

    pub fn head(&self) -> f64 {
        for y in 0..self.height {
            if (0..self.width)
                .filter(|&x| self.bgra[(y * self.width + x) * 4 + 3] >= 128)
                .count()
                >= 3
            {
                return y as f64;
            }
        }
        0.0
    }
}

pub struct Art {
    pub frames: Vec<Sprite>,
    pub size: usize,
}

impl Art {
    pub fn mist_mouth_from_feet(&self) -> Point {
        // Inner blue mouth at (59.5, 254.5) in the 444px first open-mouth
        // cell. Use its actual foot anchor, not the idle canvas top.
        let size = self.size as f64;
        Point {
            x: size * (59.5 / 444.0 - 0.5),
            y: size * 254.5 / 444.0 - self.foot(MIST_SHOT_START + 1),
        }
    }

    pub fn load(size: usize) -> Result<Self, String> {
        let idle = Sprite::decode(include_bytes!("../assets/dragon-atlas.png"))?;
        let flight = Sprite::decode(include_bytes!("../assets/dragon-flight.png"))?;
        let pickup = Sprite::decode(include_bytes!("../assets/dragon-pickup-grumpy.png"))?;
        let fire = Sprite::decode(include_bytes!("../assets/dragon-sleep.png"))?;
        if idle.width < 4 || idle.height < 4 || flight.width < 4 || flight.height < 2 {
            return Err("Unexpected reference atlas layout".into());
        }
        let mut frames = Vec::new();
        for (atlas, rows, row) in [(&idle, 4, 0), (&idle, 4, 1), (&flight, 2, 0)] {
            let top = row * atlas.height / rows;
            let bottom = (row + 1) * atlas.height / rows;
            for col in 0..4 {
                let left = col * atlas.width / 4;
                let right = (col + 1) * atlas.width / 4;
                frames.push(atlas.crop(left, top, right - left, bottom - top).fit(size));
            }
        }
        // Match Pickup.ps1: decode at 512 px, then remove only the preview padding.
        let pickup_height = (pickup.height as f64 * 512.0 / pickup.width as f64).round() as usize;
        frames.push(
            pickup
                .resize(512, pickup_height)
                .crop(12, 14, 482, 482)
                .fit(size),
        );
        for row in 0..2 {
            let top = row * fire.height / 2;
            let bottom = (row + 1) * fire.height / 2;
            for col in 0..4 {
                let left = col * fire.width / 4;
                let right = (col + 1) * fire.width / 4;
                frames.push(fire.crop(left, top, right - left, bottom - top).fit(size));
            }
        }
        let top = flight.height / 2;
        for col in 0..4 {
            let left = col * flight.width / 4;
            let right = (col + 1) * flight.width / 4;
            frames.push(
                flight
                    .crop(left, top, right - left, flight.height - top)
                    .fit(size),
            );
        }
        Ok(Self { frames, size })
    }

    pub fn foot(&self, frame: usize) -> f64 {
        // Foot and wing poses move independently of the body's floor anchor.
        let anchor = match frame {
            WALK_START..FLIGHT_START => WALK_START + 1,
            FLIGHT_START..HELD_FRAME => FLIGHT_START,
            _ => frame,
        };
        self.frames[anchor].foot()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_sleep_evidence(sprite: &Sprite, name: &str) {
        let Ok(folder) = std::env::var("DRAGON_RENDER_EVIDENCE") else {
            return;
        };
        let mut pixels = sprite.bgra.clone();
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            if pixel[3] != 0 {
                for channel in 0..3 {
                    pixel[channel] = (pixel[channel] as u16 * 255 / pixel[3] as u16) as u8;
                }
            }
        }
        let file = std::fs::File::create(std::path::Path::new(&folder).join(name)).unwrap();
        let mut encoder = png::Encoder::new(file, sprite.width as u32, sprite.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
    }

    #[test]
    fn sleeping_breathes_with_the_same_closed_eye_pose_and_fixed_contact() {
        for (size, scale) in [(190, 1.0), (285, 1.5), (380, 2.0)] {
            let art = Art::load(size).unwrap();
            let closed_eyes = &art.frames[SLEEP_START + 3];
            let visible_height = closed_eyes.foot() - closed_eyes.head();
            for mirrored in [false, true] {
                let mut painted = vec![0; size * size * 4];
                closed_eyes.paint(
                    &mut painted,
                    mirrored,
                    crate::rest::breathing_scale(2.4, visible_height, scale),
                );
                let inhale = Sprite {
                    width: size,
                    height: size,
                    bgra: painted,
                };
                assert_eq!(
                    inhale.foot(),
                    closed_eyes.foot(),
                    "Breathing moved the foot baseline"
                );
                let lift = closed_eyes.head() - inhale.head();
                assert!(
                    (lift - 4.0 * scale).abs() <= 1.0,
                    "Visible breathing amplitude differs from reference: {lift}"
                );
                assert!(
                    inhale
                        .bgra
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|p| p[..3].iter().all(|&c| c <= p[3]))
                );
                assert_ne!(inhale.bgra, closed_eyes.bgra);
                if size == 190 && !mirrored {
                    write_sleep_evidence(closed_eyes, "sleep-exhale.png");
                    write_sleep_evidence(&inhale, "sleep-inhale.png");
                }
                let mut exhale = vec![0; size * size * 4];
                closed_eyes.paint(
                    &mut exhale,
                    false,
                    crate::rest::breathing_scale(4.8, visible_height, scale),
                );
                assert_eq!(exhale, closed_eyes.bgra);
            }
        }
    }

    #[test]
    fn supplied_art_keeps_clear_margins_visible_body_and_premultiplied_edges() {
        for size in [190, 285, 380] {
            let art = Art::load(size).unwrap();
            assert_eq!(art.frames.len(), 25);
            for frame in &art.frames {
                assert!(frame.bgra.as_chunks::<4>().0.iter().any(|p| p[3] == 0));
                assert!(frame.bgra.as_chunks::<4>().0.iter().any(|p| p[3] >= 128));
                assert!(
                    frame
                        .bgra
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|p| p[..3].iter().all(|&c| c <= p[3]))
                );
                assert!(frame.foot() > 0.0 && frame.foot() <= size as f64);
                assert_eq!(frame.bgra[3], 0);
                assert!(
                    frame
                        .bgra
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|p| p[3] == 0 || p[3] >= 24)
                );
            }
        }
    }

    #[test]
    fn walking_does_not_shift_the_body_up_and_down_between_foot_poses() {
        let art = Art::load(190).unwrap();
        let baseline = art.foot(WALK_START);
        for frame in WALK_START..FLIGHT_START {
            assert_eq!(art.foot(frame), baseline);
        }
        assert!(
            art.frames[WALK_START..FLIGHT_START]
                .windows(2)
                .any(|p| p[0].bgra != p[1].bgra)
        );
    }

    #[test]
    fn turning_mirrors_color_and_mouse_transparency_together() {
        let sprite = Sprite {
            width: 2,
            height: 2,
            bgra: vec![0, 0, 255, 255, 0, 0, 0, 0, 50, 0, 0, 128, 0, 100, 0, 100],
        };
        let mut painted = vec![0; 16];
        sprite.paint(&mut painted, true, 1.0);
        assert_eq!(
            painted,
            vec![0, 0, 0, 0, 0, 0, 255, 255, 0, 100, 0, 100, 50, 0, 0, 128]
        );
        sprite.paint(&mut painted, false, 1.0);
        assert_eq!(painted, sprite.bgra);
    }
}
