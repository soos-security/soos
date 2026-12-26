//! Wayland layer-shell loop: the only module touching the compositor.
//!
//! swaylock-plugin runs this program with a private Wayland connection (`WAYLAND_SOCKET`) and
//! expects "a full-size background layer surface for each Wayland output" (`swaylock-plugin(1)`,
//! `--command`); it restarts the program whenever it closes that connection. The widget therefore:
//!
//! - binds `wl_compositor`, `wl_shm` and `zwlr_layer_shell_v1` only, and **no seat** (no keyboard,
//!   pointer or touch object: it can neither read nor send input);
//! - creates one background layer surface per output (at most `MAX_OUTPUTS`), anchored to every
//!   edge, `KeyboardInteractivity::None`;
//! - draws with one shared-memory buffer per surface, and a second one only while the compositor
//!   still holds the first ([`crate::layout::needs_extra_buffer`], at most
//!   [`crate::layout::MAX_BUFFERS_PER_SURFACE`]), within the pixel budgets of [`crate::layout`];
//!   each buffer has its own pool of exactly [`crate::layout::slot_len`] bytes (no pool ever
//!   grows, so a failed allocation leaves nothing behind and is retried like a busy buffer);
//!   a buffer is painted fully once and then only the widget box;
//! - redraws every `AMBIENT_REPAINT_MS` only while the scene animates (idle draws nothing);
//! - reads the lock state on one poller thread through `soos-lockstatus` (coordinated per user);
//! - re-reads the intruder alarm signal every `ALARM_WATCH_POLL_MS` on the main thread
//!   (GitHub #743 part 4b) and, while it is live, strobes the red edge vignette of
//!   [`crate::vignette`] on every output from one timer on absolute deadlines.

use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::TrySendError;
use std::time::{Duration, Instant};

use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::channel::{
    self, Event as ChannelEvent, SyncSender,
};
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::calloop::{EventLoop, LoopHandle, RegistrationToken};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::{wl_output, wl_shm, wl_surface};
use smithay_client_toolkit::reexports::client::{Connection, QueueHandle};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
    LayerSurfaceConfigure,
};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::slot::{Buffer, SlotPool};
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_compositor, delegate_layer, delegate_output, delegate_registry, delegate_shm,
    registry_handlers,
};
use soos_lock_eyes::design::Design;
use soos_lockstatus::alarm::{alarm_live, unix_now_ms, ALARM_WATCH_POLL_MS};
use soos_lockstatus::motion::{MotionPrefs, AMBIENT_REPAINT_MS};
use soos_lockstatus::poll::Poller;
use soos_lockstatus::view::LockView;

use crate::layout::{
    buffer_len, needs_extra_buffer, slot_len, Layout, Rect, MAX_OUTPUTS, MAX_TOTAL_PIXELS,
};
use crate::lost_sign::{paint_lost_sign, sign_rects, widget_lines};
use crate::palette::ground;
use crate::raster::Canvas;
use crate::render::{paint_full_over, paint_widget_over};
use crate::scene::Scene;
use crate::vignette::{
    paint_vignette, vignette_cache_bytes, VignetteCache, VignetteState, MAX_VIGNETTE_CACHE_BYTES,
};
use soos_lockstatus::lost_mode::{query_lost_mode_sign, LOST_MODE_SIGN_POLL_MS};

/// Failed sign polls in a row after which the widget hides the lost-mode sign (GitHub #908).
const SIGN_FAILURES_TO_HIDE: u32 = 3;

/// Delay before every exit 1, so that swaylock-plugin (which restarts its background program
/// whenever it closes the connection) restarts a broken setup at most about once per second.
pub const SETUP_FAILURE_EXIT_DELAY_MS: u64 = 1000;

/// Layer-shell namespace of the widget surfaces.
pub const LAYER_NAMESPACE: &str = "soos-lock-widget";

/// Views queued from the poller thread at most (the thread keeps the newest unsent one).
const CHANNEL_BOUND: usize = 4;

