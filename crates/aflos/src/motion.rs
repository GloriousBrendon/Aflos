//! Hyprland-style motion (UI-POLISH §1): curves, per-group timings read
//! from hyprland.conf's `animations {}`, and `shift`, which pops, slides
//! and fades a widget without touching its layout.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{self, Tree};
use iced::advanced::{Clipboard, Shell, Widget, overlay};
use iced::animation::{Animation, Easing};
use iced::{Color, Element, Event, Length, Rectangle, Size, Transformation, Vector, mouse};

/// A CSS-style cubic bezier from (0,0) to (1,1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Curve {
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
}

impl Curve {
    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self { x1, y1, x2, y2 }
    }
    /// Settles softly: panes, slides, fades.
    pub const SMOOTH: Curve = Curve::new(0.25, 1.0, 0.5, 1.0);
    /// Fast start, slight overshoot: Hyprland's stock `myBezier`.
    pub const OVERSHOT: Curve = Curve::new(0.05, 0.9, 0.1, 1.05);
    /// Even in and out: colour fades.
    pub const STANDARD: Curve = Curve::new(0.4, 0.0, 0.2, 1.0);
    /// Hyprland's built-in `default`.
    pub const HYPRLAND: Curve = Curve::new(0.0, 0.75, 0.15, 1.0);
    pub const LINEAR: Curve = Curve::new(0.0, 0.0, 1.0, 1.0);

    /// The curve's height where its x is `t`. x only rises (x1, x2 are
    /// clamped to 0..1), so bisection finds it.
    pub fn ease(&self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        let at = |a: f32, b: f32, u: f32| 3.0 * (1.0 - u) * (1.0 - u) * u * a + 3.0 * (1.0 - u) * u * u * b + u * u * u;
        let (x1, x2) = (self.x1.clamp(0.0, 1.0), self.x2.clamp(0.0, 1.0));
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if at(x1, x2, mid) < t { lo = mid } else { hi = mid }
        }
        at(self.y1, self.y2, (lo + hi) / 2.0)
    }
}

/// One group's timing: on, how long, which curve, and how small a pop-in starts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spec {
    pub on: bool,
    pub ms: u32,
    pub curve: Curve,
    pub popin: f32,
}

impl Spec {
    const fn new(ms: u32, curve: Curve, popin: f32) -> Self {
        Self { on: true, ms, curve, popin }
    }

    /// An animation for this spec, at rest at `from`.
    pub fn anim(&self, from: bool) -> Animation<bool> {
        Animation::new(from).duration(Duration::from_millis(u64::from(self.ms))).easing(Easing::Linear)
    }
}

/// Every group's timing, after hyprland.conf and the Settings switches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    pub windows_in: Spec,
    pub windows_out: Spec,
    pub border: Spec,
    pub fade: Spec,
    pub workspaces: Spec,
    pub layers: Spec,
}

impl Default for Motion {
    /// UI-POLISH §1.4's timings.
    fn default() -> Self {
        Self {
            windows_in: Spec::new(200, Curve::OVERSHOT, 0.92),
            windows_out: Spec::new(140, Curve::SMOOTH, 0.96),
            border: Spec::new(180, Curve::STANDARD, 1.0),
            fade: Spec::new(160, Curve::SMOOTH, 1.0),
            workspaces: Spec::new(260, Curve::SMOOTH, 1.0),
            layers: Spec::new(180, Curve::OVERSHOT, 0.8),
        }
    }
}

/// Hyprland's desktop timings feel slow in a chat app: clamp to this.
const MIN_MS: u32 = 80;
const MAX_MS: u32 = 450;

/// What a hyprland.conf's `animations {}` says, as written.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Conf {
    pub enabled: Option<bool>,
    beziers: HashMap<String, Curve>,
    leaves: HashMap<String, Leaf>,
}

#[derive(Debug, Clone, PartialEq)]
struct Leaf {
    on: bool,
    deciseconds: f32,
    curve: String,
    style: String,
}

