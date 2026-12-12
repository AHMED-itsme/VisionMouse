use anyhow::Result;
use image::RgbImage;
use nokhwa::utils::{CameraIndex, CameraInfo};
use std::{ffi::c_void, ptr::NonNull};

unsafe extern "C" {
    fn vm_list(
        visitor: extern "C" fn(*mut c_void, *const u16, *const u16),
        context: *mut c_void,
    ) -> i32;
    fn vm_open(id: *const u16, out: *mut *mut c_void, width: *mut i32, height: *mut i32) -> i32;
    fn vm_read(stream: *mut c_void, data: *mut u8, size: usize) -> i32;
    fn vm_step() -> *const std::ffi::c_char;
    fn vm_close(stream: *mut c_void);
}
fn check(hr: i32, action: &str) -> Result<()> {
    if hr < 0 {
        let stage = unsafe { std::ffi::CStr::from_ptr(vm_step()) }.to_string_lossy();
        if stage.contains("RenderStream") {
            anyhow::bail!(
                "Camera found but no compatible video stream is available. For a virtual webcam, start its source stream and try again (HRESULT {hr:#010x})."
            );
        }
        anyhow::bail!("DirectShow {action} failed during {stage} (HRESULT {hr:#010x})");
    }
    Ok(())
}
extern "C" fn collect(context: *mut c_void, id: *const u16, name: *const u16) {
    // vm_list calls synchronously with NUL-terminated COM strings.
    unsafe fn string(p: *const u16) -> String {
        let mut len = 0;
        unsafe {
            while *p.add(len) != 0 {
                len += 1;
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
        }
    }
    let devices = unsafe { &mut *context.cast::<Vec<(String, String)>>() };
    devices.push(unsafe { (string(id), string(name)) });
}
pub fn supplement(existing: &mut Vec<CameraInfo>) -> Result<()> {
    let mut devices: Vec<(String, String)> = Vec::new();
    check(
        unsafe { vm_list(collect, (&mut devices as *mut Vec<_>).cast()) },
        "enumeration",
    )?;
    for (moniker, name) in devices {
        let hardware = moniker.strip_prefix("@device:pnp:");
        if hardware.is_some_and(|path| {
            existing
                .iter()
                .any(|dev| dev.misc().eq_ignore_ascii_case(path))
        }) {
            continue;
        }
        let id = format!("dshow:{moniker}");
        existing.push(CameraInfo::new(
            &name,
            "DirectShow",
            &id,
            CameraIndex::Index(existing.len() as u32),
        ));
    }
    Ok(())
}
pub struct Stream {
    handle: NonNull<c_void>,
    width: u32,
    height: i32,
    data: Vec<u8>,
}
impl Stream {
    pub fn open(moniker: &str) -> Result<Self> {
        let id: Vec<_> = moniker.encode_utf16().chain([0]).collect();
        let (mut handle, mut width, mut height) = (std::ptr::null_mut(), 0, 0);
        check(
            unsafe { vm_open(id.as_ptr(), &mut handle, &mut width, &mut height) },
            "open",
        )?;
        let stride = (width as usize * 3 + 3) & !3;
        Ok(Self {
            handle: NonNull::new(handle).expect("opened stream"),
            width: width as u32,
            height,
            data: vec![0; stride * height.unsigned_abs() as usize],
        })
    }
    pub fn read(&mut self) -> Result<Option<RgbImage>> {
        let hr = unsafe {
            vm_read(
                self.handle.as_ptr(),
                self.data.as_mut_ptr(),
                self.data.len(),
            )
        };
        check(hr, "read")?;
        if hr == 1 {
            return Ok(None);
        }
        Ok(Some(decode_rgb24(&self.data, self.width, self.height)))
    }
}
fn decode_rgb24(data: &[u8], width: u32, height: i32) -> RgbImage {
    let h = height.unsigned_abs();
    let w = width as usize;
    let mut rgb = RgbImage::new(width, h);
    for (y, row) in data.chunks_exact((w * 3 + 3) & !3).enumerate() {
        let dst = if height > 0 { h as usize - 1 - y } else { y };
        let output = &mut rgb.as_mut()[dst * w * 3..(dst + 1) * w * 3];
        for (bgr, pixel) in row[..w * 3].chunks_exact(3).zip(output.chunks_exact_mut(3)) {
            pixel.copy_from_slice(&[bgr[2], bgr[1], bgr[0]]);
        }
    }
    rgb
}
impl Drop for Stream {
    fn drop(&mut self) {
        unsafe { vm_close(self.handle.as_ptr()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn converts_padded_top_down_and_bottom_up_dib_rows() {
        let dib = [3, 2, 1, 0, 6, 5, 4, 0];
        assert_eq!(decode_rgb24(&dib, 1, -2).as_raw(), &[1, 2, 3, 4, 5, 6]);
        assert_eq!(decode_rgb24(&dib, 1, 2).as_raw(), &[4, 5, 6, 1, 2, 3]);
    }
}