/// Why the widget stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    /// The compositor closed every surface: a normal end (exit 0 after
    /// [`SETUP_FAILURE_EXIT_DELAY_MS`], like [`Exit::Disconnected`]).
    Closed,
    /// The Wayland connection failed or was closed (the lock normally ended): exit 0, after
    /// [`SETUP_FAILURE_EXIT_DELAY_MS`] so that a connection broken for another reason cannot make
    /// swaylock-plugin restart the widget in a tight loop.
    Disconnected,
    /// The Wayland setup failed (exit 1 after [`SETUP_FAILURE_EXIT_DELAY_MS`]).
    Setup(&'static str),
    /// The lock-state poller stopped (exit 1 after the same delay, so that swaylock-plugin
    /// restarts the widget with a fresh poller).
    PollerGone,
}

/// Configuration of one run.
#[derive(Debug, Clone)]
pub struct WidgetConfig {
    /// Daemon socket.
    pub socket: PathBuf,
    /// `$XDG_RUNTIME_DIR` (coordination of the lock-status clients of the user).
    pub runtime_dir: Option<PathBuf>,
    /// Caller UID.
    pub uid: u32,
    /// Requested poll interval (clamped by the poller).
    pub interval_ms: u64,
    /// Resolved motion preference.
    pub prefs: MotionPrefs,
    /// The user's design (GitHub #1008).
    pub design: Design,
}

/// One shared-memory buffer of the configured size in its own pool.
struct ShmBuffer {
    /// Declared before `pool`: dropped first.
    buffer: Buffer,
    pool: SlotPool,
    /// Whether the buffer was painted fully once.
    painted: bool,
    /// The vignette state last written into this buffer (`None` = never painted).
    vignette_painted: Option<bool>,
}

impl ShmBuffer {
    /// One ARGB8888 buffer of `width` × `height` in a pool of exactly [`slot_len`] bytes; `None`
    /// on any failure (nothing is kept).
    fn new(shm: &Shm, width: u32, height: u32) -> Option<Self> {
        let len = slot_len(width, height)?;
        let w = i32::try_from(width).ok()?;
        let h = i32::try_from(height).ok()?;
        let stride = i32::try_from(u64::from(width).saturating_mul(4)).ok()?;
        let mut pool = SlotPool::new(len, shm).ok()?;
        let (buffer, _) = pool
            .create_buffer(w, h, stride, wl_shm::Format::Argb8888)
            .ok()?;
        Some(Self {
            buffer,
            pool,
            painted: false,
            vignette_painted: None,
        })
    }

    /// Whether the compositor no longer holds the buffer (it can be drawn).
    fn is_free(&mut self) -> bool {
        self.buffer.canvas(&mut self.pool).is_some()
    }
}

/// One output's layer surface and its buffers.
struct OutputSurface {
    output: wl_output::WlOutput,
    layer: LayerSurface,
    /// Buffers of the configured size (one after configure, at most `MAX_BUFFERS_PER_SURFACE`).
    buffers: Vec<ShmBuffer>,
    layout: Option<Layout>,
    pixels: u64,
    /// The vignette colours of the configured size, built at the first frame that wants the
    /// vignette on; dropped with the buffers when the size changes.
    vignette: Option<VignetteCache>,
    /// The cache of the configured size was refused (over `MAX_VIGNETTE_CACHE_BYTES` with the
    /// other surfaces, or not allocated): no vignette on this surface until the size changes.
    vignette_refused: bool,
    /// State of the alarm vignette in the last buffer given to the compositor.
    vignette_shown: Option<bool>,
}

struct Widget {
    registry: RegistryState,
    outputs: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    surfaces: Vec<OutputSurface>,
    design: Design,
    scene: Scene,
    started: Instant,
    handle: LoopHandle<'static, Widget>,
    timer_armed: bool,
    draw_requested: bool,
    outputs_reported: bool,
    skip_reported: bool,
    /// The intruder alarm strobe state (one for every output).
    alarm: VignetteState,
    /// The armed strobe timer, at most one.
    strobe: Option<RegistrationToken>,
    /// The lines of the steady lost-mode sign (GitHub #908): empty while hidden.
    lost_lines: Vec<String>,
    /// Whether the one vignette stderr line of the run was written.
    vignette_reported: bool,
    exit: Option<Exit>,
}