impl Conf {
    /// Takes one `animations:…` key; returns false for any other key.
    pub fn read(&mut self, path: &str, value: &str) -> bool {
        let fields: Vec<&str> = value.split(',').map(str::trim).collect();
        match path {
            "animations:enabled" => self.enabled = Some(matches!(value, "1" | "true" | "yes" | "on")),
            "animations:bezier" => {
                let n: Vec<f32> = fields.iter().skip(1).filter_map(|v| v.parse().ok()).collect();
                if let ([name, ..], [x1, y1, x2, y2]) = (fields.as_slice(), n.as_slice()) {
                    self.beziers.insert((*name).to_string(), Curve::new(*x1, *y1, *x2, *y2));
                }
            }
            "animations:animation" => {
                if let [leaf, on, rest @ ..] = fields.as_slice() {
                    let on = matches!(*on, "1" | "true" | "yes" | "on");
                    let get = |i: usize| rest.get(i).map(|s| s.to_string()).unwrap_or_default();
                    let deciseconds = get(0).parse().unwrap_or(0.0);
                    self.leaves.insert((*leaf).to_string(), Leaf { on, deciseconds, curve: get(1), style: get(2) });
                }
            }
            _ => return false,
        }
        true
    }

    /// The first leaf set along `chain` (Hyprland's inheritance:
    /// `windowsIn` → `windows` → `global`), as a spec.
    fn spec(&self, chain: &[&str], fallback: Spec) -> Option<Spec> {
        let leaf = chain.iter().find_map(|name| self.leaves.get(*name))?;
        let curve = match self.beziers.get(&leaf.curve) {
            Some(curve) => *curve,
            None if leaf.curve == "linear" => Curve::LINEAR,
            None => Curve::HYPRLAND,
        };
        let popin = leaf
            .style
            .strip_prefix("popin")
            .and_then(|p| p.trim().trim_end_matches('%').parse::<f32>().ok())
            .map_or(fallback.popin, |p| p / 100.0);
        let ms = ((leaf.deciseconds * 100.0) as u32).clamp(MIN_MS, MAX_MS);
        Some(Spec { on: leaf.on, ms, curve, popin })
    }
}

/// The Settings switches that shape motion (`theme::Extras`'s fields).
#[derive(Debug, Clone, Copy)]
pub struct Switches {
    pub on: bool,
    pub speed: u8,
    pub follow: bool,
    pub windows: bool,
    pub workspaces: bool,
    pub border: bool,
    pub fade: bool,
}

impl Motion {
    /// The timings to use: hyprland.conf's when followed and present, else
    /// the defaults; then the switches and speed. `enabled = 0` there turns
    /// it all off while it's followed.
    pub fn resolve(conf: Option<&Conf>, s: Switches) -> Self {
        let conf = conf.filter(|_| s.follow);
        let master = s.on && conf.is_none_or(|c| c.enabled != Some(false));
        let d = Motion::default();
        let pick = |chain: &[&str], fallback: Spec, group: bool| {
            let mut spec = conf.and_then(|c| c.spec(chain, fallback)).unwrap_or(fallback);
            spec.on &= master && group;
            spec.ms = spec.ms * u32::from(s.speed.clamp(25, 200)) / 100;
            spec
        };
        Self {
            windows_in: pick(&["windowsIn", "windows", "global"], d.windows_in, s.windows),
            windows_out: pick(&["windowsOut", "windows", "global"], d.windows_out, s.windows),
            border: pick(&["border", "global"], d.border, s.border),
            fade: pick(&["fadeIn", "fade", "global"], d.fade, s.fade),
            workspaces: pick(&["workspaces", "global"], d.workspaces, s.workspaces),
            layers: pick(&["layers", "global"], d.layers, true),
        }
    }
}

thread_local! {
    /// The timings and time this frame draws at, set by `view`.
    static CLOCK: std::cell::Cell<Option<(Motion, Instant)>> = const { std::cell::Cell::new(None) };
}

/// Publishes this frame's timings and time to the view code under it.
/// ponytail: a thread-local, as views build on one thread; pass it down if that changes.
pub fn set_clock(motion: Motion, now: Instant) {
    CLOCK.set(Some((motion, now)));
}

/// The timings and time this frame draws at; everything at rest before `set_clock`.
pub fn clock() -> (Motion, Instant) {
    let off = Switches { on: false, speed: 100, follow: false, windows: false, workspaces: false, border: false, fade: false };
    CLOCK.get().unwrap_or_else(|| (Motion::resolve(None, off), Instant::now()))
}

/// 0..1 through `spec`'s curve for something that started at `at`; 1 when the group is off.
pub fn since(at: Instant, spec: &Spec, now: Instant) -> f32 {
    if !spec.on || spec.ms == 0 {
        return 1.0;
    }
    let t = now.saturating_duration_since(at).as_secs_f32() * 1000.0 / spec.ms as f32;
    if t >= 1.0 { 1.0 } else { spec.curve.ease(t) }
}

