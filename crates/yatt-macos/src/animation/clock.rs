//! Layer 3: what ticks the frames. One display link per host view, as Radian
//! drives its shell: it fires with the screen's own refresh and pauses when
//! nothing moves. Implement [`Clock`] to drive motion some other way.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::NSView;
use objc2_foundation::{NSDefaultRunLoopMode, NSRunLoop, NSRunLoopCommonModes};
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
        // Not on screen yet: a display link would never fire; a timer at the
        // display's rate stands in until the next motion.
        if self.host.window().is_none() || std::env::var_os("YATT_SHOT").is_some() {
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
            return;
        }
        // The link holds the clock: it lives as long as its host's window,
        // paused whenever nothing moves.
        let strong = self.inner.clone();
        let target = ActionTarget::new(mtm, move || frame(&strong));
        let link = unsafe { self.host.displayLinkWithTarget_selector(&target, ActionTarget::sel()) };
        unsafe {
            let rl = NSRunLoop::mainRunLoop();
            link.addToRunLoop_forMode(&rl, NSRunLoopCommonModes);
            let _ = NSDefaultRunLoopMode;
        }
        inner.link = Some(link);
        inner._target = Some(target);
        drop(inner);
        // A link that does not fire (the window off every screen) must not
        // freeze what moves: if no frame came, finish on a timer.
        let weak = Rc::downgrade(&self.inner);
        let check = block2::RcBlock::new(move |_t: std::ptr::NonNull<objc2_foundation::NSTimer>| {
            let Some(inner) = weak.upgrade() else { return };
            let stuck = { let i = inner.borrow(); !i.ticks.is_empty() && i.last == 0.0 };
            if stuck {
                for _ in 0..240 {
                    frame(&inner);
                    if inner.borrow().ticks.is_empty() {
                        break;
                    }
                    inner.borrow_mut().last -= 1.0 / 60.0;
                }
            }
        });
        let _ = unsafe { objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.15, false, &check) };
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
