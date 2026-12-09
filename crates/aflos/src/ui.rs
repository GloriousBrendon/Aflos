//! Styled building blocks for the tiled shell. Colors come from the
//! [`Palette`], sizes from the [`Layout`]; nothing here hardcodes either.

use std::sync::LazyLock;

use iced::font::Weight;
use iced::widget::{Space, Text, button, column, container, row, stack, svg, text, text_editor, text_input, tooltip};
use iced::{Alignment, Color, Element, Font, Length, border};

use crate::Message;
use crate::theme::{Layout, Palette, alpha, mix};

/// The type scale. Mono never goes below `T_XS`.
pub const T_XS: f32 = 10.0;
pub const T_SM: f32 = 11.0;
pub const T_MD: f32 = 12.0;
/// Controls, labels and secondary lines.
pub const T_UI: f32 = 13.0;
pub const T_BODY: f32 = 14.0;
pub const T_LG: f32 = 15.0;
pub const T_XL: f32 = 18.0;
pub const T_2XL: f32 = 22.0;

/// Icon sizes: inline with text, and inside an icon button.
pub const ICON_SM: f32 = 14.0;
pub const ICON_MD: f32 = 17.0;
/// The box an icon button centres its icon in.
const ICON_BOX: f32 = 20.0;
/// A 1 px line.
pub const HAIRLINE: f32 = 1.0;
/// The presence dot on an avatar, and its ring.
const DOT: f32 = 10.0;
const DOT_RING: f32 = 2.0;
/// The on/off switch: track and knob.
const SWITCH_W: f32 = 38.0;
const SWITCH_H: f32 = 22.0;
const KNOB: f32 = 16.0;
/// The inset of a segmented strip around its choices.
const STRIP_PAD: f32 = 3.0;
/// How wide a tooltip may grow.
pub const TIP_W: f32 = 280.0;
/// A radius past half any control's height: draws a pill.
pub const PILL: f32 = 999.0;
/// Disabled controls draw at this opacity.
const DISABLED: f32 = 0.4;

/// The desktop's fonts on Linux (fontconfig's `sans-serif` and `monospace`), else the bundled ones.
pub static SANS: LazyLock<Font> = LazyLock::new(|| desktop_font("sans-serif").unwrap_or(Font::with_name("IBM Plex Sans")));
pub static MONO: LazyLock<Font> = LazyLock::new(|| desktop_font("monospace").unwrap_or(Font::with_name("JetBrains Mono")));

/// fontconfig's pick for `generic`, unless `font_from_system = false`.
// ponytail: read once at startup; a font change shows after restarting Aflos.
fn desktop_font(generic: &str) -> Option<Font> {
    if !cfg!(target_os = "linux") || crate::theme::load_config(&crate::config_path()).font_from_system == Some(false) {
        return None;
    }
    let out = std::process::Command::new("fc-match").args(["-f", "%{family[0]}", generic]).output().ok()?;
    let family = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (!family.is_empty()).then(|| Font::with_name(family.leak()))
}

/// The bundled fonts, registered at startup so Linux and Windows look the same.
pub const FONTS: [&[u8]; 5] = [
    include_bytes!("../fonts/IBMPlexSans-Regular.ttf"),
    include_bytes!("../fonts/IBMPlexSans-Medium.ttf"),
    include_bytes!("../fonts/IBMPlexSans-SemiBold.ttf"),
    include_bytes!("../fonts/JetBrainsMono-Regular.ttf"),
    include_bytes!("../fonts/JetBrainsMono-Bold.ttf"),
];

/// The bundled icons: Lucide (ISC) for UI, Simple Icons (CC0) for networks.
#[derive(Debug, Clone, Copy)]
pub enum Icon {
    Mic,
    MicOff,
    Headphones,
    HeadphoneOff,
    Phone,
    PhoneOff,
    Settings,
    Users,
    Paperclip,
    Send,
    Home,
    Plus,
    Hash,
    At,
    Voice,
    Close,
    Search,
    UserPlus,
    Matrix,
    Discord,
    Video,
    VideoOff,
    ScreenShare,
    ScreenShareOff,
    ChevronDown,
    ChevronRight,
    Pin,
    Thread,
    Smile,
    Reply,
    Copy,
    Pencil,
    Trash,
    Forward,
    Check,
    CheckCheck,
    Play,
    Info,
    Alert,
}

