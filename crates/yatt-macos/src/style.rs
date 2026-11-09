//! Card colours, glyphs and sizes, matched to the reference clip
//! (docs/reference/card-motion.md).

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObject};
use objc2::{AnyThread, msg_send};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSColor, NSFontAttributeName, NSForegroundColorAttributeName,
    NSGlassEffectView, NSGlassEffectViewStyle, NSImage, NSImageSymbolConfiguration,
    NSKernAttributeName, NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSTextField,
    NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState,
    NSVisualEffectView,
};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGColor, CGColorSpace, CGContext, CGImage,
    CGImageAlphaInfo, CGImageByteOrderInfo, CGMutablePath,
};
use objc2_core_image::CIFilter;
use objc2_foundation::{
    NSArray, NSAttributedString, NSAttributedStringKey, NSDictionary, NSNumber,
    NSObjectNSKeyValueCoding, NSPoint, NSRect, NSSize, NSString, ns_string,
};
use objc2_quartz_core::{CALayer, kCACornerCurveContinuous};
use yatt_core::TaskId;

use crate::classes::FlippedView;

/// Card size; the height keeps the clip's 2.27 : 1 proportion.
pub const CARD_W: f64 = 230.0;
pub const CARD_H: f64 = 101.0;
pub const CARD_RADIUS: f64 = 18.0;
/// Blur of what shows through a card, in points.
pub const CARD_BLUR: f64 = 4.0;
/// Saturation boost of what shows through a card.
pub const CARD_SATURATE: f64 = 1.5;

type Rgb = (u8, u8, u8);

/// (fill, text) as sRGB. The original six indices stay stable for saved tasks.
const HUES: [(Rgb, Rgb); 15] = [
    ((0x6E, 0xA4, 0xFF), (0x1C, 0x33, 0x70)),
    ((0xFF, 0x7E, 0x9E), (0x6E, 0x1A, 0x30)),
    ((0xC0, 0x84, 0xFF), (0x42, 0x16, 0x6E)),
    // Lemon yellow (the reference's), not lime.
    ((0xF5, 0xEA, 0x3C), (0x4A, 0x52, 0x10)),
    ((0x6C, 0xCF, 0xB2), (0x14, 0x52, 0x42)),
    // The "white" card: a light neutral grey, so it reads as a card of its own.
    ((0xF2, 0xF2, 0xF5), (0x2E, 0x2E, 0x34)),
    ((0xFF, 0x86, 0x6A), (0x72, 0x25, 0x1C)),
    ((0xFF, 0xB2, 0x66), (0x6E, 0x3B, 0x0D)),
    ((0xFF, 0xC2, 0x28), (0x65, 0x49, 0x08)),
    ((0x96, 0xB5, 0xA0), (0x25, 0x3F, 0x2E)),
    ((0x4D, 0xC2, 0xA6), (0x05, 0x55, 0x47)),
    ((0x00, 0xB8, 0xE8), (0x05, 0x4E, 0x68)),
    ((0xB8, 0x99, 0x75), (0x4F, 0x38, 0x23)),
    ((0x6C, 0x7B, 0xFF), (0x22, 0x2A, 0x78)),
    ((0xC8, 0x5C, 0xF2), (0x50, 0x16, 0x6E)),
];

/// The same colours for the dark appearance: deep tints of each hue, the text a
/// pale version of it, so a card reads as the same colour on a dark board.
const HUES_DARK: [(Rgb, Rgb); 15] = [
    ((0x2C, 0x45, 0x9C), (0xD6, 0xE0, 0xFF)),
    ((0x9C, 0x33, 0x48), (0xFF, 0xD9, 0xE0)),
    ((0x63, 0x24, 0x9A), (0xEC, 0xD9, 0xFF)),
    ((0x7A, 0x80, 0x22), (0xF7, 0xFA, 0xCF)),
    ((0x2F, 0x78, 0x4A), (0xD5, 0xF5, 0xDF)),
    ((0x3A, 0x3A, 0x40), (0xEC, 0xEC, 0xF0)),
    ((0xA5, 0x3B, 0x31), (0xFF, 0xDE, 0xD8)),
    ((0xA6, 0x5F, 0x21), (0xFF, 0xE7, 0xCB)),
    ((0xA3, 0x7C, 0x18), (0xFF, 0xEF, 0xC6)),
    ((0x49, 0x6B, 0x56), (0xE1, 0xF1, 0xE5)),
    ((0x0A, 0x84, 0x6D), (0xD1, 0xFA, 0xF1)),
    ((0x0B, 0x7D, 0xA0), (0xD1, 0xF3, 0xFF)),
    ((0x6D, 0x55, 0x42), (0xF2, 0xE6, 0xD7)),
    ((0x3E, 0x4E, 0xA0), (0xDF, 0xE4, 0xFF)),
    ((0x75, 0x4E, 0x9C), (0xF0, 0xE2, 0xFF)),
];

const NEUTRAL_HUE: usize = 5;
/// A task with no colour of its own takes one of the original six from its id,
/// so the colours added later never repaint old cards.
const AUTO_HUES: usize = 6;

thread_local! {
    static DARK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the window shows in the dark appearance (set as it changes).
pub fn dark() -> bool {
    DARK.with(|d| d.get())
}

pub fn set_dark(on: bool) {
    DARK.with(|d| d.set(on));
}

thread_local! {
    /// The window is not the key one: coloured cards' ink goes grey, as the grey
    /// card's does.
    static INACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn set_inactive(on: bool) {
    INACTIVE.with(|i| i.set(on));
}

fn inactive() -> bool {
    INACTIVE.with(|i| i.get())
}

fn palette() -> &'static [(Rgb, Rgb); 15] {
    if dark() { &HUES_DARK } else { &HUES }
}

/// Filled SF Symbols in the spirit of the clip's event glyphs.
const GLYPHS: [&str; 6] = [
    "paperplane.fill",
    "flag.fill",
    "bubble.left.fill",
    "sun.max.fill",
    "calendar",
    "doc.fill",
];

/// Every icon a card can wear, for the picker: the six picked from the id
/// first.
pub const ICONS: [&str; 48] = [
    "paperplane.fill",
    "flag.fill",
    "bubble.left.fill",
    "sun.max.fill",
    "calendar",
    "doc.fill",
    "star.fill",
    "heart.fill",
    "bolt.fill",
    "flame.fill",
    "leaf.fill",
    "book.fill",
    "pencil",
    "hammer.fill",
    "wrench.and.screwdriver.fill",
    "cart.fill",
    "phone.fill",
    "envelope.fill",
    "person.fill",
    "house.fill",
    "briefcase.fill",
    "graduationcap.fill",
    "music.note",
    "gamecontroller.fill",
    "car.fill",
    "bus.fill",
    "tram.fill",
    "bicycle",
    "fuelpump.fill",
    "binoculars.fill",
    "map.fill",
    "figure.walk",
    "figure.walk.motion",
    "location.north.circle.fill",
    "arrow.up.and.down.and.arrow.left.and.right",
    "arrow.turn.up.right",
    "arrow.uturn.right",
    "waveform",
    "applewatch",
    "laptopcomputer",
    "keyboard.fill",
    "printer.fill",
    "server.rack",
    "display",
    "headphones",
    "ear.fill",
    "hifispeaker.fill",
    "airpodspro",
];

/// How many colours a card can be.
pub const HUE_COUNT: usize = HUES.len();

/// A task's own colour and icon.
type Look = (Option<usize>, Option<&'static str>);

thread_local! {
    /// Colours and icons tasks chose for themselves (from the snapshot).
    static LOOKS: std::cell::RefCell<std::collections::HashMap<TaskId, Look>> =
        Default::default();
}

/// Records the colour and icon a task chose (`None`: the one from its id).
pub fn set_look(id: TaskId, color: Option<u8>, icon: Option<&str>) {
    let color = color.map(|c| c as usize % HUES.len());
    let icon = icon.and_then(|i| ICONS.iter().copied().find(|x| *x == i));
    LOOKS.with(|l| {
        let mut l = l.borrow_mut();
        if color.is_none() && icon.is_none() {
            l.remove(&id);
        } else {
            l.insert(id, (color, icon));
        }
    });
}

/// The icon a task chose (`None`: the one from its id).
pub fn icon_of(id: TaskId) -> Option<&'static str> {
    look(id).1
}

fn look(id: TaskId) -> Look {
    LOOKS.with(|l| l.borrow().get(&id).copied().unwrap_or_default())
}

thread_local! {
    /// Each task's first tag, from the snapshot.
    static FIRST_TAGS: std::cell::RefCell<std::collections::HashMap<TaskId, String>> =
        Default::default();
    /// The setting: cards take the colour of their first tag.
    static RECOLOR_BY_TAG: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Records the task's first tag (`None`: it has none).
pub fn set_first_tag(id: TaskId, tag: Option<&str>) {
    FIRST_TAGS.with(|t| {
        let mut t = t.borrow_mut();
        match tag {
            Some(tag) => {
                t.insert(id, tag.to_string());
            }
            None => {
                t.remove(&id);
            }
        }
    });
}

pub fn recolor_by_tag() -> bool {
    RECOLOR_BY_TAG.with(|r| r.get())
}

pub fn set_recolor_by_tag(on: bool) {
    RECOLOR_BY_TAG.with(|r| r.set(on));
}

thread_local! {
    /// Colours picked for tags in the settings (name to palette index).
    static TAG_COLORS: std::cell::RefCell<std::collections::HashMap<String, usize>> =
        Default::default();
}

/// Sets the colours picked for tags; the rest keep the one from their name.
pub fn set_tag_colors(map: std::collections::HashMap<String, usize>) {
    TAG_COLORS.with(|t| *t.borrow_mut() = map);
}

/// A tag's colour: the one picked in the settings, else one from its name (the
/// same name always gives the same one, never the grey).
pub fn tag_hue(name: &str) -> usize {
    if let Some(h) = TAG_COLORS.with(|t| t.borrow().get(name).copied()) {
        return h % HUES.len();
    }
    auto_tag_hue(name)
}

/// The colour a tag has from its name alone.
pub fn auto_tag_hue(name: &str) -> usize {
    const TAG_HUES: [usize; 10] = [0, 1, 2, 3, 6, 7, 8, 10, 11, 13];
    let h = name
        .to_lowercase()
        .bytes()
        .fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    TAG_HUES[(mix(h) % TAG_HUES.len() as u64) as usize]
}

/// A task's colour index: its first tag's when the setting is on, else its
/// own, or a stable one from its id.
pub fn hue_of(id: TaskId) -> usize {
    if recolor_by_tag()
        && let Some(hue) = FIRST_TAGS.with(|t| t.borrow().get(&id).map(|n| tag_hue(n)))
    {
        return hue;
    }
    look(id)
        .0
        .unwrap_or((mix(fold(id)) % AUTO_HUES as u64) as usize)
}

pub fn glyph_of(id: TaskId) -> &'static str {
    look(id)
        .1
        .unwrap_or(GLYPHS[((fold(id) / 7) % GLYPHS.len() as u64) as usize])
}

/// Spreads every bit of `x` over the result (SplitMix64's finaliser): the low
/// bits of a UUIDv7's tail are a counter, the same for ids made close together,
/// so taken plainly they would give most new tasks the same few colours.
fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn fold(id: TaskId) -> u64 {
    // UUIDv7 starts with a timestamp; the tail is random, so use that.
    let b = id.0.as_bytes();
    u64::from_le_bytes([b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]])
}