/// Runs the widget until the compositor closes it or a fatal error occurs.
#[must_use]
pub fn run(config: &WidgetConfig) -> Exit {
    match setup_and_run(config) {
        Ok(exit) | Err(exit) => exit,
    }
}

/// Whether `WAYLAND_SOCKET`, when set, names an open socket descriptor of this process.
///
/// `Connection::connect_to_env` adopts that descriptor as is; a stale number would make it own
/// (and later close) a descriptor that does not exist, which the standard library treats as a
/// fatal I/O-safety violation. Checked through `/proc/self/fd` with the standard library only.
fn wayland_socket_is_valid() -> bool {
    use std::os::unix::fs::FileTypeExt;
    let Some(value) = std::env::var_os("WAYLAND_SOCKET") else {
        return true;
    };
    let Some(fd) = value.to_str().and_then(|v| v.parse::<u32>().ok()) else {
        return false;
    };
    std::fs::metadata(format!("/proc/self/fd/{fd}")).is_ok_and(|meta| meta.file_type().is_socket())
}

fn setup_and_run(config: &WidgetConfig) -> Result<Exit, Exit> {
    if !wayland_socket_is_valid() {
        return Err(Exit::Setup("WAYLAND_SOCKET is not an open socket"));
    }
    let conn = Connection::connect_to_env()
        .map_err(|_| Exit::Setup("cannot connect to the Wayland compositor"))?;
    let (globals, queue) =
        registry_queue_init::<Widget>(&conn).map_err(|_| Exit::Setup("Wayland registry failed"))?;
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh)
        .map_err(|_| Exit::Setup("wl_compositor is not available"))?;
    let layer_shell = LayerShell::bind(&globals, &qh)
        .map_err(|_| Exit::Setup("wlr-layer-shell is not available"))?;
    let shm = Shm::bind(&globals, &qh).map_err(|_| Exit::Setup("wl_shm is not available"))?;
    let mut event_loop: EventLoop<'static, Widget> =
        EventLoop::try_new().map_err(|_| Exit::Setup("event loop creation failed"))?;
    let handle = event_loop.handle();
    WaylandSource::new(conn, queue)
        .insert(handle.clone())
        .map_err(|_| Exit::Setup("Wayland event source failed"))?;

    let (sender, receiver) = channel::sync_channel::<LockView>(CHANNEL_BOUND);
    handle
        .insert_source(receiver, |event, (), widget: &mut Widget| match event {
            ChannelEvent::Msg(view) => {
                let now = widget.now_ms();
                widget.scene.update(view, now);
                widget.draw_requested = true;
            }
            ChannelEvent::Closed => {
                widget.scene.update(LockView::UNAVAILABLE, widget.now_ms());
                widget.draw_requested = true;
                widget.exit = Some(Exit::PollerGone);
            }
        })
        .map_err(|_| Exit::Setup("poller channel failed"))?;
    spawn_poller(config, sender).map_err(|()| Exit::PollerGone)?;

    // The lost-mode sign (GitHub #908): its own poller thread; a failure leaves it hidden.
    let (sign_sender, sign_receiver) = channel::sync_channel::<Vec<String>>(CHANNEL_BOUND);
    let sign_source = handle.insert_source(sign_receiver, |event, (), widget: &mut Widget| {
        if let ChannelEvent::Msg(lines) = event {
            widget.set_lost_lines(lines);
        }
    });
    if sign_source.is_ok() {
        spawn_sign_poller(config, sign_sender);
    }

    // The alarm read timer: always armed, the only alarm I/O (a bounded read on the main thread).
    let runtime_dir = config.runtime_dir.clone();
    let uid = config.uid;
    let alarm_timer =
        handle.insert_source(Timer::immediate(), move |_, (), widget: &mut Widget| {
            let live = alarm_live(runtime_dir.as_deref(), uid, unix_now_ms());
            widget.alarm_read(live);
            TimeoutAction::ToDuration(Duration::from_millis(ALARM_WATCH_POLL_MS))
        });

    let started = Instant::now();
    let mut widget = Widget {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        compositor,
        layer_shell,
        shm,
        surfaces: Vec::new(),
        design: config.design,
        scene: Scene::new(config.prefs, 0),
        started,
        handle,
        timer_armed: false,
        draw_requested: false,
        outputs_reported: false,
        skip_reported: false,
        alarm: VignetteState::new(config.prefs.reduced),
        strobe: None,
        lost_lines: Vec::new(),
        vignette_reported: false,
        exit: None,
    };
    if alarm_timer.is_err() {
        // Fail-off: the widget runs without the vignette.
        widget.report_vignette();
    }
    loop {
        if event_loop.dispatch(None, &mut widget).is_err() {
            // Normally swaylock-plugin went away because the lock ended.
            return Ok(Exit::Disconnected);
        }
        if widget.draw_requested {
            widget.draw_requested = false;
            widget.redraw();
        }
        if let Some(exit) = widget.exit {
            return Ok(exit);
        }
    }
}