impl Icon {
    fn bytes(self) -> &'static [u8] {
        match self {
            Icon::Mic => include_bytes!("../icons/mic.svg"),
            Icon::MicOff => include_bytes!("../icons/mic-off.svg"),
            Icon::Headphones => include_bytes!("../icons/headphones.svg"),
            Icon::HeadphoneOff => include_bytes!("../icons/headphone-off.svg"),
            Icon::Phone => include_bytes!("../icons/phone.svg"),
            Icon::PhoneOff => include_bytes!("../icons/phone-off.svg"),
            Icon::Settings => include_bytes!("../icons/settings.svg"),
            Icon::Users => include_bytes!("../icons/users.svg"),
            Icon::Paperclip => include_bytes!("../icons/paperclip.svg"),
            Icon::Send => include_bytes!("../icons/send-horizontal.svg"),
            Icon::Home => include_bytes!("../icons/house.svg"),
            Icon::Plus => include_bytes!("../icons/plus.svg"),
            Icon::Hash => include_bytes!("../icons/hash.svg"),
            Icon::At => include_bytes!("../icons/at-sign.svg"),
            Icon::Voice => include_bytes!("../icons/volume-2.svg"),
            Icon::Video => include_bytes!("../icons/video.svg"),
            Icon::VideoOff => include_bytes!("../icons/video-off.svg"),
            Icon::ScreenShare => include_bytes!("../icons/screen-share.svg"),
            Icon::ScreenShareOff => include_bytes!("../icons/screen-share-off.svg"),
            Icon::Close => include_bytes!("../icons/x.svg"),
            Icon::Search => include_bytes!("../icons/search.svg"),
            Icon::UserPlus => include_bytes!("../icons/user-plus.svg"),
            Icon::Matrix => include_bytes!("../icons/brand-matrix.svg"),
            Icon::Discord => include_bytes!("../icons/brand-discord.svg"),
            Icon::ChevronDown => include_bytes!("../icons/chevron-down.svg"),
            Icon::ChevronRight => include_bytes!("../icons/chevron-right.svg"),
            Icon::Pin => include_bytes!("../icons/pin.svg"),
            Icon::Thread => include_bytes!("../icons/messages-square.svg"),
            Icon::Smile => include_bytes!("../icons/smile.svg"),
            Icon::Reply => include_bytes!("../icons/reply.svg"),
            Icon::Copy => include_bytes!("../icons/copy.svg"),
            Icon::Pencil => include_bytes!("../icons/pencil.svg"),
            Icon::Trash => include_bytes!("../icons/trash-2.svg"),
            Icon::Forward => include_bytes!("../icons/forward.svg"),
            Icon::Check => include_bytes!("../icons/check.svg"),
            Icon::CheckCheck => include_bytes!("../icons/check-check.svg"),
            Icon::Play => include_bytes!("../icons/play.svg"),
            Icon::Info => include_bytes!("../icons/info.svg"),
            Icon::Alert => include_bytes!("../icons/triangle-alert.svg"),
        }
    }
}

/// The Aflos logo, dark version (rose and grey-blue, made for the dark UI):
/// the jack mark alone, or `stacked` with the wordmark under it.
pub fn logo<'a>(stacked: bool, height: f32) -> Element<'a, Message> {
    let (bytes, w, h): (&'static [u8], f32, f32) = if stacked {
        (include_bytes!("../assets/aflos-stacked.svg"), 686.0, 348.0)
    } else {
        (include_bytes!("../assets/aflos-mark.svg"), 408.0, 264.0)
    };
    svg(svg::Handle::from_memory(bytes)).width(height * w / h).height(height).into()
}

/// An icon at `size` px, tinted `color`.
pub fn icon<'a>(which: Icon, size: f32, color: Color) -> Element<'a, Message> {
    svg(svg::Handle::from_memory(which.bytes()))
        .width(size)
        .height(size)
        .style(move |_, _| svg::Style { color: Some(color) })
        .into()
}

/// An icon before a label, both in `color`.
pub fn icon_text<'a>(which: Icon, label: impl text::IntoFragment<'a>, size: f32, color: Color) -> Element<'a, Message> {
    row![icon(which, size, color), text(label).size(size).color(color)].spacing(size / 3.0).align_y(Alignment::Center).into()
}