fn rgb((r, g, b): Rgb, alpha: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(
        r as f64 / 255.0,
        g as f64 / 255.0,
        b as f64 / 255.0,
        alpha,
    )
}

/// The card's tint: translucent, so the cards and board behind it show through
/// the blur.
pub fn fill(hue: usize) -> Retained<NSColor> {
    // Dense enough that text behind is only a soft patch under the light blur.
    // Over the system's glass the tint is lighter, so less of the frost shows
    // through as colour mud; over the plain blur it is denser.
    // The same for every card, the grey one too: only the hue differs.
    let alpha = if real_glass() { 0.45 } else { 0.55 };
    let alpha: f64 = if dark() {
        (alpha + 0.2_f64).min(0.9)
    } else {
        alpha
    };
    rgb(palette()[hue % HUES.len()].0, alpha)
}

/// Tints a card's backdrop (as made by [`card_blur`]) with the card's colour,
/// when it is the system glass. The colour goes in solid: how strongly it shows
/// is the glass's own call, so it follows the system's Liquid Glass setting
/// (Clear or Tinted) and Reduce Transparency like the system's own glass. The
/// neutral card has no tint at all: plain system glass.
/// How much of the tint the glass takes: the tint colour's own alpha (a solid
/// colour makes the card opaque). `YATT_TINT_ALPHA` tries other values.
fn tint_alpha() -> f64 {
    thread_local! {
        static A: f64 = std::env::var("YATT_TINT_ALPHA")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(TINT_ALPHA_DEFAULT);
    }
    A.with(|a| *a)
}

pub fn tint_glass(view: &NSView, hue: usize) {
    if let Some(glass) = view.downcast_ref::<NSGlassEffectView>() {
        if hue % HUES.len() == NEUTRAL_HUE {
            // The white card is clear glass, no tint at all.
            glass.setTintColor(None);
        } else {
            // A vivid, translucent colour: the palette's hue at mid lightness and
            // as much chroma as sRGB allows (no white mixed in); how strongly it
            // shows is the glass's own call.
            let l = if dark() { TINT_L_DARK } else { TINT_L_LIGHT };
            glass.setTintColor(Some(&rgb(vivid(HUES[hue % HUES.len()].0, l), tint_alpha())));
        }
    }
}

/// A card colour as it stands on a picker or in text: the vivid one, the same in
/// both appearances (so a swatch always shows the colour it picks, and the grey
/// card's is a light grey, not the dark one of the deep dark-mode tints).
/// A swatch's colour as 0..1 components.
pub fn swatch_rgb(hue: usize) -> (f64, f64, f64) {
    let (r, g, b) = vivid_swatch(hue);
    (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0)
}

pub fn swatch(hue: usize) -> Retained<NSColor> {
    rgb(vivid_swatch(hue), 1.0)
}

/// The card tint's colour: the palette of the appearance (deep in the dark).
pub fn deep_swatch(hue: usize) -> Retained<NSColor> {
    rgb(palette()[hue % HUES.len()].0, 1.0)
}

pub fn text(hue: usize) -> Retained<NSColor> {
    // In an inactive window every card's ink is the grey card's.
    let hue = if inactive() { NEUTRAL_HUE } else { hue };
    rgb(palette()[hue % HUES.len()].1, 1.0)
}

/// Each column's colour, for its header chip: backlog, in progress, done.
pub fn column_color(i: usize) -> Retained<NSColor> {
    match i {
        0 => NSColor::systemGrayColor(),
        // «В работе» red, «На ревью» yellow.
        1 => NSColor::systemRedColor(),
        2 => NSColor::systemYellowColor(),
        _ => NSColor::systemGreenColor(),
    }
}

/// A tag's capsule colour as CSS, for the notes editor.
pub fn tag_css(name: &str) -> String {
    let (r, g, b) = tag_ink(name);
    format!("{r},{g},{b}")
}

/// The editor's background in each appearance, worst case for the text on it: the
/// darkest light one and the lightest dark one it shows over.
const EDITOR_BG_LIGHT: Rgb = (0xE4, 0xE4, 0xE4);
const EDITOR_BG_DARK: Rgb = (0x30, 0x30, 0x30);
/// The least contrast tag text may have against its background.
const TAG_CONTRAST: f64 = 4.5;


// ---- vivid colours (OKLCH) ----

/// Lightness change (OKLCH L) of the glass tints in each appearance, and of the swatches.
const TINT_L_LIGHT: f64 = 0.0;
const TINT_L_DARK: f64 = -0.08;
const SWATCH_L: f64 = 0.0;
/// The most chroma asked for; less where sRGB cannot hold it at that lightness.
const VIVID_C_MAX: f64 = 0.32;
// PALETTE TUNING (all the card colours come from the table `HUES` above through
// `vivid`, so these few numbers and the table are all there is to tweak):
// the lightness range the most saturated version of a hue is looked for in, and
// how much of the tint the glass takes (`YATT_TINT_ALPHA` tries other values).
const VIVID_L_MIN: f64 = 0.58;
const VIVID_L_MAX: f64 = 0.74;
const VIVID_L_MAX_YELLOW: f64 = 0.90;
const TINT_ALPHA_DEFAULT: f64 = 0.72;

fn to_oklch((r, g, b): Rgb) -> (f64, f64, f64) {
    let lin = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (lin(r), lin(g), lin(b));
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    let ll = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s;
    let a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
    let bb = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
    (ll, (a * a + bb * bb).sqrt(), bb.atan2(a).to_degrees().rem_euclid(360.0))
}