/// Starts the poller thread: it sends only views that differ from the last one delivered, never
/// blocks on the channel (a full channel retries with the newest poll, so a stale view is never
/// delivered late); it ends when the widget drops the receiver.
fn spawn_poller(config: &WidgetConfig, sender: SyncSender<LockView>) -> Result<(), ()> {
    let mut poller = Poller::new(
        config.socket.clone(),
        config.runtime_dir.clone(),
        config.uid,
        config.interval_ms,
    );
    std::thread::Builder::new()
        .name("soos-lock-poll".to_string())
        .spawn(move || {
            let mut sent: Option<LockView> = None;
            loop {
                let (view, delay) = poller.poll();
                if sent != Some(view) {
                    match sender.try_send(view) {
                        Ok(()) => sent = Some(view),
                        Err(TrySendError::Full(_)) => {}
                        Err(TrySendError::Disconnected(_)) => return,
                    }
                }
                std::thread::sleep(delay);
            }
        })
        .map(|_| ())
        .map_err(|_| ())
}

/// Starts the lost-mode sign poller thread (GitHub #908): one bounded exchange every
/// `LOST_MODE_SIGN_POLL_MS`, the widget lines sent only when they change; any failure counts as
/// hidden. It ends when the widget drops the receiver. A failed spawn leaves the sign hidden.
fn spawn_sign_poller(config: &WidgetConfig, sender: SyncSender<Vec<String>>) {
    let socket = config.socket.clone();
    let uid = config.uid;
    let _ignored = std::thread::Builder::new()
        .name("soos-lock-sign".to_string())
        .spawn(move || {
            let mut sent: Option<Vec<String>> = None;
            let mut failures = 0_u32;
            loop {
                // A failed poll keeps what is shown; only an explicit answer, or
                // `SIGN_FAILURES_TO_HIDE` failures in a row, changes it (no blink).
                let lines = match query_lost_mode_sign(
                    &socket,
                    uid,
                    Duration::from_millis(soos_lockstatus::EXCHANGE_BUDGET_MS),
                ) {
                    Ok(view) => {
                        failures = 0;
                        widget_lines(&view)
                    }
                    Err(_) => {
                        failures = failures.saturating_add(1);
                        if failures < SIGN_FAILURES_TO_HIDE {
                            std::thread::sleep(Duration::from_millis(LOST_MODE_SIGN_POLL_MS));
                            continue;
                        }
                        Vec::new()
                    }
                };
                if sent.as_ref() != Some(&lines) {
                    match sender.try_send(lines.clone()) {
                        Ok(()) => sent = Some(lines),
                        Err(TrySendError::Full(_)) => {}
                        Err(TrySendError::Disconnected(_)) => return,
                    }
                }
                std::thread::sleep(Duration::from_millis(LOST_MODE_SIGN_POLL_MS));
            }
        });
}

