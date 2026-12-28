//! What the analysis worker tells the interface (GitHub #920, `AI/architect_spec_desktop_interface.md`
//! section 4): real numbers or nothing, no score without its face, no camera when no page shows it.

#![allow(
    clippy::unwrap_used,
    reason = "Contractual test suite utilizes direct assertions and unwrap"
)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use arc_swap::ArcSwapOption;
use eframe::egui;
use soos_camera_v4l::{CameraManager, Frame, PixelFormat};
use soos_gui::state::LatestFrameData;
use soos_gui::worker::{spawn_vision_worker, WorkerSharedInput};
use soos_inference_ort::{
    BoundingBox, FaceDetection, FaceDetector, InferenceError, MockEmbeddingExtractor,
    MockFaceDetector, MockPadDetector,
};
use soos_vision::{VisionPipeline, VisionPipelineConfig};
use zeroize::Zeroizing;

use crate::common::{wait_until, SETTLE_TIMEOUT};

/// A camera that gives a new frame at each question and counts what it is asked.
#[derive(Default)]
struct CountingCamera {
    sequence: AtomicUsize,
    questions: AtomicUsize,
    activity: AtomicUsize,
}

impl CameraManager for CountingCamera {
    fn latest_frame(&self) -> Option<Arc<Frame>> {
        self.questions.fetch_add(1, Ordering::SeqCst);
        // A camera is slower than a question: otherwise the worker never sleeps.
        thread::sleep(Duration::from_millis(2));
        let sequence = self.sequence.fetch_add(1, Ordering::SeqCst) as u64;
        // Sharp enough for a face to be read.
        let pixels = (0..320 * 240 * 3).map(|i: u32| (i % 251) as u8).collect();
        Some(Arc::new(Frame::new(
            pixels,
            320,
            240,
            0,
            PixelFormat::Rgb24,
            sequence,
        )))
    }

    fn is_ready(&self) -> bool {
        true
    }

    fn notify_activity(&self) {
        self.activity.fetch_add(1, Ordering::SeqCst);
    }

    fn stop(&self) {}
}

/// A detector that answers what the test last asked for.
#[derive(Clone, Copy)]
enum Scene {
    Face,
    Empty,
    Broken,
    /// A face, then nobody, in turn.
    Coming(bool),
}

struct SceneDetector(Arc<Mutex<Scene>>);

impl FaceDetector for SceneDetector {
    fn detect(&self, rgb: &[u8], w: u32, h: u32) -> Result<Vec<FaceDetection>, InferenceError> {
        let mut scene = self.0.lock().unwrap();
        if let Scene::Coming(there) = &mut *scene {
            *there = !*there;
        }
        match *scene {
            Scene::Coming(true) => {
                MockFaceDetector::new_centered_face(320, 240, 0.9).detect(rgb, w, h)
            }
            Scene::Face => Ok(vec![FaceDetection {
                box_: BoundingBox {
                    x1: 100.0,
                    y1: 60.0,
                    x2: 220.0,
                    y2: 200.0,
                },
                score: 0.9,
                landmarks: None,
            }]),
            Scene::Empty | Scene::Coming(false) => Ok(Vec::new()),
            Scene::Broken => Err(InferenceError::DetectionFailed("broken on purpose".into())),
        }
    }
}

struct Bench {
    camera: Arc<CountingCamera>,
    scene: Arc<Mutex<Scene>>,
    input: Arc<WorkerSharedInput>,
    slot: Arc<ArcSwapOption<LatestFrameData>>,
    running: Arc<AtomicBool>,
}

impl Bench {
    fn start(scene: Scene, input: WorkerSharedInput) -> Self {
        let bench = Self {
            camera: Arc::default(),
            scene: Arc::new(Mutex::new(scene)),
            input: Arc::new(input),
            slot: Arc::new(ArcSwapOption::empty()),
            running: Arc::new(AtomicBool::new(true)),
        };
        let camera: Arc<dyn CameraManager> = bench.camera.clone();
        let pipeline = Arc::new(VisionPipeline::new(
            Arc::new(SceneDetector(bench.scene.clone())),
            Arc::new(MockPadDetector::new_live()),
            Arc::new(MockEmbeddingExtractor::new(128)),
            VisionPipelineConfig::default(),
        ));
        spawn_vision_worker(
            camera,
            pipeline,
            bench.slot.clone(),
            bench.input.clone(),
            bench.running.clone(),
            egui::Context::default(),
        )
        .unwrap();
        bench
    }

