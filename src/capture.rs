use crate::{gesture::Signals, vision::Tracker};
use anyhow::{Context, Result};
use eframe::egui::{ColorImage, Context as UiContext};
use nokhwa::{
    Camera,
    pixel_format::RgbFormat,
    utils::{
        CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType, Resolution,
    },
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Instant,
};

pub fn cameras() -> Result<Vec<nokhwa::utils::CameraInfo>> {
    let mf = nokhwa::query(nokhwa::utils::ApiBackend::MediaFoundation);
    let mut list = mf.unwrap_or_default();
    let extra = crate::directshow::supplement(&mut list);
    if list.is_empty() {
        extra?;
    }
    Ok(list)
}
enum Source {
    MediaFoundation(Camera),
    DirectShow(crate::directshow::Stream),
}
impl Source {
    fn open(device: &str) -> Result<Self> {
        if let Some(id) = device.strip_prefix("dshow:") {
            return Ok(Self::DirectShow(crate::directshow::Stream::open(id)?));
        }
        let desired = CameraFormat::new(Resolution::new(640, 480), FrameFormat::YUYV, 30);
        let format = RequestedFormat::new::<RgbFormat>(RequestedFormatType::Closest(desired));
        let mut camera = Camera::new(CameraIndex::String(device.to_owned()), format)
            .or_else(|_| {
                Camera::new(
                    CameraIndex::String(device.to_owned()),
                    RequestedFormat::new::<RgbFormat>(RequestedFormatType::None),
                )
            })
            .context("Opening selected camera")?;
        camera.open_stream().context("Starting webcam")?;
        Ok(Self::MediaFoundation(camera))
    }
    fn read(&mut self) -> Result<Option<image::RgbImage>> {
        match self {
            Self::DirectShow(stream) => stream.read(),
            Self::MediaFoundation(cam) => Ok(Some(cam.frame()?.decode_image::<RgbFormat>()?)),
        }
    }
}
pub struct Frame {
    pub loss_epoch: u64,
    pub image: ColorImage,
    pub signals: Option<Signals>,
    pub time: Instant,
    pub inference_ms: f32,
}
pub struct Capture {
    pub latest: Arc<Mutex<Option<Result<Frame, String>>>>,
    cancel: Arc<AtomicBool>,
    thread: thread::JoinHandle<()>,
}
impl Capture {
    pub fn start(ctx: UiContext, device: String) -> Self {
        let latest = Arc::new(Mutex::new(None));
        let cancel = Arc::new(AtomicBool::new(false));
        let (slot, stop) = (latest.clone(), cancel.clone());
        let thread = thread::spawn(move || {
            let result = (|| -> Result<()> {
                let model = Tracker::new().context("Loading face models")?;
                if stop.load(Ordering::Acquire) {
                    return Ok(());
                }
                let mut camera = Source::open(&device)?;
                let mut last_frame = Instant::now();
                let mut loss_epoch = 0;
                while !stop.load(Ordering::Acquire) {
                    let Some(mut rgb) = camera.read()? else {
                        anyhow::ensure!(
                            last_frame.elapsed().as_secs() < 10,
                            "Camera has not delivered a frame for 10 seconds. Check the phone stream and restart capture."
                        );
                        continue;
                    };
                    last_frame = Instant::now();
                    let time = Instant::now();
                    image::imageops::flip_horizontal_in_place(&mut rgb);
                    let signals = model.track(&rgb)?;
                    if signals.is_none() {
                        loss_epoch += 1;
                    }
                    let height = (480 * rgb.height() / rgb.width()).max(1);
                    let small = image::imageops::thumbnail(&rgb, 480, height);
                    let image = ColorImage::from_rgb(
                        [small.width() as usize, small.height() as usize],
                        small.as_raw(),
                    );
                    *slot.lock().unwrap() = Some(Ok(Frame {
                        loss_epoch,
                        image,
                        signals,
                        time,
                        inference_ms: time.elapsed().as_secs_f32() * 1000.,
                    }));
                    ctx.request_repaint();
                }
                if let Source::MediaFoundation(mut cam) = camera {
                    cam.stop_stream()?;
                }
                Ok(())
            })();
            if let Err(err) = result {
                *slot.lock().unwrap() = Some(Err(format!("{err:#}")));
                ctx.request_repaint();
            }
        });
        Self {
            latest,
            cancel,
            thread,
        }
    }
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Release);
    }
    pub fn finished(&self) -> bool {
        self.thread.is_finished()
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    #[ignore = "opens the default webcam briefly; run with the camera owner's permission"]
    fn camera_reopens_after_stop() {
        for session in 1..=2 {
            let capture = Capture::start(UiContext::default(), {
                let devices = cameras().unwrap();
                let requested = std::env::var("VISIONMOUSE_TEST_CAMERA").ok();
                let camera = devices
                    .iter()
                    .find(|c| {
                        requested
                            .as_ref()
                            .is_none_or(|name| &c.human_name() == name)
                    })
                    .expect("requested webcam");
                println!("Opening {} ({})", camera.human_name(), camera.description());
                camera.misc()
            });
            let start = Instant::now();
            let frame = loop {
                if let Some(frame) = capture.latest.lock().unwrap().take() {
                    break frame.unwrap();
                }
                assert!(
                    start.elapsed() < Duration::from_secs(20),
                    "No camera frame arrived"
                );
                thread::sleep(Duration::from_millis(20));
            };
            println!(
                "Session {session}: {}x{} preview, {:.1} ms frame processing",
                frame.image.size[0], frame.image.size[1], frame.inference_ms
            );
            capture.stop();
            let stopped = Instant::now();
            while !capture.finished() {
                assert!(
                    stopped.elapsed() < Duration::from_secs(5),
                    "Camera worker did not stop"
                );
                thread::sleep(Duration::from_millis(10));
            }
        }
    }
}