fn from_oklch(ll: f64, c: f64, h: f64) -> Option<Rgb> {
    let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
    let l = (ll + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let m = (ll - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let s = (ll - 0.0894841775 * a - 1.2914855480 * b).powi(3);
    let r = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
    let g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
    let bl = -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s;
    if ![r, g, bl].iter().all(|v| (-0.0005..=1.0005).contains(v)) {
        return None;
    }
    let enc = |v: f64| {
        let v = v.clamp(0.0, 1.0);
        let v = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (v * 255.0).round() as u8
    };
    Some((enc(r), enc(g), enc(bl)))
}

/// The colour made vivid: its own hue and lightness (kept between 0.62 and 0.84,
/// so a bright yellow or lime stays bright instead of turning olive), `dl` added
/// to it, and as much chroma as sRGB allows (up to [`VIVID_C_MAX`]). A muted colour
/// (sage, tan) keeps its own chroma, and a colourless one (the white card) is left
/// as it is.
pub fn vivid(c: Rgb, dl: f64) -> Rgb {
    let (_, chroma, h) = to_oklch(c);
    if chroma < 0.02 {
        return c;
    }
    let (l0, _, _) = to_oklch(c);
    if chroma < 0.08 {
        // Muted on purpose (sage, tan): its own lightness and chroma.
        return c;
    }
    // The lightness, between 0.60 and 0.86, where this hue holds the most chroma
    // in sRGB (its cusp): the most saturated version of it that still is the same
    // colour. `dl` shifts it (the dark appearance's tint).
    let max_chroma = |l: f64| {
        let mut k = VIVID_C_MAX;
        while k > 0.0 {
            if from_oklch(l, k, h).is_some() {
                return k;
            }
            k -= 0.005;
        }
        0.0
    };
    // Yellows and limes are only vivid when light; the rest stay deeper.
    let upper = if (80.0..=130.0).contains(&h) { VIVID_L_MAX_YELLOW } else { VIVID_L_MAX };
    let mut best = (l0.clamp(VIVID_L_MIN, upper), 0.0);
    let mut l = VIVID_L_MIN;
    while l <= upper {
        let k = max_chroma(l);
        if k > best.1 + 1e-9 {
            best = (l, k);
        }
        l += 0.02;
    }
    let l = (best.0 + dl).clamp(0.5, 0.9);
    from_oklch(l, max_chroma(l), h).unwrap_or(c)
}

/// A palette colour as its swatch: the vivid one (the white card's stays white).
pub fn vivid_swatch(hue: usize) -> Rgb {
    vivid(HUES[hue % HUES.len()].0, SWATCH_L)
}

fn luminance((r, g, b): Rgb) -> f64 {
    let lin = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// WCAG contrast ratio of two colours.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

fn to_hsl((r, g, b): Rgb) -> (f64, f64, f64) {
    let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let l = (mx + mn) / 2.0;
    if (mx - mn).abs() < 1e-9 {
        return (0.0, 0.0, l);
    }
    let d = mx - mn;
    let s = if l > 0.5 { d / (2.0 - mx - mn) } else { d / (mx + mn) };
    let h = if mx == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s, l)
}

fn from_hsl(h: f64, s: f64, l: f64) -> Rgb {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h / 60.0).floor() as i32 % 6 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let q = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    (q(r), q(g), q(b))
}

/// A swatch as tag text on the editor's background: the same hue, its lightness
/// moved (darker in the light appearance, lighter in the dark) until the contrast
/// reaches [`TAG_CONTRAST`]. Bright swatches stay as they are where they already do.
pub fn tag_text_rgb(swatch: Rgb, dark: bool) -> Rgb {
    let bg = if dark { EDITOR_BG_DARK } else { EDITOR_BG_LIGHT };
    if contrast(swatch, bg) >= TAG_CONTRAST {
        return swatch;
    }
    let (h, s, mut l) = to_hsl(swatch);
    let step = if dark { 0.01 } else { -0.01 };
    let mut out = swatch;
    for _ in 0..100 {
        l = (l + step).clamp(0.0, 1.0);
        out = from_hsl(h, s, l);
        if contrast(out, bg) >= TAG_CONTRAST {
            break;
        }
    }
    out
}

/// A tag's text colour in the current appearance.
pub fn tag_ink(name: &str) -> Rgb {
    tag_text_rgb(vivid_swatch(tag_hue(name)), dark())
}

/// A tag's text colour as an NSColor.
pub fn tag_ink_color(name: &str) -> Retained<NSColor> {
    rgb(tag_ink(name), 1.0)
}

/// The notes editor's ink on the window's own background: near-black in light,
/// near-white in dark, so the text reads at full contrast.
pub fn editor_ink_css() -> String {
    if dark() { "#f5f5f7" } else { "#1d1d1f" }.to_string()
}

/// The card's text colour as CSS, for the notes editor.
pub fn text_css(hue: usize) -> String {
    let (r, g, b) = palette()[hue % HUES.len()].1;
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// The blur under a card's tint: what is behind it in the window (other cards,
/// text, grid lines), blurred by [`CARD_BLUR`] points with no material colour of
/// its own. A backdrop layer with a Gaussian blur filter, the way the system's own
/// blur views work inside (private Core Animation classes, looked up at run time);
/// a system within-window blur where those are missing.
pub fn card_blur(mtm: MainThreadMarker) -> Retained<NSView> {
    if real_glass() {
        // The system's Liquid Glass as it is: its own edge, highlight and
        // shadow, coloured only through its tint. Nothing of ours over or under it.
        let glass = NSGlassEffectView::new(mtm);
        glass.setCornerRadius(CARD_RADIUS);
        let style = match std::env::var("YATT_GLASS_STYLE").as_deref() {
            Ok("clear") => NSGlassEffectViewStyle::Clear,
            _ => NSGlassEffectViewStyle::Regular,
        };
        glass.setStyle(style);
        tune_glass(&glass);
        if std::env::var_os("YATT_DUMP").is_some() {
            eprintln!("card_blur: NSGlassEffectView path");
            dump_tree(&glass, 0);
        }
        return Retained::into_super(glass);
    }
    if std::env::var_os("YATT_DUMP").is_some() {
        eprintln!("card_blur: fallback path (no NSGlassEffectView)");
    }
    if let Some(layer) = backdrop_layer(CARD_BLUR) {
        round(&layer, CARD_RADIUS);
        layer.setMasksToBounds(true);
        // A layer-hosting view: AppKit keeps the layer sized to the view.
        let view = FlippedView::new(mtm, NSRect::ZERO);
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        return Retained::into_super(view);
    }
    let view = NSVisualEffectView::new(mtm);
    view.setMaterial(NSVisualEffectMaterial::Popover);
    view.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
    view.setState(NSVisualEffectState::Active);
    view.setWantsLayer(true);
    if let Some(layer) = view.layer() {
        round(&layer, CARD_RADIUS);
        layer.setMasksToBounds(true);
    }
    Retained::into_super(view)
}

/// The cards' backdrop: a plain backdrop blur of exactly [`CARD_BLUR`] points
/// with the saturation boost, the lightest frost there is. The system's Liquid Glass
/// (`NSGlassEffectView`) is used where the system has it; `YATT_GLASS=0` falls
/// back to the plain backdrop blur.
pub fn real_glass() -> bool {
    thread_local! {
        static ON: bool = std::env::var_os("YATT_GLASS").is_none_or(|v| v != "0")
            && AnyClass::get(c"NSGlassEffectView").is_some();
    }
    ON.with(|on| *on)
}

/// Debug: prints a view's subview and layer classes (`YATT_DUMP=1`).
pub fn dump_tree(view: &NSView, depth: usize) {
    let pad = "  ".repeat(depth);
    eprintln!(
        "{pad}view {} hidden={} alpha={:.2}",
        view.class().name().to_string_lossy(),
        view.isHidden(),
        view.alphaValue()
    );
    if let Some(layer) = view.layer() {
        let bg = layer
            .backgroundColor()
            .map(|c| objc2_core_graphics::CGColor::alpha(Some(&c)))
            .unwrap_or(0.0);
        eprintln!(
            "{pad}  layer {} opacity={:.2} bg_alpha={:.2} contents={} filters={} sublayers={}",
            layer.class().name().to_string_lossy(),
            layer.opacity(),
            bg,
            unsafe { layer.contents() }.is_some(),
            layer.filters().map_or(0, |f| f.count()),
            unsafe { layer.sublayers() }.map_or(0, |l| l.count()),
        );
    }
    for sub in view.subviews().iter() {
        dump_tree(&sub, depth + 1);
    }
}

/// Gives every rounded layer under `layer` (the system glass draws its shape,
/// rim and highlight in layers of its own, made lazily on first display) the
/// continuous corner curve of system controls instead of a circular arc.
/// Returns how many rounded layers it found.
pub fn continuous_layers(layer: &CALayer) -> usize {
    let mut n = 0;
    if layer.cornerRadius() > 0.0 {
        layer.setCornerCurve(unsafe { kCACornerCurveContinuous });
        n += 1;
    }
    if let Some(mask) = layer.mask() {
        n += continuous_layers(&mask);
    }
    if let Some(subs) = unsafe { layer.sublayers() } {
        for sub in subs.iter() {
            n += continuous_layers(&sub);
        }
    }
    n
}

/// Debug: prints a layer tree with each layer's corners (`YATT_DUMP=1`).
pub fn dump_layers(layer: &CALayer, depth: usize) {
    let pad = "  ".repeat(depth);
    let b = layer.bounds();
    eprintln!(
        "{pad}{} {:.0}x{:.0} radius={:.1} curve={} mask={} filters={}",
        layer.class().name().to_string_lossy(),
        b.size.width,
        b.size.height,
        layer.cornerRadius(),
        layer.cornerCurve(),
        layer.mask().is_some(),
        layer.filters().map_or(0, |f| f.count()),
    );
    if let Some(mask) = layer.mask() {
        eprintln!("{pad} mask:");
        dump_layers(&mask, depth + 1);
    }
    if let Some(subs) = unsafe { layer.sublayers() } {
        for sub in subs.iter() {
            dump_layers(&sub, depth + 1);
        }
    }
}

/// `NSGlassEffectView` has no public blur radius. What it exposes beyond `style`
/// and `tintColor` are private integer properties (`_variant`, `_subvariant`,
/// `_scrimState`, `_subduedState`, `_contentLensing`, `_adaptiveAppearance`;
/// there is no "splay"). Their values are undocumented, so they stay at the
/// system's defaults unless set for a try with `YATT_GLASS_VARIANT`,
/// `YATT_GLASS_SCRIM`, `YATT_GLASS_SUBDUED`, `YATT_GLASS_LENSING`,
/// `YATT_GLASS_ADAPTIVE` (integers).
fn tune_glass(glass: &NSGlassEffectView) {
    for (key, var) in [
        ("_variant", "YATT_GLASS_VARIANT"),
        ("_scrimState", "YATT_GLASS_SCRIM"),
        ("_subduedState", "YATT_GLASS_SUBDUED"),
        ("_contentLensing", "YATT_GLASS_LENSING"),
        ("_adaptiveAppearance", "YATT_GLASS_ADAPTIVE"),
    ] {
        let Some(value) = std::env::var(var)
            .ok()
            .and_then(|v| v.parse::<isize>().ok())
        else {
            continue;
        };
        let number = NSNumber::new_isize(value);
        unsafe { glass.setValue_forKey(Some(&number), &NSString::from_str(key)) };
    }
}

/// A `CABackdropLayer` blurring what is behind it by `radius` points, if the
/// running system has the classes.
fn backdrop_layer(radius: f64) -> Option<Retained<CALayer>> {
    let backdrop = AnyClass::get(c"CABackdropLayer")?;
    let filter_class = AnyClass::get(c"CAFilter")?;
    let filter = |kind: &NSString| -> Option<Retained<NSObject>> {
        unsafe { msg_send![filter_class, filterWithType: kind] }
    };
    // Like CSS `backdrop-filter: blur(<radius>px) saturate(1.5)`.
    let blur = filter(ns_string!("gaussianBlur"))?;
    let saturate = filter(ns_string!("colorSaturate"))?;
    let layer: Option<Retained<CALayer>> = unsafe { msg_send![backdrop, layer] };
    let layer = layer?;
    unsafe {
        blur.setValue_forKey(Some(&NSNumber::new_f64(radius)), ns_string!("inputRadius"));
        blur.setValue_forKey(
            Some(&NSNumber::new_bool(true)),
            ns_string!("inputNormalizeEdges"),
        );
        saturate.setValue_forKey(
            Some(&NSNumber::new_f64(CARD_SATURATE)),
            ns_string!("inputAmount"),
        );
        let filters: Retained<NSArray> =
            Retained::cast_unchecked(NSArray::from_retained_slice(&[blur, saturate]));
        layer.setFilters(Some(&filters));
    }
    Some(layer)
}

/// A Gaussian blur filter of `radius` points.
pub fn gaussian(radius: f64) -> Option<Retained<CIFilter>> {
    let filter = unsafe { CIFilter::filterWithName(ns_string!("CIGaussianBlur")) }?;
    unsafe {
        filter.setDefaults();
        filter.setValue_forKey(Some(&NSNumber::new_f64(radius)), ns_string!("inputRadius"));
    }
    Some(filter)
}

/// Rounds a layer's corners as a continuous squircle, the way system controls are.
/// Adds a rounded rect with continuous corners (the curve Core Animation's
/// `kCACornerCurveContinuous` draws) to `path`. The corner starts 1.53 radii
/// from each edge's end; a rect too small for that gets a smaller radius.
pub fn continuous_rect(path: &CGMutablePath, x: f64, y: f64, w: f64, h: f64, r: f64) {
    const L: f64 = 1.528_664_83;
    let r = r.min(w.min(h) / 2.0 / L).max(0.0);
    // One corner as offsets from the corner point along its two edges, from the
    // first edge to the second: (along the first edge back, along the second in).
    const CURVES: [[(f64, f64); 3]; 3] = [
        [
            (1.088_493_23, 0.0),
            (0.868_407_01, 0.0),
            (0.631_493_99, 0.074_911_00),
        ],
        [
            (0.372_823_92, 0.169_058_99),
            (0.169_058_99, 0.372_823_92),
            (0.074_911_00, 0.631_493_99),
        ],
        [(0.0, 0.868_407_01), (0.0, 1.088_493_23), (0.0, L)],
    ];
    // Corner points and the unit directions of "back along the first edge" and
    // "in along the second", clockwise in a y-down frame from the top right.
    let corners = [
        ((x + w, y), (-1.0, 0.0), (0.0, 1.0)),
        ((x + w, y + h), (0.0, -1.0), (-1.0, 0.0)),
        ((x, y + h), (1.0, 0.0), (0.0, -1.0)),
        ((x, y), (0.0, 1.0), (1.0, 0.0)),
    ];
    let at =
        |(cx, cy): (f64, f64), (ax, ay): (f64, f64), (bx, by): (f64, f64), (u, v): (f64, f64)| {
            (cx + (ax * u + bx * v) * r, cy + (ay * u + by * v) * r)
        };
    unsafe {
        let (sx, sy) = at(corners[3].0, corners[3].1, corners[3].2, (0.0, L));
        CGMutablePath::move_to_point(Some(path), std::ptr::null(), sx, sy);
        for (c, a, b) in corners {
            let (lx, ly) = at(c, a, b, (L, 0.0));
            CGMutablePath::add_line_to_point(Some(path), std::ptr::null(), lx, ly);
            for [p1, p2, p3] in CURVES {
                let ((x1, y1), (x2, y2), (x3, y3)) =
                    (at(c, a, b, p1), at(c, a, b, p2), at(c, a, b, p3));
                CGMutablePath::add_curve_to_point(
                    Some(path),
                    std::ptr::null(),
                    x1,
                    y1,
                    x2,
                    y2,
                    x3,
                    y3,
                );
            }
        }
    }
    CGMutablePath::close_subpath(Some(path));
}

/// Room around a card for its outer shadow, in points.
const EDGE_PAD: f64 = 4.0;
/// Pixels per point the edge bitmaps are drawn at.
const EDGE_SCALE: f64 = 2.0;
/// Size of a card corner's region in an edge bitmap, in points.
const EDGE_CORNER: f64 = 32.0;

/// Draws one edge bitmap: a card-shaped hole `inset` points in from the sides,
/// handed to `draw` with the context scaled to points, as a 9-slice source.
fn edge_image(
    inset: f64,
    draw: impl Fn(&CGContext, &CGMutablePath, f64),
) -> Option<CFRetained<CGImage>> {
    let side = 2.0 * (EDGE_CORNER + inset) + 1.0;
    let px = (side * EDGE_SCALE).ceil() as usize;
    let space = CGColorSpace::new_device_rgb()?;
    let info = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
    let cx =
        unsafe { CGBitmapContextCreate(std::ptr::null_mut(), px, px, 8, 0, Some(&space), info)? };
    CGContext::scale_ctm(Some(&cx), EDGE_SCALE, EDGE_SCALE);
    let card = CGMutablePath::new();
    let inner = side - 2.0 * inset;
    continuous_rect(&card, inset, inset, inner, inner, CARD_RADIUS);
    draw(&cx, &card, side);
    CGBitmapContextCreateImage(Some(&cx))
}

/// The card's two edge layers, drawn once as 9-slice bitmaps so they cost no
/// more than a picture however many cards move:
/// - outside, the outline: a black 1 px shadow at 30%, 1 px blur, no offset,
///   only outside the card;
/// - inside, a white 2 px inner shadow along the edge, only inside it.
///   Nothing else draws at the edge: no stroke, no glow.
pub struct Edges {
    /// The shadow of a carried card, hidden until it is lifted.
    pub lift: Retained<NSView>,
    lift_layer: Retained<CALayer>,
    pub outer: Retained<NSView>,
    pub inner: Retained<NSView>,
    /// The selection: a blue ring outside the outline, never on the card itself.
    pub ring: Retained<NSView>,
    ring_layer: Retained<CALayer>,
}

impl Edges {
    pub fn new(mtm: MainThreadMarker) -> Self {
        let layer_view = |image: Option<&CGImage>, inset: f64| {
            // A layer-hosting view: AppKit leaves the layer's contents alone.
            let view = FlippedView::new(mtm, NSRect::ZERO);
            view.setLayer(Some(&edge_layer(image, inset)));
            view.setWantsLayer(true);
            Retained::into_super(view)
        };
        let ring_layer = selection_ring_layer();
        ring_layer.setOpacity(0.0);
        let ring = FlippedView::new(mtm, NSRect::ZERO);
        ring.setLayer(Some(&ring_layer));
        ring.setWantsLayer(true);
        let lift_layer = lift_image().map_or_else(CALayer::new, |i| edge_layer(Some(&i), LIFT_PAD));
        lift_layer.setOpacity(0.0);
        let lift = FlippedView::new(mtm, NSRect::ZERO);
        lift.setLayer(Some(&lift_layer));
        lift.setWantsLayer(true);
        // The system glass draws its own white edge; the thin dark outline
        // it lacks is the outer layer here. No inner glow of our own.
        with_edge_images(|outer, _| Self {
            lift: Retained::into_super(lift),
            lift_layer,
            outer: layer_view(if real_glass() { None } else { outer }, EDGE_PAD),
            inner: layer_view(None, 0.0),
            ring: Retained::into_super(ring),
            ring_layer,
        })
    }

    /// The inner edge for the current appearance.
    pub fn restyle(&self) {
        // Nothing to redraw: the inner edge is the system glass's own.
    }

    /// Fits both layers to a `w` × `h` card at the origin of its view.
    pub fn layout(&self, w: f64, h: f64) {
        self.layout_scaled(w, h, 1.0);
    }

    /// The same for a card shown at `scale` of its size: the edges' corners,
    /// blur and depth and the ring's gap, width and corners shrink with it. The
    /// edge bitmaps are shown at a matching density, so their 9-slice corners
    /// cover `scale` times the points.
    pub fn layout_scaled(&self, w: f64, h: f64, scale: f64) {
        let s = scale.max(0.05);
        let lp = LIFT_PAD * s;
        self.lift.setFrame(NSRect::new(
            NSPoint::new(-lp, -lp),
            NSSize::new(w + 2.0 * lp, h + 2.0 * lp),
        ));
        self.lift_layer.setContentsScale(EDGE_SCALE / s);
        let pad = EDGE_PAD * s;
        self.outer.setFrame(NSRect::new(
            NSPoint::new(-pad, -pad),
            NSSize::new(w + 2.0 * pad, h + 2.0 * pad),
        ));
        self.inner
            .setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(w, h)));
        for v in [&self.outer, &self.inner] {
            if let Some(layer) = v.layer() {
                layer.setContentsScale(EDGE_SCALE / s);
            }
        }
        let o = (RING_GAP + RING_WIDTH) * s;
        self.ring.setFrame(NSRect::new(
            NSPoint::new(-o, -o),
            NSSize::new(w + 2.0 * o, h + 2.0 * o),
        ));
        self.ring_layer.setCornerRadius(CARD_RADIUS * s + o);
        self.ring_layer.setBorderWidth(RING_WIDTH * s);
    }

    /// Shows the carried card's shadow, or puts it away, easing over.
    pub fn set_lifted(&self, on: bool) {
        let layer = self.lift_layer.clone();
        crate::motion::eased(crate::motion::GLASS_SECS, move || {
            layer.setOpacity(if on { 1.0 } else { 0.0 })
        });
    }

    /// Shows or hides the selection ring, easing over.
    pub fn set_selected(&self, on: bool) {
        let layer = self.ring_layer.clone();
        crate::motion::eased(crate::motion::SOFTEN_SECS, move || {
            layer.setOpacity(if on { 1.0 } else { 0.0 })
        });
    }

    /// Lets both layers follow their view's size from now on.
    pub fn follow(&self, w: f64, h: f64) {
        self.layout(w, h);
        let mask = NSAutoresizingMaskOptions::ViewWidthSizable
            | NSAutoresizingMaskOptions::ViewHeightSizable;
        self.outer.setAutoresizingMask(mask);
        self.inner.setAutoresizingMask(mask);
    }
}