    fn show(&self, scene: Scene) {
        *self.scene.lock().unwrap() = scene;
    }

    /// Waits for a frame analysed after this call that fits `what`.
    fn next(&self, what: impl Fn(&LatestFrameData) -> bool) -> Arc<LatestFrameData> {
        let after = self.slot.load().as_ref().map(|f| f.sequence);
        let fits = || {
            let latest = self.slot.load_full()?;
            (Some(latest.sequence) > after && what(&latest)).then_some(latest)
        };
        wait_until(SETTLE_TIMEOUT, || fits().is_some());
        fits().or_else(|| self.slot.load_full()).unwrap()
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
    }
}

/// DUI40: when no page shows the camera, the worker neither asks for pictures nor keeps the camera
/// awake, and it starts again as soon as a page needs it.
#[test]
fn test_dui40_no_page_with_a_picture_means_no_camera_at_all() {
    let input = WorkerSharedInput::default();
    input.camera_idle.store(true, Ordering::Release);
    let bench = Bench::start(Scene::Face, input);
    thread::sleep(Duration::from_millis(120));
    assert_eq!(bench.camera.activity.load(Ordering::SeqCst), 0);
    assert_eq!(bench.camera.questions.load(Ordering::SeqCst), 0);
    assert!(bench.slot.load().is_none());

    bench.input.camera_idle.store(false, Ordering::Release);
    wait_until(SETTLE_TIMEOUT, || bench.slot.load().is_some());
    assert!(bench.camera.activity.load(Ordering::SeqCst) > 0);

    bench.input.camera_idle.store(true, Ordering::Release);
    thread::sleep(Duration::from_millis(60));
    let asked = bench.camera.questions.load(Ordering::SeqCst);
    let sequence = bench.slot.load().as_ref().map(|f| f.sequence);
    thread::sleep(Duration::from_millis(60));
    assert_eq!(bench.camera.questions.load(Ordering::SeqCst), asked);
    assert_eq!(bench.slot.load().as_ref().map(|f| f.sequence), sequence);
}

/// DUI41: a score belongs to the face of the frame. It leaves with that face, also when the picture
/// could not be analysed.
#[test]
fn test_dui41_the_score_leaves_with_the_face() {
    for gone in [Scene::Empty, Scene::Broken] {
        let input = WorkerSharedInput::default();
        *input.live_match_score.lock().unwrap() = Some(0.83);
        let bench = Bench::start(gone, input);
        bench.next(|_| true);
        assert_eq!(*bench.input.live_match_score.lock().unwrap(), None);
    }
}

/// DUI42: a rate that was not counted and a time that was not measured are not known. They are
/// never 0, and an analysis that failed says so instead of looking like an empty room.
#[test]
fn test_dui42_unknown_numbers_are_unknown() {
    let bench = Bench::start(Scene::Empty, WorkerSharedInput::default());
    let first = bench.next(|_| true);
    assert_eq!(first.fps, None, "nothing was counted yet");
    assert!(first.pipeline_latency_ms.is_some_and(|ms| ms > 0.0));
    assert!(!first.failed);

    bench.show(Scene::Broken);
    let broken = bench.next(|f| f.failed);
    assert!(broken.failed);
    assert_eq!(broken.pipeline_latency_ms, None);
    assert!(broken.detections.is_empty());

    bench.show(Scene::Empty);
    let counted = bench.next(|f| f.fps.is_some());
    assert!(counted.fps.is_some_and(|rate| rate > 1.0));
    assert!(!counted.failed);
}

/// DUI114: the picture and the score that the window takes come from the same analysis: a score never
/// stands beside a picture without a face, and a face never stands without its score.
#[test]
fn test_dui114_the_score_and_the_picture_come_together() {
    let input = WorkerSharedInput::default();
    *input.match_reference.lock().unwrap() = Some(Zeroizing::new(vec![0.1; 128]));
    let bench = Bench::start(Scene::Coming(false), input);
    bench.next(|f| f.detections.len() == 1);
    let (mut faces, mut nobody) = (0, 0);
    let end = std::time::Instant::now() + Duration::from_millis(400);
    while std::time::Instant::now() < end {
        thread::sleep(Duration::from_micros(200));
        let (frame, score) = bench.input.take(&bench.slot);
        let frame = frame.unwrap();
        assert_eq!(frame.detections.len() == 1, score.is_some(), "{frame:?}");
        if score.is_some() {
            faces += 1;
        } else {
            nobody += 1;
        }
    }
    assert!(faces > 10 && nobody > 10, "{faces} {nobody}");
}