/// The chevron of something that folds open.
pub fn chevron(open: bool) -> Icon {
    if open { Icon::ChevronDown } else { Icon::ChevronRight }
}

pub fn weight(font: Font, weight: Weight) -> Font {
    Font { weight, ..font }
}

/// Sans text in a given weight.
pub fn sans<'a>(content: impl text::IntoFragment<'a>, size: f32, w: Weight, color: Color) -> Text<'a> {
    text(content).font(weight(*SANS, w)).size(size).color(color)
}

pub fn mono<'a>(content: impl text::IntoFragment<'a>, size: f32, color: Color) -> Text<'a> {
    text(content).font(*MONO).size(size).color(color)
}

pub fn mono_bold<'a>(content: impl text::IntoFragment<'a>, size: f32, color: Color) -> Text<'a> {
    text(content).font(weight(*MONO, Weight::Bold)).size(size).color(color)
}

/// A section label: mono 11, uppercase, muted.
pub fn section<'a>(label: &str, p: &Palette) -> Element<'a, Message> {
    container(mono(label.to_uppercase(), T_SM, p.text_muted()))
        .padding([6, 8])
        .into()
}

/// One tiled pane: `surface` fill, `border_size` border (accent when
/// focused, like Hyprland's active border), `rounding` corners.
pub fn pane<'a>(
    content: impl Into<Element<'a, Message>>,
    focus: f32,
    p: &Palette,
    l: &Layout,
    translucent: bool,
) -> container::Container<'a, Message> {
    // 92% lets Hyprland's blur (and the rain) show through.
    let fill = if translucent { alpha(p.surface(), 0.92) } else { p.surface() };
    // 0..1: fades to the accent as focus arrives.
    let edge = mix(p.border(), p.accent(), focus);
    let (width, radius) = (l.border_size, l.rounding);
    container(content)
        .padding(l.border_size)
        .clip(true)
        .style(move |_| container::Style {
            background: Some(fill.into()),
            border: border::rounded(radius).color(edge).width(width),
            ..container::Style::default()
        })
}

/// A 1 px separator.
pub fn hline<'a>(p: &Palette) -> Element<'a, Message> {
    let color = p.border();
    container(Space::new())
        .width(Length::Fill)
        .height(HAIRLINE)
        .style(move |_| container::Style {
            background: Some(color.into()),
            ..container::Style::default()
        })
        .into()
}

/// A filled block (a status dot, an accent bar).
pub fn swatch<'a>(color: Color, width: f32, height: f32, radius: f32) -> Element<'a, Message> {
    container(Space::new())
        .width(width)
        .height(height)
        .style(move |_| container::Style {
            background: Some(color.into()),
            border: border::rounded(radius),
            ..container::Style::default()
        })
        .into()
}

/// A small mono tag with a tinted outline, e.g. a network tag (`mx`, `dc`).
pub fn tag<'a>(label: impl text::IntoFragment<'a>, color: Color, p: &Palette, l: &Layout) -> Element<'a, Message> {
    let (outline, radius) = (mix(color, p.surface(), 0.6), l.chip_radius());
    container(mono(label, T_XS, color))
        .padding([1, 4])
        .style(move |_| container::Style {
            border: border::rounded(radius).color(outline).width(HAIRLINE),
            ..container::Style::default()
        })
        .into()
}

/// A filled chip: `surface_alt` with bright mono text (counts, key numbers).
pub fn chip<'a>(label: impl text::IntoFragment<'a>, p: &Palette, l: &Layout) -> Element<'a, Message> {
    let (fill, radius) = (p.surface_alt(), l.chip_radius());
    container(mono(label, T_SM, p.text_bright()))
        .padding([1, 6])
        .style(move |_| container::Style {
            background: Some(fill.into()),
            border: border::rounded(radius),
            ..container::Style::default()
        })
        .into()
}

/// An outlined chip (connection status, keybind hints).
pub fn outline_chip<'a>(content: impl Into<Element<'a, Message>>, p: &Palette, l: &Layout) -> Element<'a, Message> {
    let (edge, radius) = (p.border_ctrl(), l.chip_radius());
    container(content)
        .padding([4, 8])
        .style(move |_| container::Style {
            border: border::rounded(radius).color(edge).width(HAIRLINE),
            ..container::Style::default()
        })
        .into()
}

