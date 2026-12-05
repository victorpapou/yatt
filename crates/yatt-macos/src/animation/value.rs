//! Layer 4: an animated number. It follows its law toward its target on its
//! clock and hands every frame's value to its binding.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::clock::Clock;
use super::law::{Instant, Law, State};

struct Shared {
    state: Cell<State>,
    target: Cell<f64>,
    running: Cell<bool>,
    law: Box<dyn Law>,
    apply: Box<dyn Fn(f64)>,
    done: RefCell<Option<Box<dyn FnOnce()>>>,
}

/// A value that moves on its own toward where it is sent.
#[derive(Clone)]
pub struct Animated {
    shared: Rc<Shared>,
    clock: Rc<dyn Clock>,
}

impl Animated {
    /// Starts at `x`, moves by `law` on `clock`, and shows each value through
    /// `apply`. Reduce Motion swaps the law for [`Instant`].
    pub fn new(clock: Rc<dyn Clock>, law: impl Law + 'static, x: f64, apply: impl Fn(f64) + 'static) -> Self {
        let law: Box<dyn Law> = if crate::motion::reduce_motion() { Box::new(Instant) } else { Box::new(law) };
        apply(x);
        Self {
            shared: Rc::new(Shared {
                state: Cell::new(State { x, v: 0.0 }),
                target: Cell::new(x),
                running: Cell::new(false),
                law,
                apply: Box::new(apply),
                done: RefCell::new(None),
            }),
            clock,
        }
    }

    pub fn value(&self) -> f64 {
        self.shared.state.get().x
    }

    pub fn target(&self) -> f64 {
        self.shared.target.get()
    }

    /// Jumps to `x` with no motion.
    pub fn set(&self, x: f64) {
        self.shared.target.set(x);
        self.shared.state.set(State { x, v: 0.0 });
        (self.shared.apply)(x);
    }

    /// Sends the value toward `x`, keeping its velocity (a reversal mid-way
    /// turns smoothly). `done` runs once it lands, unless sent elsewhere first.
    pub fn to(&self, x: f64, done: Option<Box<dyn FnOnce()>>) {
        let s = &self.shared;
        s.target.set(x);
        *s.done.borrow_mut() = done;
        if s.running.replace(true) {
            return;
        }
        let shared = s.clone();
        self.clock.run(Box::new(move |dt| {
            let mut st = shared.state.get();
            let target = shared.target.get();
            shared.law.step(&mut st, target, dt);
            let landed = shared.law.settled(&st, target);
            if landed {
                st = State { x: target, v: 0.0 };
            }
            shared.state.set(st);
            (shared.apply)(st.x);
            if landed {
                shared.running.set(false);
                let done = shared.done.borrow_mut().take();
                if let Some(f) = done {
                    f();
                }
            }
            !landed
        }));
    }
}