/// A pulse from 0.35 to 1 and back every `PULSE` (typing dots and the like),
/// or 1 when small animations are off.
pub fn pulse(spec: &Spec, now: Instant) -> f32 {
    static EPOCH: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
    if !spec.on {
        return 1.0;
    }
    let phase = now.saturating_duration_since(*EPOCH).as_secs_f32() / PULSE.as_secs_f32();
    0.675 + 0.325 * (phase * std::f32::consts::TAU).cos()
}

/// One typing-dots pulse.
pub const PULSE: Duration = Duration::from_millis(1200);

/// 0..1 for `anim` through `spec`'s curve: at its end state at once when
/// the group is off. Closing runs the curve backwards.
pub fn progress(anim: &Animation<bool>, spec: &Spec, now: Instant) -> f32 {
    let open = anim.value();
    if !spec.on || !anim.is_animating(now) {
        return if open { 1.0 } else { 0.0 };
    }
    let t: f32 = anim.interpolate(0.0, 1.0, now);
    if open { spec.curve.ease(t) } else { 1.0 - spec.curve.ease(1.0 - t) }
}

/// Draws `content` scaled about its centre and offset, then covers it with
/// `veil` at alpha `1 - opacity`: a fade on an opaque surface. Layout and
/// hit-testing stay the content's own (unscaled): fine for the 100-250 ms
/// an animation runs. At rest it's the content itself.
pub fn shift<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    scale: f32,
    offset: Vector,
    opacity: f32,
    veil: Color,
    radius: f32,
) -> Element<'a, Message> {
    let content = content.into();
    if scale == 1.0 && offset == Vector::ZERO && opacity >= 1.0 {
        return content;
    }
    Element::new(Shift { content, scale, offset, opacity, veil, radius })
}

struct Shift<'a, Message> {
    content: Element<'a, Message>,
    scale: f32,
    offset: Vector,
    opacity: f32,
    veil: Color,
    radius: f32,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Shift<'_, Message> {
    fn tag(&self) -> widget::tree::Tag {
        self.content.as_widget().tag()
    }
    fn state(&self) -> widget::tree::State {
        self.content.as_widget().state()
    }
    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }
    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let b = layout.bounds();
        let (cx, cy) = (b.x + b.width / 2.0, b.y + b.height / 2.0);
        let moved = Transformation::translate(cx + self.offset.x, cy + self.offset.y)
            * Transformation::scale(self.scale)
            * Transformation::translate(-cx, -cy);
        renderer.with_layer(*viewport, |r| {
            r.with_transformation(moved, |r| {
                self.content.as_widget().draw(tree, r, theme, style, layout, cursor, viewport);
                if self.opacity < 1.0 {
                    let veil = Color { a: self.veil.a * (1.0 - self.opacity.max(0.0)), ..self.veil };
                    r.fill_quad(
                        renderer::Quad { bounds: b, border: iced::border::rounded(self.radius), ..renderer::Quad::default() },
                        veil,
                    );
                }
            });
        });
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(tree, layout, cursor, viewport, renderer)
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &iced::Renderer, operation: &mut dyn widget::Operation) {
        self.content.as_widget_mut().operate(tree, layout, renderer, operation);
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(tree, layout, renderer, viewport, translation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_ease_end_to_end() {
        for curve in [Curve::SMOOTH, Curve::OVERSHOT, Curve::STANDARD, Curve::HYPRLAND, Curve::LINEAR] {
            assert!(curve.ease(0.0).abs() < 1e-3 && (curve.ease(1.0) - 1.0).abs() < 1e-3, "{curve:?}");
        }
        assert!((Curve::LINEAR.ease(0.3) - 0.3).abs() < 1e-3);
        // ease-in-out is symmetric about the middle.
        let css = Curve::new(0.42, 0.0, 0.58, 1.0);
        assert!((css.ease(0.5) - 0.5).abs() < 1e-3 && css.ease(0.25) < 0.25);
    }

    #[test]
    fn since_and_pulse_rest_when_off() {
        let mut spec = Motion::default().fade;
        let now = Instant::now();
        assert!(since(now, &spec, now) < 0.01, "just started");
        assert_eq!(since(now, &spec, now + Duration::from_secs(1)), 1.0, "done");
        let p = pulse(&spec, now);
        assert!((0.35..=1.0).contains(&p));
        spec.on = false;
        assert_eq!(since(now, &spec, now), 1.0);
        assert_eq!(pulse(&spec, now), 1.0);
    }
}