/// The carried card's shadow as a 9-slice bitmap, drawn once: only outside the
/// card, soft and dropped a little.
fn lift_image() -> Option<CFRetained<CGImage>> {
    thread_local! {
        static IMAGE: Option<CFRetained<CGImage>> = edge_image(LIFT_PAD, |cx, card, side| {
            let all = CGMutablePath::new();
            unsafe {
                CGMutablePath::add_rect(Some(&all), std::ptr::null(), CGRect::new(CGPoint::ZERO, CGSize::new(side, side)));
                CGMutablePath::add_path(Some(&all), std::ptr::null(), Some(card));
            }
            CGContext::add_path(Some(cx), Some(&all));
            CGContext::eo_clip(Some(cx));
            let black = CGColor::new_srgb(0.0, 0.0, 0.0, LIFT_ALPHA);
            // Shadow offsets and blur are in device pixels; y runs up here.
            CGContext::set_shadow_with_color(
                Some(cx),
                CGSize::new(0.0, -LIFT_DROP * EDGE_SCALE),
                LIFT_BLUR * EDGE_SCALE,
                Some(&black),
            );
            CGContext::set_fill_color_with_color(Some(cx), Some(&CGColor::new_srgb(0.0, 0.0, 0.0, 1.0)));
            CGContext::add_path(Some(cx), Some(card));
            CGContext::fill_path(Some(cx));
        });
    }
    IMAGE.with(|i| i.clone())
}

