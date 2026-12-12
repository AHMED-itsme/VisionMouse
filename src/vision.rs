use crate::gesture::Signals;
use anyhow::{Result, ensure};
use image::RgbImage;
use tract_tflite::prelude::*;

type Network = TypedRunnableModel<TypedModel>;
pub struct Tracker {
    detector: Network,
    mesh: Network,
}
#[derive(Clone, Copy)]
struct Square {
    x: f32,
    y: f32,
    side: f32,
}
fn load(bytes: &[u8]) -> Result<Network> {
    Ok(tract_tflite::tflite()
        .model_for_read(&mut &*bytes)?
        .into_optimized()?
        .into_runnable()?)
}
fn sample(img: &RgbImage, region: Square, size: usize, signed: bool) -> Result<Tensor> {
    let mut data = Vec::with_capacity(size * size * 3);
    let scale = region.side / size as f32;
    for j in 0..size {
        for i in 0..size {
            let x = (region.x + (i as f32 + 0.5) * scale).floor() as i32;
            let y = (region.y + (j as f32 + 0.5) * scale).floor() as i32;
            let rgb = if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
                img.get_pixel(x as u32, y as u32).0
            } else {
                [0; 3]
            };
            data.extend(rgb.map(|v| {
                if signed {
                    v as f32 / 127.5 - 1.
                } else {
                    v as f32 / 255.
                }
            }));
        }
    }
    Ok(Tensor::from_shape(&[1, size, size, 3], &data)?)
}
impl Tracker {
    pub fn new() -> Result<Self> {
        Ok(Self {
            detector: load(include_bytes!(
                "../assets/face_detection_short_range.tflite"
            ))?,
            mesh: load(include_bytes!("../assets/face_landmark.tflite"))?,
        })
    }
    pub fn track(&self, img: &RgbImage) -> Result<Option<Signals>> {
        let (w, h) = (img.width() as f32, img.height() as f32);
        let side = w.max(h);
        let full = Square {
            x: (w - side) / 2.,
            y: (h - side) / 2.,
            side,
        };
        let boxes = self
            .detector
            .run(tvec!(sample(img, full, 128, true)?.into()))?;
        let scores = boxes[1].as_slice::<f32>()?;
        let offsets = boxes[0].as_slice::<f32>()?;
        let (index, score) = scores
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        if *score < 1.0 {
            return Ok(None);
        }
        // BlazeFace short-range anchors: two per stride-8 cell, six per stride-16 cell.
        let (cell, grid) = if index < 512 {
            (index / 2, 16)
        } else {
            ((index - 512) / 6, 8)
        };
        let b = &offsets[index * 16..][..16];
        let cx =
            full.x + side * ((cell % grid) as f32 / grid as f32 + 0.5 / grid as f32 + b[0] / 128.);
        let cy =
            full.y + side * ((cell / grid) as f32 / grid as f32 + 0.5 / grid as f32 + b[1] / 128.);
        let span = b[2].max(b[3]) * side / 128. * 1.5;
        if span < 8. {
            return Ok(None);
        }
        let roi = Square {
            x: cx - span / 2.,
            y: cy - span / 2.,
            side: span,
        };
        let out = self.mesh.run(tvec!(sample(img, roi, 192, false)?.into()))?;
        if out[1].as_slice::<f32>()?[0] < 1.0 {
            return Ok(None);
        }
        let pts = out[0].as_slice::<f32>()?;
        ensure!(pts.len() == 468 * 3, "Unexpected face mesh");
        let p = |i: usize| [pts[3 * i], pts[3 * i + 1]];
        let distance = |i, j| {
            let a = p(i);
            let b = p(j);
            (a[0] - b[0]).hypot(a[1] - b[1])
        };
        let nose = p(1);
        Ok(Some(Signals {
            nose: [
                (roi.x + nose[0] * span / 192.) / w,
                (roi.y + nose[1] * span / 192.) / h,
            ],
            eyes: [
                distance(159, 145) / distance(33, 133).max(1.),
                distance(386, 374) / distance(362, 263).max(1.),
            ],
            mouth: distance(13, 14) / distance(61, 291).max(1.),
        }))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detects_open_eyes_in_portrait() {
        let face = image::load_from_memory(include_bytes!("../tests/fixtures/astronaut.png"))
            .unwrap()
            .to_rgb8();
        let tracker = Tracker::new().unwrap();
        let timer = std::time::Instant::now();
        let s = tracker.track(&face).unwrap().expect("face detected");
        println!(
            "Portrait processing: {:?}; signals: {:?}",
            timer.elapsed(),
            s
        );
        assert!(s.nose.iter().all(|n| (0.15..0.85).contains(n)));
        assert!(s.eyes.iter().all(|e| *e > 0.1 && *e < 0.65));
    }
    #[test]
    fn black_frame_has_no_face() {
        let t = Tracker::new().unwrap();
        assert!(t.track(&RgbImage::new(320, 240)).unwrap().is_none());
    }
}
