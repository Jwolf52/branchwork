//! Touchpad pinch-to-zoom on Wayland.
//!
//! winit 0.30 only reports pinch gestures on macOS and iOS, so on Wayland the
//! compositor never sends them to us. Here we share winit's own Wayland
//! connection (gestures go to the client that owns the window under the
//! pointer), bind `zwp_pointer_gestures_v1` on a private event queue and turn
//! each pinch update into an [`egui::Event::Zoom`], which the canvas already
//! handles like Ctrl+scroll.
//!
//! A background thread reads the queue, so a pinch wakes the app even when
//! nothing else is happening. [`Pinch::stop`] ends it before winit closes the
//! connection.

#[cfg(not(target_os = "linux"))]
use eframe::egui;

#[cfg(target_os = "linux")]
pub use imp::Pinch;

/// No-op stand-in on platforms where winit already handles pinches.
#[cfg(not(target_os = "linux"))]
pub struct Pinch;

#[cfg(not(target_os = "linux"))]
impl Pinch {
    pub fn start(_cc: &eframe::CreationContext<'_>) -> Option<Pinch> {
        None
    }
    pub fn drain_into(&self, _events: &mut Vec<egui::Event>) {}
    pub fn stop(&mut self) {}
}

#[cfg(target_os = "linux")]
mod imp {
    use std::os::fd::AsRawFd;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;

    use eframe::egui;
    use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
    use wayland_client::globals::{registry_queue_init, GlobalListContents};
    use wayland_client::protocol::{wl_pointer, wl_registry, wl_seat};
    use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
    use wayland_protocols::wp::pointer_gestures::zv1::client::{
        zwp_pointer_gesture_pinch_v1 as pinch, zwp_pointer_gestures_v1 as gestures,
    };

    pub struct Pinch {
        pending_zoom: Arc<Mutex<f32>>,
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    struct State {
        gestures: gestures::ZwpPointerGesturesV1,
        pointer: Option<wl_pointer::WlPointer>,
        pinch: Option<pinch::ZwpPointerGesturePinchV1>,
        last_scale: f64,
        pending_zoom: Arc<Mutex<f32>>,
        ctx: egui::Context,
    }

    impl Pinch {
        /// Starts listening for pinches, or returns `None` when not on
        /// Wayland or the compositor lacks pointer gestures.
        pub fn start(cc: &eframe::CreationContext<'_>) -> Option<Pinch> {
            let RawDisplayHandle::Wayland(h) = cc.display_handle().ok()?.as_raw() else { return None };
            // SAFETY: winit owns this display and keeps it open until the
            // event loop ends; `stop` (called from `on_exit`) joins our thread
            // before that, and we never disconnect it ourselves.
            let backend = unsafe { wayland_backend::client::Backend::from_foreign_display(h.display.as_ptr().cast()) };
            let conn = Connection::from_backend(backend);
            let (globals, mut queue) = registry_queue_init::<State>(&conn).ok()?;
            let qh = queue.handle();
            let gestures: gestures::ZwpPointerGesturesV1 = globals.bind(&qh, 1..=3, ()).ok()?;
            let _seat: wl_seat::WlSeat = globals.bind(&qh, 1..=7, ()).ok()?;

            let pending_zoom = Arc::new(Mutex::new(1.0_f32));
            let mut state = State {
                gestures,
                pointer: None,
                pinch: None,
                last_scale: 1.0,
                pending_zoom: pending_zoom.clone(),
                ctx: cc.egui_ctx.clone(),
            };
            // Receive the seat's capabilities (and so create our pointer) now.
            queue.roundtrip(&mut state).ok()?;

            let stop = Arc::new(AtomicBool::new(false));
            let stop2 = stop.clone();
            let thread = std::thread::Builder::new()
                .name("bw-pinch".into())
                .spawn(move || run(conn, queue, state, stop2))
                .ok()?;
            Some(Pinch { pending_zoom, stop, thread: Some(thread) })
        }

