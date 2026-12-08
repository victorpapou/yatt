//! Thin native AppKit facade for Yatt.
//!
//! Only the things GPUI cannot draw natively live here: the system appearance
//! and the Liquid Glass surfaces (the round buttons, the detail pane). All state
//! and layout constants stay in the GPUI application; this crate receives a
//! description and puts native views on top of the GPUI content view.
//!
//! The glass surfaces are `NSGlassEffectView` — the real Liquid Glass material —
//! with their glyphs drawn by AppKit inside the surface: SF Symbol bitmaps tinted
//! through the symbol configuration, or the Apple Color Emoji as a button. The
//! material carries its own behaviour — reduced shadow radius, the interactive
//! effect, and the within-window blur fallback (`NSVisualEffectView` with the
//! popover material) when the system has no glass. The surfaces are hit-test
//! transparent so pointer events continue to reach GPUI.

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, NSObject, NSObjectProtocol};
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameDarkAqua, NSApplication, NSAutoresizingMaskOptions, NSButton,
    NSColor, NSFont, NSGlassEffectView, NSGlassEffectViewStyle, NSImage, NSImageSymbolConfiguration,
    NSImageScaling, NSImageView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSResponder, NSView, NSControl,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString};
use raw_window_handle::{RawWindowHandle, WindowHandle};

/// The content rectangle of a native glass surface, in points, top-left based
/// and in the coordinate space of the surface it sits on.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// Which window edge the capsule keeps its distance from when the window resizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Left,
    Right,
}

/// The typeface of one glyph run inside a glass surface.
#[derive(Clone, Copy, Debug)]
pub enum GlyphFont {
    /// An SF Symbol from the system font.
    SfPro(f64),
    /// The system font at the given size (used by the Apple Color Emoji).
    System(f64),
}

/// One glyph run inside a glass surface. Coordinates are top-left based and
/// local to the surface, matching the Sketch frames.
#[derive(Clone, Debug)]
pub struct GlyphRun {
    pub text: String,
    pub font: GlyphFont,
    pub alpha: f64,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// A native glass capsule to place over the GPUI content.
#[derive(Clone, Debug)]
pub struct GlassSpec {
    pub anchor: Anchor,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub glyphs: Vec<GlyphRun>,
}

/// Forces the dark system appearance so native glass, traffic lights and menus
/// match the design regardless of the user's system setting.
pub fn set_dark_appearance() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let appearance = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua });
    app.setAppearance(appearance.as_deref());
}

/// Adds the glass capsules to the window that owns `handle`.
///
/// The call is a no-op outside the main thread or if the handle is not AppKit.
pub fn install_glass(handle: WindowHandle<'_>, specs: &[GlassSpec]) {
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return;
    };
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    // SAFETY: the AppKit handle is the live NSView of the window on the main thread.
    let view = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
    install_on_view(mtm, view, specs);
}

/// Adds a glass surface over the detail pane, in the pane's own glass
/// (inspector) material, at the pane's rectangle. Returns the surface's content
/// view so the caller can put the pane's own glyphs into it.
pub fn install_pane(handle: WindowHandle<'_>, pane: Rect) -> Option<Retained<NSView>> {
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    let mtm = MainThreadMarker::new()?;
    // SAFETY: the AppKit handle is the live NSView of the window on the main thread.
    let view = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
    let window = view.window()?;
    let content = window.contentView()?;
    let glass = glass_surface(mtm, pane.x, pane.y, pane.width, pane.height);
    let _ = content;
    Some(glass)
}

fn install_on_view(mtm: MainThreadMarker, view: &NSView, specs: &[GlassSpec]) {
    let Some(window) = view.window() else {
        return;
    };
    let Some(content) = window.contentView() else {
        return;
    };
    let overlay = FlippedView::new(mtm, NSRect::new(NSPoint::ZERO, content.bounds().size));
    overlay.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    for spec in specs {
        add_capsule(mtm, &overlay, spec);
    }
    // Added after GPUI's own view, so the glass sits above the drawn content.
    content.addSubview(&overlay);
}

fn add_capsule(mtm: MainThreadMarker, overlay: &FlippedView, spec: &GlassSpec) {
    let glass = NSGlassEffectView::new(mtm);
    glass.setStyle(NSGlassEffectViewStyle::Regular);
    glass.setCornerRadius(spec.height / 2.0);
    if glass.respondsToSelector(sel!(setUseReducedShadowRadius:)) {
        let _: () = unsafe { msg_send![&*glass, setUseReducedShadowRadius: true] };
    }
    if glass.respondsToSelector(sel!(setEffectIsInteractive:)) {
        let _: () = unsafe { msg_send![&*glass, setEffectIsInteractive: true] };
    }
    // A plain (not flipped) container: the glyph bitmaps must not be mirrored
    // by a flipped coordinate space, or SF Symbol glyphs render crooked.
    let content = NSView::new(mtm);
    content.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    for run in &spec.glyphs {
        add_glyph(mtm, &content, run);
    }
    glass.setContentView(Some(&content));
    glass.setFrame(NSRect::new(
        NSPoint::new(spec.left, spec.top),
        NSSize::new(spec.width, spec.height),
    ));
    glass.setAutoresizingMask(match spec.anchor {
        Anchor::Left => {
            NSAutoresizingMaskOptions::ViewMaxXMargin | NSAutoresizingMaskOptions::ViewMinYMargin
        }
        Anchor::Right => NSAutoresizingMaskOptions::ViewMinXMargin | NSAutoresizingMaskOptions::ViewMinYMargin,
    });
    overlay.addSubview(&glass);
}