/// The outline, and the inner edge for light and dark.
type EdgeImages = (
    Option<CFRetained<CGImage>>,
    Option<CFRetained<CGImage>>,
    Option<CFRetained<CGImage>>,
);

/// The white inner edge at `alpha`.
fn inner_edge(alpha: f64) -> Option<CFRetained<CGImage>> {
    edge_image(0.0, move |cx, card, _side| {
        // Clip to the card and stroke its outline again and again, each
        // time wider and faint: the strokes pile up at the edge and thin
        // out inwards, a white band fading over INSET_DEPTH points.
        // (A shadow would be blurred in device pixels, not points, and
        // reads at only half its alpha right at the edge.)
        CGContext::add_path(Some(cx), Some(card));
        CGContext::clip(Some(cx));
        let n = INSET_STEPS as f64;
        let a = 1.0 - (1.0 - alpha).powf(1.0 / n);
        let white = CGColor::new_srgb(1.0, 1.0, 1.0, a);
        CGContext::set_stroke_color_with_color(Some(cx), Some(&white));
        for k in 0..INSET_STEPS {
            // The stroke straddles the outline: half of it lies inside.
            // Half-widths of DEPTH·(1 − √(k/n)) stack up to a glow that
            // fades as (1 − d/DEPTH)², soft all the way, no line.
            let half = INSET_DEPTH * (1.0 - (k as f64 / n).sqrt());
            CGContext::set_line_width(Some(cx), 2.0 * half);
            CGContext::add_path(Some(cx), Some(card));
            CGContext::stroke_path(Some(cx));
        }
    })
}