/// A borderless icon button. `active` = toggled on (muted, deafened...),
/// drawn in `danger` on a dark red fill.
pub fn icon_button<'a>(
    which: Icon,
    msg: Option<Message>,
    active: bool,
    p: &Palette,
    l: &Layout,
) -> button::Button<'a, Message> {
    let color = if active { p.danger() } else { p.text() };
    // The svg can't see the button's status, so a disabled icon dims here.
    let color = if msg.is_some() { color } else { alpha(color, DISABLED) };
    let active_fill = mix(p.danger(), p.panel_dim(), 0.82);
    let (hover, pressed) = (p.hover(), p.pressed());
    let (active_hover, active_pressed) = (mix(active_fill, p.danger(), 0.1), mix(active_fill, p.danger(), 0.2));
    let radius = l.control_radius();
    button(
        container(icon(which, ICON_MD, color))
            .center_x(Length::Fixed(ICON_BOX))
            .center_y(Length::Fixed(ICON_BOX)),
    )
    .on_press_maybe(msg)
    .padding(6)
    .style(move |_, status| button::Style {
        background: match (active, status) {
            (true, button::Status::Pressed) => Some(active_pressed.into()),
            (true, button::Status::Hovered) => Some(active_hover.into()),
            (true, _) => Some(active_fill.into()),
            (false, button::Status::Pressed) => Some(pressed.into()),
            (false, button::Status::Hovered) => Some(hover.into()),
            (false, _) => None,
        },
        text_color: color,
        border: border::rounded(radius),
        ..button::Style::default()
    })
}

/// Accent-filled primary button.
pub fn primary_button<'a>(
    content: impl Into<Element<'a, Message>>,
    msg: Option<Message>,
    p: &Palette,
    l: &Layout,
) -> button::Button<'a, Message> {
    let (fill, fg) = (p.accent(), p.accent_text());
    let (hover, pressed) = (mix(fill, Color::WHITE, 0.12), mix(fill, Color::BLACK, 0.1));
    let radius = l.control_radius();
    button(content)
        .on_press_maybe(msg)
        .padding([6, 10])
        .style(move |_, status| button::Style {
            background: Some(
                match status {
                    button::Status::Hovered => hover,
                    button::Status::Pressed => pressed,
                    button::Status::Disabled => alpha(fill, 0.5),
                    button::Status::Active => fill,
                }
                .into(),
            ),
            text_color: fg,
            border: border::rounded(radius),
            ..button::Style::default()
        })
}

/// An outlined danger button (remove, sign out): `danger` text and edge,
/// a faint red fill on hover.
pub fn danger_button<'a>(
    content: impl Into<Element<'a, Message>>,
    msg: Option<Message>,
    p: &Palette,
    l: &Layout,
) -> button::Button<'a, Message> {
    let danger = p.danger();
    let radius = l.control_radius();
    button(content)
        .on_press_maybe(msg)
        .padding([8, 12])
        .style(move |_, status| button::Style {
            background: match status {
                button::Status::Hovered => Some(alpha(danger, 0.12).into()),
                button::Status::Pressed => Some(alpha(danger, 0.22).into()),
                _ => None,
            },
            text_color: if status == button::Status::Disabled { alpha(danger, 0.5) } else { danger },
            border: border::rounded(radius).color(danger).width(HAIRLINE),
            ..button::Style::default()
        })
}

/// A row button: transparent, `surface_alt` when selected or hovered.
pub fn row_button<'a>(
    content: impl Into<Element<'a, Message>>,
    msg: Message,
    selected: bool,
    p: &Palette,
    l: &Layout,
) -> button::Button<'a, Message> {
    let (fill, hover, pressed, fg) = (p.surface_alt(), p.hover(), p.pressed(), p.text());
    let radius = l.control_radius();
    button(content)
        .on_press(msg)
        .width(Length::Fill)
        .padding([6, 8])
        .style(move |_, status| button::Style {
            background: match status {
                button::Status::Pressed => Some(pressed.into()),
                _ if selected => Some(fill.into()),
                button::Status::Hovered => Some(hover.into()),
                _ => None,
            },
            text_color: fg,
            border: border::rounded(radius),
            ..button::Style::default()
        })
}

