<p align="center"><img src="assets/window-icon.png" width="100" alt="VisionMouse circuit-eye logo"></p>

<h1 align="center">VisionMouse</h1>
<p align="center">Hands-free mouse control for Windows, built in Rust.</p>
<p align="center">
  <img alt="Platform: Windows x64" src="https://img.shields.io/badge/platform-Windows%20x64-29485a">
  <a href="https://github.com/AHMED-itsme/VisionMouse/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/AHMED-itsme/VisionMouse?color=188271"></a>
  <a href="LICENSE"><img alt="License: PolyForm Noncommercial" src="https://img.shields.io/badge/license-PolyForm%20Noncommercial-27665e"></a>
</p>

Lean to steer the pointer, blink twice to click, and open your mouth to pause. A regular webcam supplies the video. Face tracking runs on your computer and camera frames stay in memory.

**[Download for Windows](https://github.com/AHMED-itsme/VisionMouse/releases/latest)** · [First session](#first-session) · [Build from source](#build-and-run) · [Roadmap](#roadmap)

## From our PFE to Rust

VisionMouse began as our team's Python **Projet de fin d’études (PFE)**. We developed the original project together, including **Chamseddine Bichri** and the maintainer of this repository, **[AHMED-itsme](https://github.com/AHMED-itsme)**. This repository is the Rust rebuild of that team project. It carries forward our face-to-mouse gesture design and uses Google's MediaPipe face models.

## What changed in the rebuild?

| Change | What it brings |
| --- | --- |
| Native Rust executable | The models and UI ship in one 29.6 MB executable. The Python distribution occupied 664.3 MB unpacked. Users can launch the Windows build without installing Python. |
| Camera worker with explicit start and stop | Tracking runs separately from the interface. Stopping a session releases the webcam so another app can use it. |
| Gesture logic independent of Windows input | Practice mode and desktop mode share the same recognition logic. Timed input sequences can be tested without moving anyone's pointer. |
| More predictable controls | A held blink produces one right-click. Scrolling is rate-limited, pointer speed accounts for frame timing, and loss of tracking returns control to practice mode. |
| Redesigned desktop UI | A guided practice target, live eye and mouth meters, saved settings, an optional overlay, and an F8 pause shortcut help users tune a session. |

![VisionMouse control room](docs/control-room.png)

Choose **Try gesture demo** for a camera-free walkthrough. Simulated head, eye, and mouth measurements drive the same gesture engine used in a live session.

![Practice demonstration with simulated signals](docs/gesture-demo.gif)

## Phone and virtual webcams in v0.2.1

Start streaming in Plugcam, then open the VisionMouse control room, choose **Refresh cameras**, select **Plugcam Camera**, and start capture. The Windows build now discovers DirectShow video sources alongside Media Foundation webcams. The DirectShow adapter is compiled into VisionMouse. Plugcam capture, release, and reopening were verified on Windows.

## New in v0.2.0

- **Pick your webcam.** Choose a named device in the control room. Use **Refresh cameras** after connecting a webcam. Switching an active session releases the old device and opens the selected one with desktop input disabled. Set your neutral position again before enabling desktop control.
- **Preview from the floating overlay.** Enable **Status overlay**, then select **Show camera preview** inside it. The overlay displays the mirrored feed from the active camera. Clear the checkbox to return to the compact status view.
- **Resume from your new posture.** Pause before adjusting your chair. Resume with F8, the Resume button, or the mouth gesture, then face the camera and hold still briefly with your eyes open. VisionMouse holds all pointer, click and scroll output until it captures your new center. If tracking drops during this step, recalibrate in practice.
- **Make mouth pause optional.** In **Settings**, clear **Pause with mouth gesture** and choose **Save settings** to keep that preference. F8 and the on-screen pause button still work.

## First session

1. Open VisionMouse and select **Start camera**. Sit facing your selected webcam with both eyes visible.
2. Look straight ahead and select **Set neutral position**. In **Practice**, lean gently to move the mint pointer. Select a target with two short blinks, then try scrolling with one eye closed.
3. Select **Enable desktop control** when comfortable. **F8** pauses and resumes while the app is running. **Stop camera** ends the session. After losing the face, the app returns to practice and asks you to enable desktop control again.

| Gesture | Action |
| --- | --- |
| Lean away from the neutral position | Move the pointer. Distance controls speed. |
| Blink twice | Left click |
| Close both eyes for 0.8 seconds | One right click per closure |
| Close one eye and keep the other open | Scroll up or down |
| Open your mouth (when enabled), or press F8 | Pause or resume and recenter |

**Settings** includes eye and mouth measurements while a face is visible. Adjust the thresholds to suit your resting expression, then choose **Save settings**. Preferences live in `%LOCALAPPDATA%\VisionMouse\settings.json`. Calibration belongs to the current camera session.

## Build and run

Use 64-bit Windows, a webcam supported by Windows Media Foundation, and a recent stable Rust toolchain. For standard MSVC Rust installations, install Visual Studio C++ Build Tools with the Windows SDK. Run these commands from the directory containing `Cargo.toml`.

```powershell
cargo test --locked --release
cargo run --locked --release
```

The standalone executable is `target/release/visionmouse.exe`. Its logo, detector and landmark model are embedded. The CI workflow builds and tests on Windows and produces a downloadable artifact.

## How it works

| Component | Responsibility |
| --- | --- |
| `capture.rs` | Open the selected camera on demand through Nokhwa, mirror incoming frames, process them on a worker, and deliver the latest preview and measurements. |
| `vision.rs` | Run the MediaPipe short-range face detector and 468-point face mesh with tract. Measure nose position, eyelid opening relative to eye width, and lip opening relative to mouth width. |
| `gesture.rs` | Convert measurements into timed clicks, scrolling, pause events, and smoothed pointer velocity. |
| `app.rs` | Manage calibration, practice, desktop control, settings, tray and optional status overlay with egui. |
| `input.rs` | Send desktop actions through Win32 SendInput and read the pause shortcut. |

The PFE's contribution is the mapping from facial movement to mouse interaction. This edition adds a practice environment, explicit desktop activation, frame-rate-aware movement, timed scrolling, single-fire right-clicks and a reset when tracking is lost. Google supplies the trained face models. Attribution and model preparation details are in [Third-party assets](THIRD-PARTY.md).

## Operating limits

Tracking uses the highest-confidence face and a square, unrotated crop. Use one person, an upright head and even lighting. Glasses, occlusion and head tilt can affect blink detection. If the camera is busy or disconnected, stop the session, make the camera available in Windows, and restart it. Desktop control is intended for ordinary applications in the current Windows session.

## Local verification

For v0.2.0, ten offline tests passed, including the stable-center resume and disabled mouth gesture cases. The selected HP HD Camera opened, delivered frames, stopped and reopened. The overlay preview toggle was exercised in the Windows app. Switching between two physical webcams still needs hardware validation.

For the v0.1.0 baseline on an Intel Core i5-1145G7 Windows laptop, the release executable measured **29.6 MB**, down from **664.3 MB** for the original packaged folder. Both sizes are uncompressed. Eight offline tests passed, including checks on a blank frame, a face portrait, held eye closure, double blinks, scrolling and movement across frame rates.

An additional hardware check opened the HP HD Camera, received a frame, stopped capture, then repeated the cycle successfully. Frame processing measured 31.3 and 31.7 ms for those two samples. The check excluded display and desktop input. A live evaluation of gesture accuracy, comfort and end-to-end pointer latency is still pending.

Run the optional camera check locally with `cargo test --locked --release camera_reopens_after_stop -- --ignored --nocapture`. It opens the default webcam briefly and discards the frames.



## Roadmap

Development will continue as we test VisionMouse with more people and webcams. Upcoming work includes measuring accidental clicks during longer sessions, testing low light and glasses, and using those results to refine calibration and gesture thresholds. Feedback is welcome in [GitHub Issues](https://github.com/AHMED-itsme/VisionMouse/issues).

## License

Original VisionMouse code is available under the **PolyForm Noncommercial License 1.0.0**. Commercial use of that code requires separate permission. Third-party models, dependencies, and test assets retain their respective terms. See the [full license](LICENSE) and [third-party credits](THIRD-PARTY.md).
