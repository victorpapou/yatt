//! Layer 3: what ticks the frames. One display link per host view, as Radian
//! drives its shell: it fires with the screen's own refresh and pauses when
//! nothing moves. Implement [`Clock`] to drive motion some other way.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::NSView;
use objc2_foundation::{NSRunLoop, NSRunLoopCommonModes};
use objc2_quartz_core::CADisplayLink;

use crate::classes::ActionTarget;

/// A frame callback: gets the seconds since the last frame, says whether it
/// wants more frames.
pub type Tick = Box<dyn FnMut(f64) -> bool>;

pub trait Clock {
    /// Calls `tick` every frame until it returns false.
    fn run(&self, tick: Tick);
}

struct Inner {
    ticks: Vec<Tick>,
    last: f64,
    link: Option<Retained<CADisplayLink>>,
    timer: Option<Retained<objc2_foundation::NSTimer>>,
    _target: Option<Retained<ActionTarget>>,
}

/// The screen's display link, hung on `host` (any view in the window).
#[derive(Clone)]
pub struct DisplayClock {
    host: Retained<NSView>,
    inner: Rc<RefCell<Inner>>,
}

impl DisplayClock {
    pub fn new(host: &NSView) -> Self {
        Self {
            host: objc2::Message::retain(host),
            inner: Rc::new(RefCell::new(Inner { ticks: Vec::new(), last: 0.0, link: None, timer: None, _target: None })),
        }
    }

    /// The clock of `host`'s window, made once per window.
    pub fn of_window(host: &NSView) -> Self {
        thread_local! {
            static CLOCKS: RefCell<Vec<(usize, DisplayClock)>> = const { RefCell::new(Vec::new()) };
        }
        let key = host.window().map_or(host as *const NSView as usize, |w| Retained::as_ptr(&w) as usize);
        CLOCKS.with(|c| {
            if let Some((_, clock)) = c.borrow().iter().find(|(k, _)| *k == key) {
                return clock.clone();
            }
            let clock = Self::new(host);
            c.borrow_mut().push((key, clock.clone()));
            clock
        })
    }

    fn ensure_link(&self) {
        let mut inner = self.inner.borrow_mut();
        if let Some(link) = &inner.link {
            link.setPaused(false);
            return;
        }
        if inner.timer.is_some() {
            return;
        }
        let Some(mtm) = MainThreadMarker::new() else { return };
        // A timer at 120 Hz in the common modes (so it keeps going while the
        // mouse drags or a menu tracks). A display link on the host view was
        // tried first and did not fire on every Mac, which made motion jump
        // straight to its end.
        let _ = (mtm, &self.host);
        let strong = self.inner.clone();
        let block = block2::RcBlock::new(move |t: std::ptr::NonNull<objc2_foundation::NSTimer>| {
            frame(&strong);
            let mut i = strong.borrow_mut();
            if i.ticks.is_empty() {
                unsafe { t.as_ref().invalidate() };
                i.timer = None;
            }
        });
        let timer = unsafe { objc2_foundation::NSTimer::timerWithTimeInterval_repeats_block(1.0 / 120.0, true, &block) };
        unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
        inner.timer = Some(timer);
    }
}

fn frame(inner: &Rc<RefCell<Inner>>) {
    let now = objc2_quartz_core::CACurrentMediaTime();
    // Take the ticks out: a tick may start another motion on this clock.
    let (mut ticks, last) = {
        let mut i = inner.borrow_mut();
        let last = std::mem::replace(&mut i.last, now);
        (std::mem::take(&mut i.ticks), last)
    };
    let dt = if last > 0.0 { (now - last).clamp(1.0 / 240.0, 1.0 / 30.0) } else { 1.0 / 120.0 };
    // Development aid: `YATT_SLOW=n` runs every motion n times slower.
    thread_local! {
        static SLOW: f64 = std::env::var("YATT_SLOW").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0);
    }
    let dt = dt / SLOW.with(|s| *s);
    ticks.retain_mut(|t| t(dt));
    let mut i = inner.borrow_mut();
    ticks.append(&mut i.ticks);
    i.ticks = ticks;
    if i.ticks.is_empty() {
        i.last = 0.0;
        if let Some(link) = &i.link {
            link.setPaused(true);
        }
    }
}

impl Clock for DisplayClock {
    fn run(&self, tick: Tick) {
        self.inner.borrow_mut().ticks.push(tick);
        self.ensure_link();
    }
}