/// How long the pointer rests before a tooltip shows, and its gap.
const TIP_DELAY: std::time::Duration = std::time::Duration::from_millis(450);
const TIP_GAP: f32 = 6.0;

/// A styled tooltip on `content`, after a short rest. Rail: Right.
/// Composer, hover bar, call bar, user panel: Top. Headers, top bar: Bottom.
pub fn tip<'a>(content: impl Into<Element<'a, Message>>, label: impl text::IntoFragment<'a>, side: tooltip::Position, p: &Palette, l: &Layout) -> Element<'a, Message> {
    tip_body(content, sans(label, T_MD, Weight::Normal, p.text_bright()).into(), side, p, l)
}

/// [`tip`] with a keybind after the label: "Mute · Ctrl+Shift+M".
pub fn tip_key<'a>(
    content: impl Into<Element<'a, Message>>,
    label: impl text::IntoFragment<'a>,
    key: impl text::IntoFragment<'a>,
    side: tooltip::Position,
    p: &Palette,
    l: &Layout,
) -> Element<'a, Message> {
    let body = row![sans(label, T_MD, Weight::Normal, p.text_bright()), mono(key, T_SM, p.text_muted())].spacing(6).align_y(Alignment::Center);
    tip_body(content, body.into(), side, p, l)
}

fn tip_body<'a>(content: impl Into<Element<'a, Message>>, body: Element<'a, Message>, side: tooltip::Position, p: &Palette, l: &Layout) -> Element<'a, Message> {
    let (fill, edge, shade, radius) = (p.panel_dim(), p.border_ctrl(), alpha(p.background(), 0.4), l.chip_radius());
    let body = container(body).padding([4, 8]).max_width(TIP_W).style(move |_| container::Style {
        background: Some(fill.into()),
        border: border::rounded(radius).color(edge).width(HAIRLINE),
        shadow: iced::Shadow { color: shade, offset: iced::Vector::new(0.0, 2.0), blur_radius: 8.0 },
        ..container::Style::default()
    });
    tooltip(content, body, side).gap(TIP_GAP).padding(0).delay(TIP_DELAY).snap_within_viewport(true).into()
}

/// An [`icon_button`] with a [`tip`] naming it.
pub fn icon_button_tip<'a>(
    which: Icon,
    msg: Option<Message>,
    active: bool,
    label: impl text::IntoFragment<'a>,
    side: tooltip::Position,
    p: &Palette,
    l: &Layout,
) -> Element<'a, Message> {
    tip(icon_button(which, msg, active, p, l), label, side, p, l)
}

/// Wraps a control that can't work yet with a tooltip saying why.
pub fn not_yet<'a>(content: impl Into<Element<'a, Message>>, why: &'a str, p: &Palette, l: &Layout) -> Element<'a, Message> {
    tip(content, why, tooltip::Position::Bottom, p, l)
}

/// A round initials avatar; `fill` is the network color (or accent for you).
/// `status` adds a presence dot at the bottom-right, ringed in `ring`.
pub fn avatar<'a>(
    name: &str,
    picture: Option<&iced::widget::image::Handle>,
    size: f32,
    fill: Color,
    p: &Palette,
    status: Option<(Color, Color)>,
) -> Element<'a, Message> {
    let initial = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".to_string());
    let fg = p.background();
    let disc: Element<'a, Message> = match picture {
        Some(handle) => iced::widget::image(handle.clone())
            .width(size)
            .height(size)
            .border_radius(size / 2.0)
            .content_fit(iced::ContentFit::Cover)
            .into(),
        None => container(mono_bold(initial, size * 0.4, fg))
            .center_x(Length::Fixed(size))
            .center_y(Length::Fixed(size))
            .style(move |_| container::Style {
                background: Some(fill.into()),
                border: border::rounded(size / 2.0),
                ..container::Style::default()
            })
            .into(),
    };
    let Some((dot, ring)) = status else {
        return disc;
    };
    let dot = container(Space::new()).width(DOT).height(DOT).style(move |_| container::Style {
        background: Some(dot.into()),
        border: border::rounded(DOT / 2.0).color(ring).width(DOT_RING),
        ..container::Style::default()
    });
    stack![
        disc,
        container(dot)
            .width(size)
            .height(size)
            .align_x(Alignment::End)
            .align_y(Alignment::End),
    ]
    .into()
}