impl Widget {
    /// A new lost-mode sign: every buffer is repainted fully at the next draw.
    fn set_lost_lines(&mut self, lines: Vec<String>) {
        if self.lost_lines == lines {
            return;
        }
        self.lost_lines = lines;
        for surface in &mut self.surfaces {
            for buffer in &mut surface.buffers {
                buffer.painted = false;
            }
        }
        self.draw_requested = true;
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn create_surface(&mut self, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        if self.surfaces.len() >= MAX_OUTPUTS {
            if !self.outputs_reported {
                // Once per run, never the state.
                self.outputs_reported = true;
                let _ignored = writeln!(
                    std::io::stderr(),
                    "soos-lock-widget: more than {MAX_OUTPUTS} outputs; the others show no widget"
                );
            }
            return;
        }
        let surface = self.compositor.create_surface(qh);
        let layer = self.layer_shell.create_layer_surface(
            qh,
            surface,
            Layer::Background,
            Some(LAYER_NAMESPACE),
            Some(&output),
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, 0);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();
        self.surfaces.push(OutputSurface {
            output,
            layer,
            buffers: Vec::new(),
            layout: None,
            pixels: 0,
            vignette: None,
            vignette_refused: false,
            vignette_shown: None,
        });
    }

    /// (Re)allocates the first buffer of surface `index` for `width` × `height` within the
    /// budgets (a second one is allocated by [`Self::draw_all`] only when needed); a surface over a
    /// budget (or whose shared memory cannot be allocated) keeps no buffer and is not drawn.
    /// Returns whether the surface can be drawn.
    fn configure_surface(&mut self, index: usize, width: u32, height: u32) -> bool {
        let others = self
            .surfaces
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .map(|(_, s)| s.pixels)
            .fold(0u64, u64::saturating_add);
        let shm = &self.shm;
        let Some(surface) = self.surfaces.get_mut(index) else {
            return true;
        };
        if surface
            .layout
            .is_some_and(|l| l.width == width && l.height == height)
        {
            return true;
        }
        surface.buffers.clear();
        surface.layout = None;
        surface.pixels = 0;
        surface.vignette = None;
        surface.vignette_refused = false;
        let pixels = u64::from(width).saturating_mul(u64::from(height));
        if buffer_len(width, height).is_none() {
            return false;
        }
        if others.saturating_add(pixels) > MAX_TOTAL_PIXELS {
            return false;
        }
        let Some(first) = ShmBuffer::new(shm, width, height) else {
            return false;
        };
        surface.buffers.push(first);
        surface.layout = Layout::for_surface(width, height, self.design);
        surface.pixels = pixels;
        surface.layout.is_some()
    }

    /// Draws the frame of `now` on every surface; returns whether a surface had no free buffer
    /// (a retry is needed). A released buffer is reused; when the compositor still holds every
    /// buffer and the policy allows, a second one is allocated (painted fully on its first use); a
    /// failed allocation is treated like a busy buffer. While the alarm vignette is on, it is
    /// painted under the widget; a buffer whose vignette state differs from the wanted one gets
    /// its four bands repainted and damaged.
    fn draw_all(&mut self, now: u64) -> bool {
        let frame = self.scene.frame(now);
        let vignette_on = self.alarm.on(now);
        if vignette_on {
            self.ensure_vignette_caches();
        }
        let mut retry = false;
        let shm = &self.shm;
        let lost_lines = &self.lost_lines;
        for surface in &mut self.surfaces {
            let Some(layout) = surface.layout else {
                continue;
            };
            let mut free = surface.buffers.iter_mut().position(ShmBuffer::is_free);
            if needs_extra_buffer(surface.buffers.len(), free.is_some()) {
                if let Some(extra) = ShmBuffer::new(shm, layout.width, layout.height) {
                    surface.buffers.push(extra);
                    free = surface.buffers.len().checked_sub(1);
                }
            }
            let Some(ShmBuffer {
                buffer,
                pool,
                painted,
                vignette_painted,
            }) = free.and_then(|index| surface.buffers.get_mut(index))
            else {
                retry = true;
                continue;
            };
            let Some(mut canvas) = buffer
                .canvas(pool)
                .and_then(|bytes| Canvas::new(bytes, layout.width, layout.height))
            else {
                retry = true;
                continue;
            };
            let cache = surface.vignette.as_ref();
            let wanted = vignette_on && cache.is_some();
            let vignette = cache.map(|cache| (cache, wanted));
            let wl_surface = surface.layer.wl_surface();
            let coord = |v: u32| i32::try_from(v).unwrap_or(i32::MAX);
            let damage = |rect: Rect| {
                wl_surface.damage_buffer(
                    coord(rect.x),
                    coord(rect.y),
                    coord(rect.w),
                    coord(rect.h),
                );
            };
            if !*painted {
                paint_full_over(&mut canvas, &layout, &frame, vignette);
                paint_lost_sign(&mut canvas, lost_lines);
                damage(Rect {
                    x: 0,
                    y: 0,
                    w: layout.width,
                    h: layout.height,
                });
            } else {
                // Painted into this buffer when it holds another state; reported whenever the
                // output shows another state, which may come from the other buffer.
                let stale = *vignette_painted != Some(wanted);
                let other = stale || surface.vignette_shown != Some(wanted);
                if let Some(cache) = cache.filter(|_| other) {
                    let all = Rect {
                        x: 0,
                        y: 0,
                        w: layout.width,
                        h: layout.height,
                    };
                    paint_vignette(&mut canvas, cache, wanted, all);
                    for band in cache.band_rects() {
                        damage(band);
                    }
                    // The steady sign stays on top of the alarm bands (GitHub #908).
                    if !lost_lines.is_empty() {
                        paint_lost_sign(&mut canvas, lost_lines);
                        for rect in sign_rects(layout.width, layout.height, lost_lines.len()) {
                            damage(rect);
                        }
                    }
                }
                paint_widget_over(&mut canvas, &layout, &frame, vignette);
                // The design may lie under the frame of the steady sign: the sign stays on top.
                paint_lost_sign(&mut canvas, lost_lines);
                damage(layout.widget);
            }
            *painted = true;
            *vignette_painted = Some(wanted);
            surface.vignette_shown = Some(wanted);
            if buffer.attach_to(wl_surface).is_err() {
                retry = true;
                continue;
            }
            surface.layer.commit();
        }
        retry
    }

    /// Builds the missing vignette caches of the configured surfaces, each only when the caches
    /// of every surface together stay within `MAX_VIGNETTE_CACHE_BYTES` (checked before any
    /// allocation); a surface over the budget, or whose cache cannot be allocated, shows no
    /// vignette until its size changes (fail-off, one stderr line per run).
    fn ensure_vignette_caches(&mut self) {
        for index in 0..self.surfaces.len() {
            let others = self
                .surfaces
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != index)
                .filter_map(|(_, s)| s.vignette.as_ref().map(VignetteCache::bytes))
                .fold(0usize, usize::saturating_add);
            let Some(surface) = self.surfaces.get_mut(index) else {
                continue;
            };
            if surface.vignette.is_some() || surface.vignette_refused {
                continue;
            }
            let Some(layout) = surface.layout else {
                continue;
            };
            let fits = vignette_cache_bytes(layout.width, layout.height)
                .is_some_and(|bytes| others.saturating_add(bytes) <= MAX_VIGNETTE_CACHE_BYTES);
            surface.vignette = if fits {
                if layout.design == Design::Curtain {
                    VignetteCache::veil(layout.width, layout.height)
                } else {
                    VignetteCache::over(layout.width, layout.height, ground(layout.design))
                }
            } else {
                None
            };
            if surface.vignette.is_none() {
                surface.vignette_refused = true;
                self.report_vignette();
            }
        }
    }