/// The outline and inner-edge bitmaps, drawn once per thread.
fn with_edge_images<R>(f: impl FnOnce(Option<&CGImage>, Option<&CGImage>) -> R) -> R {
    thread_local! {
        static IMAGES: EdgeImages = (
            edge_image(EDGE_PAD, |cx, card, side| {
                // Clip to outside the card, then let a filled card cast its
                // shadow: only the part outside remains.
                let all = CGMutablePath::new();
                unsafe {
                    CGMutablePath::add_rect(Some(&all), std::ptr::null(), CGRect::new(CGPoint::ZERO, CGSize::new(side, side)));
                    CGMutablePath::add_path(Some(&all), std::ptr::null(), Some(card));
                }
                CGContext::add_path(Some(cx), Some(&all));
                CGContext::eo_clip(Some(cx));
                let black = CGColor::new_srgb(0.0, 0.0, 0.0, OUTLINE_ALPHA);
                // Shadow blur is in device pixels whatever the scale: in points it is this.
                CGContext::set_shadow_with_color(Some(cx), CGSize::new(0.0, 0.0), OUTLINE_BLUR * EDGE_SCALE, Some(&black));
                CGContext::set_fill_color_with_color(Some(cx), Some(&CGColor::new_srgb(0.0, 0.0, 0.0, 1.0)));
                CGContext::add_path(Some(cx), Some(card));
                CGContext::fill_path(Some(cx));
            }),
            inner_edge(INSET_ALPHA),
            inner_edge(INSET_ALPHA_DARK),
        );
    }
    IMAGES.with(|(outer, light, dark)| {
        f(
            outer.as_deref(),
            if self::dark() { dark } else { light }.as_deref(),
        )
    })
}

/// Where the selection ring sits: `RING_GAP` points outside the card (clear of
/// the 1 pt outline), `RING_WIDTH` wide.
const RING_GAP: f64 = 1.5;
const RING_WIDTH: f64 = 2.0;

/// The selection ring's layer: an accent stroke on the inside of its bounds, with
/// continuous corners whose radius is the card's plus the outset, so it runs
/// parallel to the card's edge. No fill, no inset, no white line.
fn selection_ring_layer() -> Retained<CALayer> {
    let layer = CALayer::new();
    round(&layer, CARD_RADIUS + RING_GAP + RING_WIDTH);
    layer.setBorderWidth(RING_WIDTH);
    layer.setBorderColor(Some(&NSColor::controlAccentColor().CGColor()));
    layer
}

/// A 9-slice layer showing an edge bitmap whose card shape sits `inset` points
/// in from its sides.
fn edge_layer(image: Option<&CGImage>, inset: f64) -> Retained<CALayer> {
    let layer = CALayer::new();
    if let Some(image) = image {
        let image: &AnyObject = unsafe { &*(image as *const CGImage).cast::<AnyObject>() };
        unsafe { layer.setContents(Some(image)) };
    }
    let side = 2.0 * (EDGE_CORNER + inset) + 1.0;
    let c = (EDGE_CORNER + inset) / side;
    layer.setContentsCenter(CGRect::new(
        CGPoint::new(c, c),
        CGSize::new(1.0 / side, 1.0 / side),
    ));
    layer.setContentsScale(EDGE_SCALE);
    layer
}

/// The outline: black at 50%, blurred 1 pt.
const OUTLINE_ALPHA: f64 = 0.5;
const OUTLINE_BLUR: f64 = 1.0;
/// The inner edge: a soft white glow, 61% at the edge, fading out on an ease-out
/// curve over 3.75 pt, drawn as stacked strokes.
const INSET_ALPHA: f64 = 0.61;
/// On a dark card the white edge is fainter, or it reads as a frame.
const INSET_ALPHA_DARK: f64 = 0.2;
const INSET_DEPTH: f64 = 3.75;
const INSET_STEPS: usize = 24;

/// The shadow under a carried card: 20% black, 24 pt blur, 8 pt down.
const LIFT_PAD: f64 = 40.0;
const LIFT_ALPHA: f64 = 0.2;
const LIFT_BLUR: f64 = 24.0;
const LIFT_DROP: f64 = 8.0;

/// The cards' backdrop (blur and saturation) for a small rounded surface, such
/// as a column chip, `radius` round at the corners.
pub fn chip_blur(mtm: MainThreadMarker, radius: f64) -> Retained<NSView> {
    let view = FlippedView::new(mtm, NSRect::ZERO);
    if let Some(layer) = backdrop_layer(CARD_BLUR) {
        round(&layer, radius);
        layer.setMasksToBounds(true);
        view.setLayer(Some(&layer));
    }
    view.setWantsLayer(true);
    Retained::into_super(view)
}

/// Card glyph bitmaps by symbol name and hue.
type GlyphCache = std::collections::HashMap<(String, usize, bool), Option<Retained<CGImage>>>;

/// Gives a card's backdrop (as made by [`card_blur`]) the corner radius of a card
/// at `scale` of its size.
pub fn set_blur_corners(view: &NSView, scale: f64) {
    let r = CARD_RADIUS * scale;
    if let Some(glass) = view.downcast_ref::<NSGlassEffectView>() {
        glass.setCornerRadius(r);
        if let Some(layer) = glass.layer() {
            continuous_layers(&layer);
        }
    } else if let Some(layer) = view.layer() {
        layer.setCornerRadius(r);
    }
    for sub in view.subviews().iter() {
        set_blur_corners(&sub, scale);
    }
}

/// A card's glyph (an SF Symbol) in the card's ink, drawn once per symbol and
/// hue and shown as a layer's contents.
/// A card's glyph as a bitmap in the card's ink, cached per symbol and hue.
pub fn glyph_image(symbol: &str, hue: usize) -> Option<Retained<CGImage>> {
    thread_local! {
        static CACHE: std::cell::RefCell<GlyphCache> =
            Default::default();
    }
    CACHE.with(|cache| {
        cache
            .borrow_mut()
            .entry((symbol.to_string(), if inactive() { NEUTRAL_HUE } else { hue }, dark()))
            .or_insert_with(|| {
                let ink = text(hue).colorWithAlphaComponent(0.8);
                let base = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                    &NSString::from_str(symbol),
                    None,
                )
                .or_else(|| {
                    NSImage::imageWithSystemSymbolName_accessibilityDescription(
                        ns_string!("questionmark.circle"),
                        None,
                    )
                })?;
                let config = NSImageSymbolConfiguration::configurationWithPaletteColors(
                    &NSArray::from_retained_slice(&[ink]),
                );
                let tinted = base.imageWithSymbolConfiguration(&config)?;
                let size = tinted.size();
                // Fit the symbol into 22 pt, at 2 px per point.
                let k = 22.0 / size.width.max(size.height).max(1.0);
                let mut rect = NSRect::new(
                    NSPoint::ZERO,
                    NSSize::new(size.width * k * EDGE_SCALE, size.height * k * EDGE_SCALE),
                );
                unsafe { tinted.CGImageForProposedRect_context_hints(&mut rect, None, None) }
            })
            .clone()
    })
}

pub fn glyph_view(mtm: MainThreadMarker, symbol: &str, hue: usize) -> Retained<NSView> {
    let image = glyph_image(symbol, hue);
    let layer = CALayer::new();
    if let Some(image) = image.as_deref() {
        let image: &AnyObject = unsafe { &*(image as *const CGImage).cast::<AnyObject>() };
        unsafe { layer.setContents(Some(image)) };
    }
    layer.setContentsGravity(unsafe { objc2_quartz_core::kCAGravityResizeAspect });
    layer.setContentsScale(EDGE_SCALE);
    let view = FlippedView::new(mtm, NSRect::ZERO);
    view.setLayer(Some(&layer));
    view.setWantsLayer(true);
    Retained::into_super(view)
}

/// Sets a label's text with `kern` points of tracking, in the label's own font,
/// colour and truncation (an attributed string brings its own and would otherwise
/// fall back to the defaults).
pub fn set_tracked(label: &NSTextField, text: &str, kern: f64) {
    if label.stringValue().to_string() == text {
        return;
    }
    set_tracked_value(label, text, kern);
}

/// Reapplies a tracked label's attributes after its font or colour changes.
pub fn refresh_tracked(label: &NSTextField, kern: f64) {
    let text = label.stringValue().to_string();
    set_tracked_value(label, &text, kern);
}

