//! Layer 5: puts a number on a view or a layer. Each returns the closure an
//! [`super::value::Animated`] calls every frame; swap them to animate
//! something else.

use objc2::rc::{Retained, Weak};
use objc2_app_kit::NSView;
use objc2_foundation::NSPoint;
use objc2_quartz_core::{CATransaction, CATransform3D};

fn quiet(f: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    f();
    CATransaction::commit();
}

fn weak(v: &NSView) -> Weak<NSView> {
    Weak::from_retained(&objc2::Message::retain(v))
}

/// The view's alpha; hidden at 0 so it takes no clicks.
pub fn alpha(v: &NSView) -> impl Fn(f64) + 'static {
    let w = weak(v);
    move |a| {
        if let Some(v) = w.load() {
            v.setAlphaValue(a.clamp(0.0, 1.0));
            v.setHidden(a <= 0.001);
        }
    }
}

/// The view's x, its y fixed.
pub fn x(v: &NSView) -> impl Fn(f64) + 'static {
    let w = weak(v);
    move |x| {
        if let Some(v) = w.load() {
            let y = v.frame().origin.y;
            v.setFrameOrigin(NSPoint::new(x, y));
        }
    }
}

/// The view's y, its x fixed.
pub fn y(v: &NSView) -> impl Fn(f64) + 'static {
    let w = weak(v);
    move |y| {
        if let Some(v) = w.load() {
            let x = v.frame().origin.x;
            v.setFrameOrigin(NSPoint::new(x, y));
        }
    }
}

/// The view's layer scaled about its centre.
pub fn scale(v: &NSView) -> impl Fn(f64) + 'static {
    v.setWantsLayer(true);
    let w = weak(v);
    move |s| {
        let Some(v) = w.load() else { return };
        let Some(layer) = v.layer() else { return };
        let b = v.bounds().size;
        let (cx, cy) = (b.width / 2.0, b.height / 2.0);
        // Scale about the centre with the layer's anchor left at its corner.
        let t = CATransform3D::new_translation(cx, cy, 0.0).scale(s, s, 1.0).translate(-cx, -cy, 0.0);
        quiet(|| layer.setTransform(t));
    }
}

/// A Gaussian blur of `radius` points on the view's layer.
pub fn blur(v: &NSView) -> impl Fn(f64) + 'static {
    v.setWantsLayer(true);
    v.setLayerUsesCoreImageFilters(true);
    let w = weak(v);
    move |r| {
        let Some(v) = w.load() else { return };
        let Some(layer) = v.layer() else { return };
        quiet(|| unsafe {
            if r < 0.05 {
                layer.setFilters(None);
            } else if let Some(f) = crate::style::gaussian(r) {
                let arr = objc2_foundation::NSArray::from_retained_slice(&[Retained::into_super(Retained::into_super(f))]);
                layer.setFilters(Some(&arr));
            }
        });
    }
}

/// Several bindings at once from one value.
pub fn all(fs: Vec<Box<dyn Fn(f64)>>) -> impl Fn(f64) + 'static {
    move |x| fs.iter().for_each(|f| f(x))
}