    /// One fixed stderr line per run when the vignette cannot be shown (over its memory budget,
    /// or a timer could not be armed); never the alarm state or the signal.
    fn report_vignette(&mut self) {
        if !self.vignette_reported {
            self.vignette_reported = true;
            let _ignored = writeln!(
                std::io::stderr(),
                "soos-lock-widget: the intruder alarm vignette cannot be shown on every output \
                 (over its memory budget or no timer); those outputs show none"
            );
        }
    }

    /// Feeds one alarm read: on a change, requests a draw, and on a new burst replaces any armed
    /// strobe timer by one whose first deadline is the burst's first edge.
    fn alarm_read(&mut self, live: bool) {
        let now = self.now_ms();
        if !self.alarm.set_live(live, now) {
            return;
        }
        self.draw_requested = true;
        if live {
            if let Some(token) = self.strobe.take() {
                self.handle.remove(token);
            }
            self.arm_strobe(now);
        }
    }

    /// The absolute deadline of the next strobe edge after `now`, `None` when not live or out of
    /// range (never `now` itself: the cursor's next edge is always later).
    fn strobe_deadline(&self, now: u64) -> Option<Instant> {
        let edge = self
            .alarm
            .next_edge_ms(now)
            .filter(|edge| *edge != u64::MAX)?;
        self.started.checked_add(Duration::from_millis(edge))
    }