/// Adds one glyph run into a surface's content and frames it into the
/// surface's own coordinates (top-left based, in points).
fn add_glyph(mtm: MainThreadMarker, content: &NSView, run: &GlyphRun) -> Retained<NSView> {
    let view = glyph(mtm, run);
    view.setFrame(NSRect::new(NSPoint::new(run.left, run.top), NSSize::new(run.width, run.height)));
    content.addSubview(&view);
    view
}

/// Draws one glyph: an SF Symbol bitmap tinted at `alpha`, or the Apple Color
/// Emoji at `alpha`, into the glass content's coordinate space (top-left based).
fn glyph(mtm: MainThreadMarker, run: &GlyphRun) -> Retained<NSView> {
    let frame = NSRect::new(NSPoint::new(run.left, run.top), NSSize::new(run.width, run.height));
    let inner: Retained<NSControl> = match run.font {
        GlyphFont::SfPro(_) => {
            let image = sf_symbol(&NSString::from_str(&run.text), run.alpha);
            let image_view = NSImageView::new(mtm);
            image_view.setImage(Some(&image));
            image_view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
            Retained::into_super(image_view)
        }
        GlyphFont::System(_) => {
            let button = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(&run.text),
                    None,
                    None,
                    mtm,
                )
            };
            button.setBordered(false);
            button.setTransparent(true);
            button.setImage(None);
            let size = match run.font {
                GlyphFont::System(size) => size,
                GlyphFont::SfPro(_) => unreachable!(),
            };
            button.setFont(Some(&NSFont::systemFontOfSize(size)));
            Retained::into_super(button)
        }
    };
    let view: Retained<NSView> = Retained::into_super(inner);
    view.setFrame(frame);
    view
}

fn sf_symbol(name: &NSString, alpha: f64) -> Retained<NSImage> {
    let color = NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, alpha);
    let config = NSImageSymbolConfiguration::configurationWithPaletteColors(
        &NSArray::from_retained_slice(&[color]),
    );
    NSImage::imageWithSystemSymbolName_accessibilityDescription(name, None)
        .or_else(|| {
            NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &NSString::from_str("questionmark.circle"),
                None,
            )
        })
        .and_then(|image| image.imageWithSymbolConfiguration(&config))
        .expect("SF Symbol image")
}

fn glass_surface(
    mtm: MainThreadMarker,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Retained<NSView> {
    let has_glass = AnyClass::get(c"NSGlassEffectView").is_some();
    if !has_glass {
        let fallback = NSVisualEffectView::new(mtm);
        fallback.setMaterial(NSVisualEffectMaterial::Popover);
        fallback.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
        fallback.setState(NSVisualEffectState::Active);
        fallback.setWantsLayer(true);
        if let Some(layer) = fallback.layer() {
            layer.setCornerRadius(18.0);
            layer.setMasksToBounds(true);
            layer.setBorderWidth(0.5);
            layer.setBorderColor(Some(&NSColor::separatorColor().CGColor()));
        }
        return Retained::into_super(fallback);
    }
    let glass = NSGlassEffectView::new(mtm);
    glass.setStyle(NSGlassEffectViewStyle::Regular);
    glass.setCornerRadius(18.0);
    if glass.respondsToSelector(sel!(setUseReducedShadowRadius:)) {
        let _: () = unsafe { msg_send![&*glass, setUseReducedShadowRadius: true] };
    }
    if glass.respondsToSelector(sel!(setEffectIsInteractive:)) {
        let _: () = unsafe { msg_send![&*glass, setEffectIsInteractive: true] };
    }
    let content = NSView::new(mtm);
    content.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    glass.setContentView(Some(&content));
    glass.setFrame(NSRect::new(
        NSPoint::new(x, y),
        NSSize::new(width, height),
    ));
    glass.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    Retained::into_super(glass)
}

/// A flipped plain view: y grows downwards, like the layouts here.
#[derive(Default)]
pub struct NoIvars;

define_class!(
    // SAFETY: NSView has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = NoIvars]
    pub struct FlippedView;

    impl FlippedView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // The overlay is a pass-through container: it forwards the hit to its
        // subviews (the glass capsules) and never takes a click itself, so
        // presses on a button's glass surface reach it and clicks elsewhere in
        // the content keep reaching GPUI.
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            hit.filter(|v| !std::ptr::eq::<NSView>(&**v, &**self))
        }
    }
);

impl FlippedView {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(NoIvars);
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}