        /// Adds a coalesced zoom event for all pinch steps since the last frame.
        pub fn drain_into(&self, events: &mut Vec<egui::Event>) {
            let factor = self
                .pending_zoom
                .lock()
                .map(|mut g| std::mem::replace(&mut *g, 1.0))
                .unwrap_or(1.0);
            if factor.is_finite() && (factor - 1.0).abs() > f32::EPSILON {
                events.push(egui::Event::Zoom(factor));
            }
        }

        /// Ends the listener thread (it checks at least every 100 ms).
        pub fn stop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    impl Drop for Pinch {
        fn drop(&mut self) {
            self.stop();
        }
    }

    /// Reads and dispatches our queue alongside winit, which reads the same
    /// socket. libwayland sorts incoming events into each queue.
    fn run(conn: Connection, mut queue: EventQueue<State>, mut state: State, stop: Arc<AtomicBool>) {
        while !stop.load(Ordering::Relaxed) {
            if queue.dispatch_pending(&mut state).is_err() || conn.flush().is_err() {
                return;
            }
            // `None` means events are already queued: dispatch them first.
            let Some(guard) = queue.prepare_read() else { continue };
            let mut fd = libc::pollfd { fd: guard.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: one valid pollfd, borrowed for the duration of the call.
            let n = unsafe { libc::poll(&mut fd, 1, 100) };
            if n < 0 {
                if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return;
            }
            if n > 0 && fd.revents & libc::POLLIN != 0 {
                if guard.read().is_err() {
                    return;
                }
            } else if n > 0 {
                return; // Hang-up or error on the socket.
            }
            // Otherwise the guard drops here, cancelling the read.
        }
    }

    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
        fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
    }

    impl Dispatch<wl_seat::WlSeat, ()> for State {
        fn event(state: &mut Self, seat: &wl_seat::WlSeat, event: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
            let wl_seat::Event::Capabilities { capabilities: WEnum::Value(caps) } = event else { return };
            let has_pointer = caps.contains(wl_seat::Capability::Pointer);
            if has_pointer && state.pointer.is_none() {
                let pointer = seat.get_pointer(qh, ());
                state.pinch = Some(state.gestures.get_pinch_gesture(&pointer, qh, ()));
                state.pointer = Some(pointer);
            } else if !has_pointer {
                if let Some(p) = state.pinch.take() {
                    if p.version() >= 2 {
                        p.destroy();
                    }
                }
                if let Some(p) = state.pointer.take() {
                    if p.version() >= 3 {
                        p.release();
                    }
                }
            }
        }
    }

    impl Dispatch<wl_pointer::WlPointer, ()> for State {
        // winit's own pointer drives the cursor; this one only anchors gestures.
        fn event(_: &mut Self, _: &wl_pointer::WlPointer, _: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
    }

    impl Dispatch<gestures::ZwpPointerGesturesV1, ()> for State {
        fn event(_: &mut Self, _: &gestures::ZwpPointerGesturesV1, _: gestures::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
    }

    impl Dispatch<pinch::ZwpPointerGesturePinchV1, ()> for State {
        fn event(state: &mut Self, _: &pinch::ZwpPointerGesturePinchV1, event: pinch::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
            match event {
                pinch::Event::Begin { .. } => state.last_scale = 1.0,
                pinch::Event::Update { scale, .. } if scale > 0.0 => {
                    // `scale` is relative to the start of the gesture.
                    let step = (scale / state.last_scale) as f32;
                    state.last_scale = scale;
                    if step.is_finite() && (step - 1.0).abs() > f32::EPSILON {
                        if let Ok(mut pending) = state.pending_zoom.lock() {
                            *pending = (*pending * step).clamp(0.1, 10.0);
                        }
                        state.ctx.request_repaint();
                    }
                }
                _ => {}
            }
        }
    }
}