/// The on/off switch's track and knob; dimmed when it can't be changed.
// ponytail: the knob jumps rather than slides (UI-POLISH §1.8 allows it); give each
// switch an Animation<bool> keyed by its setting if a slide is wanted.
fn switch<'a>(on: bool, enabled: bool, p: &Palette) -> Element<'a, Message> {
    let (track, knob) = if on { (p.accent(), p.accent_text()) } else { (p.border_ctrl(), p.text_muted()) };
    let dim = |c: Color| if enabled { c } else { alpha(c, 0.5) };
    let (track, knob) = (dim(track), dim(knob));
    container(swatch(knob, KNOB, KNOB, KNOB / 2.0))
        .width(SWITCH_W)
        .height(SWITCH_H)
        .padding((SWITCH_H - KNOB) / 2.0)
        .align_x(if on { Alignment::End } else { Alignment::Start })
        .style(move |_| container::Style {
            background: Some(track.into()),
            border: border::rounded(SWITCH_H / 2.0),
            ..container::Style::default()
        })
        .into()
}

/// A settings line with an on/off switch: `title`, an optional `sub` line,
/// a rule under it. `msg: None` draws it dimmed and inert.
pub fn switch_row<'a>(
    title: impl text::IntoFragment<'a>,
    sub: impl text::IntoFragment<'a>,
    on: bool,
    msg: Option<Message>,
    p: &Palette,
) -> Element<'a, Message> {
    let (enabled, sub) = (msg.is_some(), sub.into_fragment());
    let dim = |c: Color| if enabled { c } else { alpha(c, 0.5) };
    let mut label = column![sans(title, T_BODY, Weight::Normal, dim(p.text_bright()))].width(Length::Fill);
    if !sub.is_empty() {
        label = label.push(text(sub).size(T_MD).color(dim(p.text_muted())));
    }
    column![
        button(row![label, switch(on, enabled, p)].align_y(Alignment::Center))
            .on_press_maybe(msg)
            .padding([10, 0])
            .style(|_, _| button::Style::default()),
        hline(p),
    ]
    .into()
}

/// A small switch with its label, for a row of other controls.
pub fn toggle<'a>(label: impl text::IntoFragment<'a>, on: bool, msg: Option<Message>, p: &Palette, l: &Layout) -> Element<'a, Message> {
    let enabled = msg.is_some();
    let fg = if enabled { p.text() } else { alpha(p.text(), 0.5) };
    button(row![switch(on, enabled, p), text(label).size(T_MD).color(fg)].spacing(l.pad()).align_y(Alignment::Center))
        .on_press_maybe(msg)
        .padding([4, 0])
        .style(|_, _| button::Style::default())
        .into()
}

/// One choice among a few, in a bordered strip: `(label, selected, msg)`.
pub fn segmented<'a>(items: impl IntoIterator<Item = (&'a str, bool, Message)>, p: &Palette, l: &Layout) -> Element<'a, Message> {
    let radius = l.control_radius();
    let (fill, ctrl, hover, pressed) = (p.background(), p.border_ctrl(), p.hover(), p.pressed());
    let mut strip = row![].spacing(2);
    for (label, on, msg) in items {
        let (bg, fg) = if on { (p.surface_alt(), p.text_bright()) } else { (Color::TRANSPARENT, p.text_muted()) };
        strip = strip.push(button(mono(label, T_MD, fg)).on_press(msg).padding([6, 14]).style(move |_, status| button::Style {
            background: Some(
                match status {
                    button::Status::Pressed => pressed,
                    button::Status::Hovered if !on => hover,
                    _ => bg,
                }
                .into(),
            ),
            border: border::rounded(radius),
            ..button::Style::default()
        }));
    }
    container(strip)
        .padding(STRIP_PAD)
        .style(move |_| container::Style {
            background: Some(fill.into()),
            border: border::rounded(radius + STRIP_PAD).color(ctrl).width(HAIRLINE),
            ..container::Style::default()
        })
        .into()
}