fn set_tracked_value(label: &NSTextField, text: &str, kern: f64) {
    let style = NSMutableParagraphStyle::new();
    style.setLineBreakMode(label.lineBreakMode());
    style.setAlignment(label.alignment());
    let mut keys: Vec<&NSAttributedStringKey> = Vec::new();
    let mut values: Vec<Retained<AnyObject>> = Vec::new();
    unsafe {
        keys.push(NSKernAttributeName);
        values.push(Retained::into_super(Retained::into_super(
            Retained::into_super(NSNumber::new_f64(kern)),
        )));
        keys.push(NSParagraphStyleAttributeName);
        values.push(Retained::into_super(Retained::into_super(
            Retained::into_super(style),
        )));
        if let Some(font) = label.font() {
            keys.push(NSFontAttributeName);
            values.push(Retained::into_super(Retained::into_super(font)));
        }
        if let Some(color) = label.textColor() {
            keys.push(NSForegroundColorAttributeName);
            values.push(Retained::into_super(Retained::into_super(color)));
        }
    }
    let attrs = NSDictionary::from_retained_objects(&keys, &values);
    let string = unsafe {
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &NSString::from_str(text),
            Some(&attrs),
        )
    };
    label.setAttributedStringValue(&string);
}

pub fn round(layer: &CALayer, radius: f64) {
    layer.setCornerRadius(radius);
    layer.setCornerCurve(unsafe { kCACornerCurveContinuous });
}

