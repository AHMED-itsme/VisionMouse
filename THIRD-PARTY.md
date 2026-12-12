# Third-party assets

The face detector and landmark weights originate in the MediaPipe 0.10.14 distribution shipped with the original VisionMouse build. The source filenames are `modules/face_detection/face_detection_short_range.tflite` and `modules/face_landmark/face_landmark.tflite`. The bundled [MediaPipe license](assets/MEDIAPIPE-LICENSE.txt) accompanies the models. [MediaPipe project](https://github.com/google-ai-edge/mediapipe)

The Rust edition uses adapted TFLite graphs. Constant float16 weights were expanded to float32, and each PReLU was expressed as `relu(x) + alpha * (x - relu(x))` for the tract backend. These changes preserve the trained parameters.

The test portrait is a cropped and resized copy of the public-domain NASA portrait of astronaut Eileen Collins distributed by scikit-image. It is used for offline verification and is excluded from the release executable. [Image provenance](https://scikit-image.org/docs/stable/api/skimage.data.html#skimage.data.astronaut)

The VisionMouse eye-and-pointer emblem was generated for this edition using the original PFE logo as a reference. Rust dependency versions are recorded in Cargo.lock. Each crate retains its upstream license.