/// A settings line: `title` and an optional `sub` on the left, `control` on
/// the right, a rule under it. Every settings page lines up on the same split.
pub fn setting_line<'a>(title: &'a str, sub: impl text::IntoFragment<'a>, control: impl Into<Element<'a, Message>>, p: &Palette) -> Element<'a, Message> {
    let sub = sub.into_fragment();
    let mut label = column![sans(title, T_BODY, Weight::Normal, p.text_bright())].width(Length::FillPortion(2));
    if !sub.is_empty() {
        label = label.push(text(sub).size(T_MD).color(p.text_muted()));
    }
    column![
        row![label, container(control).width(Length::FillPortion(3))]
            .spacing(12)
            .align_y(Alignment::Center)
            .padding([10, 0]),
        hline(p),
    ]
    .into()
}

/// A text field: `border_ctrl` edge, accent when focused.
pub fn input_style(p: &Palette, l: &Layout) -> impl Fn(&iced::Theme, text_input::Status) -> text_input::Style + use<> {
    let (fill, edge, hover, accent) = (p.background(), p.border_ctrl(), p.text_muted(), p.accent());
    let (muted, value, selection, radius) = (p.text_muted(), p.text_bright(), alpha(p.accent(), 0.35), l.control_radius());
    move |_, status| {
        let color = match status {
            text_input::Status::Focused { .. } => accent,
            text_input::Status::Hovered => hover,
            _ => edge,
        };
        text_input::Style {
            background: fill.into(),
            border: border::rounded(radius).color(color).width(HAIRLINE),
            icon: muted,
            placeholder: muted,
            value: if status == text_input::Status::Disabled { muted } else { value },
            selection,
        }
    }
}

/// A text field inside a bordered field row (the composer, Add friend):
/// no edge of its own until it's focused.
pub fn bare_input_style(p: &Palette, l: &Layout) -> impl Fn(&iced::Theme, text_input::Status) -> text_input::Style + use<> {
    let base = input_style(p, l);
    move |theme, status| {
        let style = base(theme, status);
        let focused = matches!(status, text_input::Status::Focused { .. });
        text_input::Style {
            background: Color::TRANSPARENT.into(),
            border: if focused { style.border } else { border::Border::default() },
            ..style
        }
    }
}

/// [`input_style`] for a multi-line editor.
pub fn editor_style(p: &Palette, l: &Layout) -> impl Fn(&iced::Theme, text_editor::Status) -> text_editor::Style + use<> {
    as_editor(input_style(p, l))
}

/// [`bare_input_style`] for a multi-line editor.
pub fn bare_editor_style(p: &Palette, l: &Layout) -> impl Fn(&iced::Theme, text_editor::Status) -> text_editor::Style + use<> {
    as_editor(bare_input_style(p, l))
}

/// A text field style, worn by an editor.
fn as_editor(
    field: impl Fn(&iced::Theme, text_input::Status) -> text_input::Style,
) -> impl Fn(&iced::Theme, text_editor::Status) -> text_editor::Style {
    move |theme, status| {
        let status = match status {
            text_editor::Status::Active => text_input::Status::Active,
            text_editor::Status::Hovered => text_input::Status::Hovered,
            text_editor::Status::Focused { is_hovered } => text_input::Status::Focused { is_hovered },
            text_editor::Status::Disabled => text_input::Status::Disabled,
        };
        let style = field(theme, status);
        text_editor::Style { background: style.background, border: style.border, placeholder: style.placeholder, value: style.value, selection: style.selection }
    }
}

/// How dark a dialog's scrim is, and the lightbox's.
pub const SCRIM: f32 = 0.6;
pub const SCRIM_MEDIA: f32 = 0.92;
/// How far a palette sits from the top of the window.
const PALETTE_TOP: f32 = 96.0;
/// The tallest a dialog grows before it scrolls.
const MODAL_MAX_H: f32 = 720.0;

thread_local! {
    /// The session dialog's pop-in while `popping` builds it: (progress, start scale).
    static POP: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((1.0, 1.0)) };
}

/// Builds `view` with any [`modal`] in it popping in at `t` (0..1) from
/// `popin` scale. ponytail: a thread-local, as views build on one thread;
/// pass it to `modal` if that changes.
pub fn popping<T>(t: f32, popin: f32, view: impl FnOnce() -> T) -> T {
    POP.set((t, popin));
    let built = view();
    POP.set((1.0, 1.0));
    built
}