/// A native glass surface: `NSGlassEffectView` where the system has it, a
/// within-window blur with a hairline rim otherwise. Put content into the
/// returned flipped view; it tracks the glass's size.
pub fn glass(mtm: MainThreadMarker, radius: f64) -> (Retained<NSView>, Retained<FlippedView>) {
    let content = FlippedView::new(mtm, NSRect::ZERO);
    content.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    if AnyClass::get(c"NSGlassEffectView").is_some() {
        let glass = NSGlassEffectView::new(mtm);
        glass.setCornerRadius(radius);
        glass.setContentView(Some(&content));
        return (Retained::into_super(glass), content);
    }
    let glass = NSVisualEffectView::new(mtm);
    glass.setMaterial(NSVisualEffectMaterial::Popover);
    glass.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
    glass.setState(NSVisualEffectState::Active);
    glass.setWantsLayer(true);
    if let Some(layer) = glass.layer() {
        round(&layer, radius);
        layer.setMasksToBounds(true);
        layer.setBorderWidth(0.5);
        layer.setBorderColor(Some(&NSColor::separatorColor().CGColor()));
    }
    glass.addSubview(&content);
    (Retained::into_super(glass), content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vivid_table() {
        for (i, (c, _)) in HUES.iter().enumerate() {
            let before = to_oklch(*c);
            let out = vivid(*c, SWATCH_L);
            let after = to_oklch(out);
            eprintln!(
                "vivid hue {i:2}: OKLCH {:.2} {:.3} {:5.1}° -> {:.2} {:.3} {:5.1}°, {:?} -> {:?}",
                before.0, before.1, before.2, after.0, after.1, after.2, c, out
            );
        }
    }

    #[test]
    fn tag_text_reaches_its_contrast_in_both_appearances() {
        for (i, (swatch, _)) in HUES.iter().enumerate() {
            for dark in [false, true] {
                let bg = if dark { EDITOR_BG_DARK } else { EDITOR_BG_LIGHT };
                let ink = tag_text_rgb(*swatch, dark);
                let c = super::contrast(ink, bg);
                eprintln!("hue {i} {} swatch {:?} -> {:?} contrast {c:.2}", if dark { "dark " } else { "light" }, swatch, ink);
                assert!(c >= TAG_CONTRAST - 0.05, "hue {i} dark={dark}: {c}");
            }
        }
    }

    /// The light palette as it was before the dark appearance came in.
    const LIGHT_BEFORE_DARK: [(Rgb, Rgb); 6] = [
        ((0x6E, 0xA4, 0xFF), (0x1C, 0x33, 0x70)),
        ((0xFF, 0x7E, 0x9E), (0x6E, 0x1A, 0x30)),
        ((0xC0, 0x84, 0xFF), (0x42, 0x16, 0x6E)),
        ((0xE2, 0xF2, 0x5C), (0x4A, 0x52, 0x10)),
        ((0x6C, 0xCF, 0xB2), (0x14, 0x52, 0x42)),
        ((0xF2, 0xF2, 0xF5), (0x2E, 0x2E, 0x34)),
    ];

    #[test]
    fn the_light_palette_is_the_one_from_before_dark() {
        assert_eq!(HUES[..6], LIGHT_BEFORE_DARK);
        // Tasks with no colour of their own keep the hue they always had.
        // Ids made one after another spread evenly over those six.
        let mut seen = [0; 6];
        for _ in 0..600 {
            seen[hue_of(TaskId::new())] += 1;
        }
        assert!(seen.iter().all(|&n| (60..=140).contains(&n)), "{seen:?}");
    }

    /// WCAG contrast of `ink` over the card's tint on its board.
    fn contrast(ink: Rgb, tint: Rgb, alpha: f64, board: Rgb) -> f64 {
        let lin = |c: f64| {
            let c = c / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let lum = |(r, g, b): (f64, f64, f64)| 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
        let over = |f: u8, b: u8| f as f64 * alpha + b as f64 * (1.0 - alpha);
        let card = (
            over(tint.0, board.0),
            over(tint.1, board.1),
            over(tint.2, board.2),
        );
        let text = (ink.0 as f64, ink.1 as f64, ink.2 as f64);
        let (a, b) = (lum(card), lum(text));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn card_text_reads_on_its_tint_in_both_appearances() {
        for dark in [false, true] {
            set_dark(dark);
            // The window's background in each appearance.
            let board = if dark {
                (0x1E, 0x1E, 0x1E)
            } else {
                (0xFF, 0xFF, 0xFF)
            };
            for hue in 0..HUE_COUNT {
                let (tint, ink) = palette()[hue];
                let alpha = fill(hue).alphaComponent();
                let c = contrast(ink, tint, alpha, board);
                assert!(c >= 4.5, "hue {hue}, dark {dark}: contrast {c:.2}");
                // Dark ink in light, pale ink in dark: never the other way round.
                let sum = ink.0 as u32 + ink.1 as u32 + ink.2 as u32;
                assert_eq!(sum > 3 * 128, dark, "hue {hue}, dark {dark}: ink {ink:?}");
            }
        }
        set_dark(false);
    }

    /// Renders a card's plain layers (tint, then the inner edge; no backdrop) into
    /// a bitmap at 2 px per point and returns its BGRA pixels and row length.
    fn render_card(tint: (f64, f64, f64)) -> (Vec<u8>, usize) {
        render_card_at(tint, 1.0)
    }

    /// The same for a card shown at `scale`, set up the way `Edges` and the tint
    /// scale theirs.
    fn render_card_at(tint: (f64, f64, f64), scale: f64) -> (Vec<u8>, usize) {
        let (w, h) = (CARD_W * scale, CARD_H * scale);
        let root = CALayer::new();
        root.setFrame(CGRect::new(CGPoint::ZERO, CGSize::new(w, h)));
        let face = CALayer::new();
        face.setFrame(root.bounds());
        face.setBackgroundColor(Some(&CGColor::new_srgb(tint.0, tint.1, tint.2, 1.0)));
        round(&face, CARD_RADIUS * scale);
        let inner = edge_layer(None, 0.0);
        inner.setContentsScale(EDGE_SCALE / scale);
        inner.setFrame(root.bounds());
        root.addSublayer(&face);
        root.addSublayer(&inner);

        let (pw, ph) = ((w * EDGE_SCALE) as usize, (h * EDGE_SCALE) as usize);
        let mut px = vec![0u8; pw * ph * 4];
        let space = CGColorSpace::new_device_rgb().unwrap();
        let info = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
        let cx = unsafe {
            CGBitmapContextCreate(
                px.as_mut_ptr().cast(),
                pw,
                ph,
                8,
                pw * 4,
                Some(&space),
                info,
            )
        }
        .unwrap();
        CGContext::scale_ctm(Some(&cx), EDGE_SCALE, EDGE_SCALE);
        root.renderInContext(&cx);
        drop(cx);
        (px, pw)
    }

    /// Lightness (sum of R, G, B) at a point `x` points in from the left edge, on
    /// the card's middle row.
    fn light(px: &[u8], pw: usize, x: f64) -> u32 {
        let (col, row) = (
            (x * EDGE_SCALE) as usize,
            (CARD_H * EDGE_SCALE / 2.0) as usize,
        );
        let i = (row * pw + col) * 4;
        px[i] as u32 + px[i + 1] as u32 + px[i + 2] as u32
    }

    #[test]
    fn the_white_inset_shows_inside_the_edge_on_a_coloured_card() {
        // The purple of Тима's screenshot.
        let (px, pw) = render_card((0.78, 0.58, 0.95));
        let centre = light(&px, pw, CARD_W / 2.0);
        let at = |x| light(&px, pw, x);
        eprintln!(
            "lightness (R+G+B): 0.25 pt in {}, 1 pt {}, 1.5 pt {}, 2 pt {}, 3 pt {}, centre {centre}",
            at(0.25),
            at(1.0),
            at(1.5),
            at(2.0),
            at(3.0)
        );
        // Right inside the edge over half the way to white in light (the glow
        // is about half white there), fading softly, gone by about 4 pt.
        let white = 3 * 255;
        assert!(
            (at(0.25) - centre) * 100 > 50 * (white - centre),
            "edge {} vs centre {centre}",
            at(0.25)
        );
        assert!(
            (at(1.0) - centre) * 100 > 8 * (white - centre),
            "1 pt {}",
            at(1.0)
        );
        assert!(at(1.0) > at(1.5) && at(1.5) >= at(2.0));
        assert!(
            at(4.5) <= centre + 3,
            "4.5 pt {} vs centre {centre}",
            at(4.5)
        );
        // Dark keeps its fainter edge.
        const { assert!(INSET_ALPHA_DARK < INSET_ALPHA - 0.3) };
    }

    #[test]
    fn every_card_glyph_draws() {
        for symbol in GLYPHS {
            let image = glyph_image(symbol, 0).unwrap_or_else(|| panic!("{symbol}: no image"));
            let (w, h) = (CGImage::width(Some(&image)), CGImage::height(Some(&image)));
            assert!(w >= 16 && h >= 16, "{symbol}: {w}×{h}");
            // Some ink in it: draw it and look for opaque pixels.
            let mut px = vec![0u8; w * h * 4];
            let space = CGColorSpace::new_device_rgb().unwrap();
            let info =
                CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
            let cx = unsafe {
                CGBitmapContextCreate(px.as_mut_ptr().cast(), w, h, 8, w * 4, Some(&space), info)
            }
            .unwrap();
            CGContext::draw_image(
                Some(&cx),
                CGRect::new(CGPoint::ZERO, CGSize::new(w as f64, h as f64)),
                Some(&image),
            );
            drop(cx);
            let opaque = px.chunks(4).filter(|p| p[3] > 128).count();
            assert!(opaque > w * h / 20, "{symbol}: only {opaque} opaque pixels");
        }
    }

    #[test]
    fn a_card_at_0_8_has_its_edge_and_corners_at_0_8() {
        let tint = (0.78, 0.58, 0.95);
        let (full, fw) = render_card_at(tint, 1.0);
        let (small, sw) = render_card_at(tint, 0.8);
        let light = |px: &[u8], pw: usize, x: f64, y: f64| {
            let i = (((y * EDGE_SCALE) as usize) * pw + (x * EDGE_SCALE) as usize) * 4;
            px[i] as i32 + px[i + 1] as i32 + px[i + 2] as i32
        };
        // The white inner edge: what the full card shows d points in, the small
        // one shows 0.8 d in.
        for d in [0.5, 1.0, 1.5, 2.5] {
            let a = light(&full, fw, d, CARD_H / 2.0);
            let b = light(&small, sw, d * 0.8, CARD_H * 0.8 / 2.0);
            // Within what half a pixel of the 2 px/pt grid makes up.
            assert!((a - b).abs() <= 30, "{d} pt in: full {a}, at 0.8 {b}");
        }
        // The corner: a point 0.25 radii in from the corner along the diagonal
        // lies outside the full card's curve, and at 0.8 both corners shrink alike.
        let alpha = |px: &[u8], pw: usize, x: f64| {
            let i = (((x * EDGE_SCALE) as usize) * pw + (x * EDGE_SCALE) as usize) * 4;
            px[i + 3]
        };
        let p = 0.2 * CARD_RADIUS;
        assert_eq!(alpha(&full, fw, p), alpha(&small, sw, p * 0.8));
        assert!(alpha(&full, fw, p) < 40, "corner {}", alpha(&full, fw, p));
        assert!(alpha(&full, fw, 0.5 * CARD_RADIUS) > 200);
        assert!(alpha(&small, sw, 0.5 * CARD_RADIUS * 0.8) > 200);
    }

    /// Renders a selected card the way `Edges` stacks it (ring, outline, tint,
    /// inner edge) over white, 8 pt of margin all round, and returns the pixels
    /// along the middle row as (R, G, B) per point offset from the card's edge.
    fn selected_cross_section(tint: (f64, f64, f64), offsets: &[f64]) -> Vec<(u8, u8, u8)> {
        let m = 8.0;
        let (w, h) = (CARD_W + 2.0 * m, CARD_H + 2.0 * m);
        let root = CALayer::new();
        root.setFrame(CGRect::new(CGPoint::ZERO, CGSize::new(w, h)));
        root.setBackgroundColor(Some(&CGColor::new_srgb(1.0, 1.0, 1.0, 1.0)));
        let card = CGRect::new(CGPoint::new(m, m), CGSize::new(CARD_W, CARD_H));
        let around = |d: f64| {
            CGRect::new(
                CGPoint::new(m - d, m - d),
                CGSize::new(CARD_W + 2.0 * d, CARD_H + 2.0 * d),
            )
        };
        let ring = selection_ring_layer();
        ring.setFrame(around(RING_GAP + RING_WIDTH));
        let (outer, inner) =
            with_edge_images(|o, _| (edge_layer(o, EDGE_PAD), edge_layer(None, 0.0)));
        outer.setFrame(around(EDGE_PAD));
        inner.setFrame(card);
        let face = CALayer::new();
        face.setFrame(card);
        face.setBackgroundColor(Some(&CGColor::new_srgb(tint.0, tint.1, tint.2, 1.0)));
        round(&face, CARD_RADIUS);
        for l in [&ring, &outer, &face, &inner] {
            root.addSublayer(l);
        }
        let (pw, ph) = ((w * EDGE_SCALE) as usize, (h * EDGE_SCALE) as usize);
        let mut px = vec![0u8; pw * ph * 4];
        let space = CGColorSpace::new_device_rgb().unwrap();
        let info = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
        let cx = unsafe {
            CGBitmapContextCreate(
                px.as_mut_ptr().cast(),
                pw,
                ph,
                8,
                pw * 4,
                Some(&space),
                info,
            )
        }
        .unwrap();
        CGContext::scale_ctm(Some(&cx), EDGE_SCALE, EDGE_SCALE);
        root.renderInContext(&cx);
        drop(cx);
        let row = (h * EDGE_SCALE / 2.0) as usize;
        offsets
            .iter()
            .map(|d| {
                let col = ((m + d) * EDGE_SCALE) as usize;
                let i = (row * pw + col) * 4;
                (px[i + 2], px[i + 1], px[i])
            })
            .collect()
    }

    #[test]
    fn a_selected_card_reads_ring_outline_inset_tint_from_outside_in() {
        let tint = (0.78, 0.58, 0.95);
        // Offsets from the card's left edge, in points (negative is outside).
        let at = [-2.5, -0.5, 0.25, CARD_W / 2.0];
        let px = selected_cross_section(tint, &at);
        eprintln!("selected card, R G B at {at:?} pt from the edge: {px:?}");
        let sum = |p: (u8, u8, u8)| p.0 as u32 + p.1 as u32 + p.2 as u32;
        let (ring, outline, inset, centre) = (px[0], px[1], px[2], px[3]);
        // The ring: blue, outside the card.
        let c = |v: u8| v as u32;
        assert!(
            c(ring.2) > c(ring.0) + 60 && c(ring.2) > c(ring.1) + 30,
            "ring {ring:?}"
        );
        // The outline: darker than the white page, not blue.
        assert!(
            sum(outline) < 3 * 255 - 30 && c(outline.2) < c(outline.0) + 40,
            "outline {outline:?}"
        );
        // The inset: lighter than the tint; the centre is the tint.
        assert!(
            sum(inset) > sum(centre) + 30,
            "inset {inset:?} vs centre {centre:?}"
        );
    }
}