    /// Inserts the strobe timer at the next edge after `now`. Each firing draws the state of its
    /// own time on every output, then sleeps until the next absolute edge of the burst; once the
    /// alarm is not live it has drawn the off state and drops itself.
    fn arm_strobe(&mut self, now: u64) {
        let Some(deadline) = self.strobe_deadline(now) else {
            return;
        };
        let inserted = self.handle.insert_source(
            Timer::from_deadline(deadline),
            |_, (), widget: &mut Widget| {
                let now = widget.now_ms();
                widget.redraw_at(now);
                match widget.strobe_deadline(now) {
                    Some(next) => TimeoutAction::ToInstant(next),
                    None => {
                        widget.strobe = None;
                        TimeoutAction::Drop
                    }
                }
            },
        );
        match inserted {
            Ok(token) => self.strobe = Some(token),
            Err(_) => self.report_vignette(),
        }
    }

    /// Draws now and arms the frame timer while the scene animates or a buffer was busy; once
    /// settled no timer runs (idle = zero frames).
    fn redraw(&mut self) {
        self.redraw_at(self.now_ms());
    }

    /// [`Self::redraw`] for the frame of `now` (one `now` for every output).
    fn redraw_at(&mut self, now: u64) {
        let retry = self.draw_all(now);
        let animating = self.scene.frame(now).animating;
        if (animating || retry) && !self.timer_armed {
            let timer = Timer::from_duration(Duration::from_millis(AMBIENT_REPAINT_MS));
            let inserted = self
                .handle
                .insert_source(timer, |_, (), widget: &mut Widget| {
                    let now = widget.now_ms();
                    let retry = widget.draw_all(now);
                    if retry || widget.scene.frame(now).animating {
                        TimeoutAction::ToDuration(Duration::from_millis(AMBIENT_REPAINT_MS))
                    } else {
                        widget.timer_armed = false;
                        TimeoutAction::Drop
                    }
                });
            self.timer_armed = inserted.is_ok();
        }
    }
}

impl CompositorHandler for Widget {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
        // Buffers stay at scale 1 (logical size); a HiDPI compositor upscales them.
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {
        // Frames are paced by the calloop timer, never by frame callbacks.
    }

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Widget {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.create_surface(qh, output);
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        self.surfaces.retain(|s| s.output != output);
    }
}

impl LayerShellHandler for Widget {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        self.surfaces.retain(|s| &s.layer != layer);
        if self.surfaces.is_empty() {
            self.exit = Some(Exit::Closed);
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let Some(index) = self.surfaces.iter().position(|s| &s.layer == layer) else {
            return;
        };
        let (width, height) = configure.new_size;
        if !self.configure_surface(index, width, height) && !self.skip_reported {
            // Once per run, never the state: the output keeps swaylock-plugin's background.
            self.skip_reported = true;
            let _ignored = writeln!(
                std::io::stderr(),
                "soos-lock-widget: an output of {width}x{height} cannot be drawn (zero size, \
                 over the pixel budget or out of shared memory); it shows no widget"
            );
        }
        // The surface needs a buffer before it is shown: drawn right after this dispatch.
        self.draw_requested = true;
    }
}

impl ShmHandler for Widget {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Widget {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState];
}

delegate_compositor!(Widget);
delegate_output!(Widget);
delegate_shm!(Widget);
delegate_layer!(Widget);
delegate_registry!(Widget);