/// Where a [`modal`] sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// A dialog, in the middle.
    Center,
    /// A palette or picker, near the top.
    Top,
    /// Media: no card, a darker scrim, as big as it fits.
    Full,
}

/// A dialog over a scrim. Nothing behind it gets a click, hover or the
/// wheel. `close` is a centred dialog's ✕ (and a scrim click, if
/// `scrim_closes`: off for dialogs holding typed input, so a stray click
/// doesn't lose it).
pub fn modal<'a>(
    content: impl Into<Element<'a, Message>>,
    width: f32,
    place: Place,
    close: Option<Message>,
    scrim_closes: bool,
    p: &Palette,
    l: &Layout,
) -> Element<'a, Message> {
    use iced::widget::{mouse_area, opaque};
    let (t, popin) = POP.get();
    let scale = popin + (1.0 - popin) * t;
    let scrim = alpha(p.background(), t * if place == Place::Full { SCRIM_MEDIA } else { SCRIM });
    let dismiss = close.clone().filter(|_| scrim_closes);
    let mut backdrop = mouse_area(container(Space::new()).width(Length::Fill).height(Length::Fill).style(move |_| container::Style {
        background: Some(scrim.into()),
        ..container::Style::default()
    }));
    if let Some(dismiss) = dismiss {
        backdrop = backdrop.on_press(dismiss);
    }
    let backdrop = opaque(backdrop);
    let front = match place {
        Place::Full => container(opaque(crate::motion::shift(content, scale, iced::Vector::ZERO, 1.0, p.background(), 0.0)))
            .padding(l.pad() * 4.0)
            .center(Length::Fill),
        Place::Center | Place::Top => {
            let pad = if place == Place::Top { l.pad() } else { l.pad() * 3.0 };
            let mut card = stack![container(content).padding(pad).width(Length::Fill)];
            // A palette's field fills its top, so it closes by Esc or the scrim alone.
            if let Some(close) = close.filter(|_| place == Place::Center) {
                let x = icon_button(Icon::Close, Some(close), false, p, l);
                card = card.push(container(x).width(Length::Fill).align_x(Alignment::End).padding(l.gap()));
            }
            let card = pane(card, 1.0, p, l, false).max_width(width).max_height(MODAL_MAX_H);
            let card = opaque(crate::motion::shift(card, scale, iced::Vector::ZERO, t, p.background(), l.rounding));
            let outer = container(card).width(Length::Fill).height(Length::Fill).center_x(Length::Fill);
            if place == Place::Top { outer.padding(iced::Padding { top: PALETTE_TOP, ..iced::Padding::ZERO }) } else { outer.center_y(Length::Fill) }
        }
    };
    stack![backdrop, front].into()
}

/// `content`, sending `msg` when it's pressed anywhere, even where a button,
/// field or list inside takes the press (a `mouse_area` hears only presses
/// nothing inside took). It never takes the press itself.
pub fn on_any_press<'a>(content: impl Into<Element<'a, Message>>, msg: Option<Message>) -> Element<'a, Message> {
    use iced::advanced::layout::{self, Layout};
    use iced::advanced::widget::{Operation, Tree, Widget, tree};
    use iced::advanced::{Clipboard, Shell, overlay, renderer};
    use iced::{Event, Rectangle, Size, Vector, mouse};

    struct Press<'a> {
        content: Element<'a, Message>,
        msg: Option<Message>,
    }

    impl Widget<Message, iced::Theme, iced::Renderer> for Press<'_> {
        fn tag(&self) -> tree::Tag {
            self.content.as_widget().tag()
        }
        fn state(&self) -> tree::State {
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
        #[allow(clippy::too_many_arguments)]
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
            self.content.as_widget().draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
        fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &iced::Renderer, operation: &mut dyn Operation) {
            self.content.as_widget_mut().operate(tree, layout, renderer, operation);
        }
        #[allow(clippy::too_many_arguments)]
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
            // Before the content, which may take the press.
            if let (Event::Mouse(mouse::Event::ButtonPressed(_)), Some(msg)) = (event, &self.msg)
                && cursor.is_over(layout.bounds())
            {
                shell.publish(msg.clone());
            }
            self.content.as_widget_mut().update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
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

    Element::new(Press { content: content.into(), msg })
}
