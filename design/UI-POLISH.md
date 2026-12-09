# Aflos UI polish and motion: implementation spec

Hand this file to an implementing agent. It was written from a read-only audit of
`main` at `b5abe70`. **All line numbers refer to that commit.** They drift once
you start editing, so search for the function names given next to each
reference instead of trusting the numbers.

Unless another file is named, paths are relative to `crates/aflos/src/`, and a
bare `:1234` means `main.rs:1234`.

Two goals:

1. **Feel.** Make the app look and feel finished. Every control gets real
   hover, pressed, focus and disabled states. Popups, tooltips and menus behave
   the same way everywhere. Nothing silently does nothing. Every page gets
   loading, empty and error states.
2. **Motion.** Add Hyprland-style animations: windows pop in, workspaces
   slide, borders fade to the accent, things fade in and out. They can be
   turned off in Settings → Rice, and they follow the user's own
   `hyprland.conf` `animations {}` block when it exists, the same way gaps and
   rounding already do.

---

## 0. Ground rules

- **iced 0.14 only. No new crates.** Everything below is built from what is
  already in the tree:
  - `iced::Animation` (`iced_core-0.14.0/src/animation.rs`, built on lilt 0.8.1);
  - `iced::window::frames()` (`iced_runtime-0.14.0/src/window.rs:208`);
  - the `renderer.with_transformation` / `with_layer` / `fill_quad` calls on the
    renderer (`iced_core-0.14.0/src/renderer.rs:24-62`);
  - `tooltip` options `.gap/.padding/.delay/.snap_within_viewport/.style`
    (`iced_widget-0.14.2/src/tooltip.rs:112-139`).
- **Values come from tokens.** DESIGN.md §1 says nothing hardcodes a colour,
  gap, border or radius, and this spec enforces it: §2 adds the missing
  tokens, and new code uses them.
- **Motion must never block input or the data flow.** An animation is
  cosmetic. State changes immediately, so a click during a pop-in lands. When
  motion is off, everything renders at `t = 1` and no frame subscription runs.
- **Idle means idle.** No per-frame redraws unless something is actually
  animating. Today the idle app wakes about once a second (`ThemeCheck`); keep
  it that way.
- **Work in phases (see §12), one PR each.** Run `cargo build`, `cargo test` and
  `cargo clippy` after each phase, and check by eye in the running app. Use the
  `run` skill or launch `target/debug/aflos`.
- Keep the code's existing style: short doc comments in plain English, and
  `ponytail:` comments on deliberate shortcuts.

---

## 1. Motion system (Hyprland-like, toggleable)

### 1.1 What Hyprland does, and what we copy

Hyprland's config names animations by **leaf** and gives each one
`enabled, speed (deciseconds), curve [, style]`. The stock config is:

```
bezier = myBezier, 0.05, 0.9, 0.1, 1.05      # fast start, slight overshoot
animation = windows,     1, 7,  myBezier
animation = windowsOut,  1, 7,  default, popin 80%
animation = border,      1, 10, default
animation = fade,        1, 7,  default
animation = workspaces,  1, 6,  default       # slide
```

Each Hyprland leaf maps to Aflos like this:

| Hyprland leaf | Aflos meaning |
|---|---|
| `windows` / `windowsIn` / `windowsOut` (`popin N%`) | Modals, menus and side panes appear and disappear, and the settings shell swaps in |
| `border` | A pane's border colour fades to or from the accent when focus moves |
| `fade` | Scrims, hover bars, toasts and image load-in fade |
| `workspaces` (`slide`, `slidevert`, `fade`) | Switching space or server on the rail slides the channel and chat panes |
| *(no Hyprland equivalent)* `layers` | Small things: switch knob, reaction pop, badge pop, typing dots |

### 1.2 Config

Add the fields to `theme::Extras` (`theme.rs:508-541`). Two constraints:

- The struct is `#[serde(default)]`, so old configs keep loading.
- It derives `Copy, Eq`, so **use no `f32` fields**.

```rust
/// Hyprland-style motion. Off renders every animation at its end state.
pub motion: bool,               // default true
/// Percent of each animation's duration: 50 = twice as fast. 25..=200.
pub motion_speed: u8,           // default 100
/// Take curves and speeds from hyprland.conf's `animations {}` when present.
pub motion_from_hyprland: bool, // default true
/// Per-group switches, as in Hyprland's leaves.
pub motion_windows: bool,       // default true
pub motion_workspaces: bool,    // default true
pub motion_border: bool,        // default true
pub motion_fade: bool,          // default true
```

The name `Animation` is already taken by the background (rain, mesh, stars;
`theme.rs:426`), so call the new system **motion** everywhere. That covers
types, fields, the module (`motion.rs`) and the UI copy.

Also add all of these, plus the bubble fields that are already missing, to
`export_toml` (`theme.rs:565-610`). Today an exported theme loses `bubbles`,
`bubble_mine`, `bubble_theirs` and `bubble_opacity`.

### 1.3 Reading hyprland.conf `animations {}`

Extend `apply_hyprland` (`theme.rs:244`), which already walks the blocks and
follows `source =`. Parse these into a new `Motion` struct that lives next to
`Layout`:

- `animations:enabled = 0|1|true|false` → master switch. When it is 0, motion
  stays off unless the user forces it on in Aflos.
- `animations:bezier = NAME, x1, y1, x2, y2` → named curves.
- `animations:animation = LEAF, ON, SPEED, CURVE[, STYLE]` → per-leaf settings.
  `SPEED` is in deciseconds. Inherit from the parent leaf the way Hyprland does
  (`windowsIn` → `windows` → `global`). `STYLE` is `popin N%` or `slide` /
  `slidevert` / `fade`.

The current line parser splits on `=` and keeps only the first number, so this
needs its own branch. Leave the existing `match path.as_str()` alone for gaps
and rounding.

**Clamp durations to 80–450 ms.** Hyprland's desktop timings (`7` = 700 ms) feel
sluggish inside a chat app. Then apply `motion_speed`.

When the file or block is missing, use the Aflos defaults below. Write a unit
test next to the existing hyprland tests in `theme.rs` covering:

- a stock config;
- a config with `enabled = 0`;
- inheritance;
- a bezier with overshoot.

### 1.4 Default timings (when not read from hyprland.conf)

| Group | In | Out | Curve | Shape |
|---|---|---|---|---|
| windows: modal / menu / palette | 200 ms | 140 ms | `overshot` (0.05, 0.9, 0.1, 1.05) | scale 0.92→1 + veil fade; out = scale 1→0.96 + fade |
| windows: side pane (members, pins, search, threads) | 220 ms | 160 ms | `smooth` (0.25, 1, 0.5, 1) | width 0→target (pane clips) + content veil fade |
| windows: settings shell swap | 220 ms | — | smooth | cross-veil + 12 px slide up |
| workspaces: space / server / mesh-space switch | 260 ms | — | smooth | channel and chat panes slide horizontally 24 px in the direction of travel, veil 1→0 |
| border: pane focus | 180 ms | 180 ms | linear-ish (0.4, 0, 0.2, 1) | border colour mix border↔accent |
| fade: scrim | 160 ms | 120 ms | smooth | alpha 0→0.6 |
| fade: hover bar, tooltip | 90 ms | 60 ms | smooth | veil |
| fade: toast | 200 ms | 160 ms | overshot | 8 px rise + veil |
| fade: image loaded | 180 ms | — | smooth | veil over the placeholder |
| layers: new message | 220 ms | — | smooth | 8 px rise + veil (only messages that arrive live, never history) |
| layers: switch knob, segment highlight | 140 ms | 140 ms | smooth | position lerp |
| layers: reaction add / badge count change | 180 ms | — | overshot | scale 0.8→1 |
| layers: typing dots, ring pulse, recording dot | 1200 ms loop | — | sine | alpha 0.35↔1 (only while visible) |

The curve names (`smooth`, `overshot`) are the defaults, and named beziers from
hyprland.conf replace them.

### 1.5 The clock and the subscription

- Add `App.now: Instant`, updated from `window::frames()`.
- Add one function, `motion_running(state) -> bool`. It returns true when any
  tracked animation `is_animating(now)` and the window isn't minimized or being
  dragged. Gate it the same way as `rain_running` (`:844`).
- In `subscription` (`:4562`), add
  `if motion_running(state) { iced::window::frames().map(Message::Frame) }`.
- `Message::Frame(Instant)` only sets `state.now`. **It does not replace the
  66 ms rain `Tick`.** But fix the rain clock drift while you're there: today
  `Tick` does `rain_time += 0.066` (`:3321`), which runs slow whenever ticks
  arrive late. Store a start `Instant` and compute `rain_time` from it.
- Starting an animation: `anim.go_mut(true, Instant::now())`. Because the
  subscription condition reads the animations, the frame stream starts on its
  own, and it stops as soon as nothing is animating.

### 1.6 Easing with custom beziers

`lilt::Easing::Custom` takes a plain `fn(f32) -> f32`, so it **cannot capture a
parsed bezier**. Instead:

- Build every animation with `Easing::Linear` and `.duration(d)`.
- Read the raw progress with `anim.interpolate(0.0, 1.0, now)`.
- Map it through our own `CubicBezier { x1, y1, x2, y2 }::ease(t)`: Newton
  iterations on x, about 25 lines, test it.

All of this lives in a new `motion.rs`:

```rust
pub struct Curve { x1: f32, y1: f32, x2: f32, y2: f32 }       // + fn ease(&self, t) -> f32
pub struct Spec  { pub on: bool, pub ms: u32, pub curve: Curve, pub popin: f32 }
pub struct Motion { pub windows_in: Spec, pub windows_out: Spec, pub border: Spec,
                    pub fade: Spec, pub workspaces: Spec, pub layers: Spec }

/// A 0..1 progress for an `iced::Animation<bool>` through `spec`'s curve;
/// 1 (or 0 when closing) at once when motion or the group is off.
pub fn progress(anim: &iced::Animation<bool>, spec: &Spec, now: Instant) -> f32
```

### 1.7 Drawing primitives (the iced 0.14 gotchas)

Three things will trip you up, and each has a workaround:

1. **`widget::float` won't shrink things.** It only transforms when
   `scale > 1.0` or the translation is non-zero
   (`iced_widget-0.14.2/src/float.rs:80`, `:226`). When it does transform, it
   draws the content **as an overlay**, which changes z-order and hit-testing.
   Don't use it for pop-in or slide.
2. **Containers have no opacity.** Only `image` and `svg` do.
3. **iced styles are stateless.** A hover colour can't fade unless you track the
   hover yourself.

So write **one** small custom widget, `motion::Shift`, in `motion.rs`
(about 120 lines):

```rust
/// Draws `content` scaled about its centre and offset, then covers it with a
/// `veil` colour at alpha `1 - opacity`: a fade on an opaque surface.
/// Layout and hit-testing are the content's own (unscaled): fine for the
/// 100-250 ms an animation runs.
pub fn shift<'a>(content: impl Into<Element<'a, Message>>, scale: f32, offset: Vector,
                 opacity: f32, veil: Color) -> Element<'a, Message>
```

- `layout`, `update`, `mouse_interaction`, `operate` and `overlay` delegate
  straight to the content.
- `draw` does the following:

  ```rust
  renderer.with_layer(viewport, |r| {
      r.with_transformation(
          Transformation::translate(cx + offset.x, cy + offset.y)
              * Transformation::scale(scale)
              * Transformation::translate(-cx, -cy),
          |r| content.draw(..));
      if opacity < 1.0 {
          r.fill_quad(
              Quad { bounds: scaled_bounds, border: rounded(radius), .. },
              alpha(veil, 1.0 - opacity));
      }
  })
  ```
- When `scale == 1 && offset == 0 && opacity == 1`, return the content
  untouched, so there is zero cost at rest.
- Pick the veil colour for what sits underneath:
  - for a modal card, `p.background()`;
  - for a pane, `p.surface()`;
  - for a row inside a pane, the pane fill.
- With translucent panes the veil is slightly off. Accept that.

The other effects need no new widget:

- **Colour fades** (border focus, scrim, hover fill) just pass
  `theme::mix(a, b, t)` into the existing style closures.
- **Width animation** (side panes): `tile(..., width * t, ...)`. `ui::pane`
  already clips (`ui.rs:155`).

### 1.8 Where each animation hooks in

All of the state below goes in `Session`, unless it is app-wide.

| Animation | State to add | Start it in | Render it in |
|---|---|---|---|
| Pane border focus | `focus_anim: [Animation<bool>; 4]` indexed by `Pane` | **new** `set_focus(session, pane, now)`; replace the ~12 direct `session.focused =` writes (`RoomSelected :2070`, `WebChatSelected :3688`, `ShowFriends :4339`, `OpenSettings :3404`, `SpaceSelected :3613`, `SpaceKey :3624`, `MeshSpaceSelected :3633`, `JumpTo :3801`, `FocusPane :3548`) | `ui::pane` takes `focus: f32` instead of `bool`, and its edge is `mix(border, accent, focus)` |
| Workspace slide | `space_anim: Animation<bool>`, `space_dir: f32` (±1 from the rail index before vs after) | `SpaceSelected`, `SpaceKey`, `MeshSpaceSelected`, `IntegrationSection :3083`, `JumpTo`. Also make `IntegrationSection` set focus, which it doesn't today | `session_view :5043`: wrap the channel and chat tiles' *contents* (not the tile borders) in `shift(offset = dir * (1-t) * 24 px, opacity = t, veil = surface)` |
| Side pane in/out | `side: Option<Side>` + `side_anim` + `side_closing: Option<Side>`, kept until the out-animation ends | `PinsOpen :2481`, `SearchOpen :2471`, `ThreadsOpen :2417`, `ToggleMembers :3554` and their closes | the chain at `:5054-5070` becomes one `match side`; tile width is `target * t` |
| Settings swap | `settings_anim` | `ToggleSettings :3387`, `OpenSettings :3400`, Escape | `session_view :5043` |
| Modal pop-in | `overlay_anim` (see §3.1) | wherever `session.overlay` is set | `ui::modal` |
| Scrim | same `overlay_anim` | — | `ui::modal` |
| New message | `entering: HashMap<String, Animation<bool>>`, pruned when done | diff old and new ids at the three arrival sites: Matrix `TimelineLoaded :2085-2092` and the reload `:2186`; integrations `Event::Messages` `integrations/chats.rs:289-303`; mesh `DmMessages` `mesh_dm.rs:601-666`. **Skip** `Event::Older`, first loads and chat switches. Integration messages fan out into several rows that share one `web_id` (`chats.rs:116-226`), so animate the group once | `timeline_view :7010` and `bubble_row :7154` |
| Hover bar | `hover_anim` | `HoverMessage :3916`, `UnhoverMessage` | `hover_bar :7589`: shift opacity; add a ~60 ms show delay, which stops flicker when the mouse sweeps across rows |
| Switch knob | per-switch `Animation<bool>` keyed by `Extra`, **or** skip | `ToggleExtra` | `switch_row :9108`: knob x = lerp. If per-switch state is too much, skip it and note it with a `ponytail:` comment |
| Toast | per-toast `Animation<bool>` | `toast()` (§5) | toast stack |
| Image load | `loaded_at: HashMap<String, Animation<bool>>` | `show_image` / `ImageLoaded` | `image_figure :7938` veil over the image |
| Typing dots, ring, recording | none: derive from `state.now`, keep the frame subscription alive while visible | — | `typing_line :8174`; call ring bars `integrations/calls.rs`, `mesh_calls.rs:399`; composer recording `:6529` |

Rule: **when motion is off, none of these maps are ever filled**, so the render
path is unchanged.

### 1.9 Settings UI for motion

On the Rice page (`rice_page :8573`), add `heading("motion", p)` between the
layout and extras sections (`:8775-8785`), built by a new `motion_rows()`:

- `switch_row` **"Motion"**: "Panes pop in, spaces slide, borders fade, like
  Hyprland". This is the master switch.
- `switch_row` **"Follow hyprland.conf"**: "Use your `animations {}` curves and
  speeds". When no file was found, show it disabled with a hint, the same way
  the layout source card does (`source_card :8896`).
- **Speed** slider, 25–200%: copy the bubble-opacity pattern (`:8829-8834`), with
  a live message plus a `…Saved` message on release.
- Four compact `switch_row`s: **Windows**, **Workspaces**, **Borders**,
  **Fades**. Show them disabled while the master switch is off (see §2.3 on
  `switch_row` disabled).
- A **"Replay"** flat button that pops a sample modal, so the user can preview
  their settings.

Also rename the existing "Background animation" row (`:8885`) to
**"Background"** so it isn't confused with motion.

Respect the OS: on Windows, if
`SystemParametersInfo(SPI_GETCLIENTAREAANIMATION)` returns false, default
`motion` to false the first time only. The `windows-sys` crate is already a
dependency; add the `Win32_UI_WindowsAndMessaging` feature, which is already
present.

---

## 2. Foundations: tokens and shared controls (`ui.rs`, `theme.rs`)

Most of the "feels unfinished" comes from three things: hardcoded numbers,
missing states, and two icon systems. Fix the primitives once, and every page
gets better.

### 2.1 Tokens to add

- **Type scale** (`ui.rs`): `const T_XS = 10.0, T_SM = 11.0, T_MD = 12.0,
  T_BODY = 14.0, T_LG = 15.0, T_XL = 18.0, T_2XL = 22.0`.
  - Sizes in use today: 9, 10, 11, 12, 13, 14, 15, 17, 18, 20, 22.
  - Mono must never go below 10. `:6702`, `:6715` and `:7376` use 9 today, and
    DESIGN.md §2 says mono is 11–12.
- **Radii** (`theme::Layout`):
  - `rounding` for panes, modals and cards;
  - `control_radius()` (0.6×) for buttons, inputs and bubbles;
  - new `chip_radius()` = `(rounding * 0.4).clamp(3, 6)` for tags, chips and
    badges.
  - Replace these hardcoded values:
    - 12: bubble `:7209`, reaction pill `:7528`, drop overlay `:5017`.
    - 10: `integrations/page.rs:288`.
    - 8: `ui.rs:209` chip, `:6037`, `:6875`, `:7763`, `:5383`, `:10038`, call bar,
      code, image, video, voice and file `:7931/7993/8044/8104/8159`.
    - 6: `flat_button_style :6990`, `/` list `:6563`, quote `:7648`.
    - 4: `ui.rs` tag and outline_chip, card `:7426`.
    - 999: connection chip.
- **Spacing**: `gaps_in` is **never used** inside panes, even though DESIGN.md
  §2 says it is the inner gap. Add `Layout::gap()` (= `gaps_in`) and
  `Layout::pad()` (= `gaps_in * 2`). Route the following through them:
  - list spacing 2/4/8;
  - pane padding `[10,8]` `:5913` and `[12,10]` `:6790`;
  - header padding `14/14/10/14` `:5911`;
  - modal padding 10/16/22/24.
- **Widths**: named consts in `theme.rs`:
  - `RAIL_W = 64`, `CHANNELS_W = 248`, `MEMBERS_W = 236`, `SIDE_W = 300`
    (pins, search, threads; threads uses 260 today, so pick 300);
  - `SETTINGS_NAV_W = 220`, `PREVIEW_W = 300`;
  - `WIDE = 1100.0`, which is duplicated at `:5042` and `:8334`;
  - `BUBBLE_MAX = 560`, `MODAL_SM = 460`, `MODAL_MD = 560`, `MODAL_LG = 720`.
- **Palette**:
  - add `Palette::body()` for the inline `mix(text, text_bright, .4)` at
    `:7441`;
  - add `Palette::hover()`: `mix(surface_alt, surface, 0.5)`, so hover and
    selected differ;
  - add `Palette::pressed()`: `mix(surface_alt, background, 0.3)`.

### 2.2 Interaction states: every button gets all four

`button::Status::Pressed` is handled **nowhere** in the crate. Nothing has a
focus ring, and hover simply swaps colour. Fix these in `ui.rs`:

| Primitive | Today | Make it |
|---|---|---|
| `row_button` `ui.rs:304` | hover and selected are both `surface_alt`, so you can't tell them apart | rest none, hover `p.hover()`, pressed `p.pressed()`, selected `surface_alt`; keep the 2×18 accent bar for selection |
| `icon_button` `ui.rs:247` | hover only; no hover when `active` | add hover on active (`mix(active_fill, danger, .1)`), pressed, disabled at alpha 0.4 |
| `primary_button` `ui.rs:279` | hover is a 12% mix toward white | pressed is a 10% mix toward black; disabled stays |
| `flat_button_style :6990` | no disabled; radius 6 | disabled text at 50%; use `control_radius()` |
| `rail_tile :5810` | **ignores status**: no hover or pressed, and folder heads give no feedback at all | hover ring `text_muted`, pressed fill `surface_alt`; active stays accent ring |
| `connection_chip :5563` | hover fill = its own border colour, so the edge vanishes | hover `surface_alt` |
| `filter_chip :9063`, top-bar search `:5506`, `segment :9090` | ignore status | hover `p.hover()` |
| `user_panel` "me" `:6176` | pointer cursor, no hover | hover fill |
| `member_pane` rows `:6776` | not clickable | `row_button` that opens `people::view` (person menu), like everywhere else |

**Focus ring:** iced 0.14 gives buttons no keyboard focus. Text inputs and
editors *do* have a `Focused` status, and nobody styles it:

- the composer editor style ignores status (`:6496`);
- the field container has a fixed `border_ctrl` (`:6662`).

Give every `text_input` and `text_editor` an accent border on `Focused`, via a
shared `ui::input_style(p, l)`. Use it for the composer, jump palette, pickers,
dialogs, settings fields and the sign-in forms.

**Add a `ui::danger_button`** and use it to replace the inline danger styles at
`integrations/panel.rs:124` and `:240`, and `accounts.rs:679`.

**Unthemed default iced buttons** (they look like a different app). Switch to
`primary_button`, `danger_button` or `flat_button_style`:

- call bar `:6917-6939`;
- `mesh_calls.rs:401-410`;
- verification banner `:8199-8270`;
- `backup_view :10091`;
- mic test buttons `:9413-9423`.

### 2.3 One toggle, one segmented control, one setting line

There are four kinds of on/off control today:

- `switch_row`;
- ☑/☐ text buttons:
  - `:8520`, `:8533`, `:9271`, `:9326-9370`;
  - `fx_ui.rs:339`;
  - `mesh_spaces.rs:985/1002/1075/1203`;
  - `mesh_ui.rs:1770`;
  - `profile_ui.rs:1370`;
- an iced `toggler` (`integrations/panel.rs:165`);
- an iced `checkbox` (`integrations/panes.rs:505`).

**Replace them all with `switch_row`.** Also fix `switch_row` itself:

- `msg: None` must *look* disabled: track and text at 50%, no pointer. Today it
  looks fully enabled, for example keep-unlocked at `mesh_ui.rs:1406`.
- Skip the subtitle line when `sub` is empty. Today it draws an empty line, for
  example `accounts.rs:600`.
- Animate the knob (§1.8).

Make a `ui::segmented(items, selected, p, l)` helper. The bordered picker
container is copied three times (`:8723`, `:8809`, `:8863`). Under motion, the
selected fill slides between segments.

Make a `setting_line(title, sub, control)` helper. It replaces:

- the duplicated `line` closures (`:8817`, `:8873`);
- the bare density row (`:8721`);
- the Voice rows (`:9259`, `:9302`, `:9396`);
- the hotkeys rows (`hotkeys.rs:347`).

There are seven different hardcoded label widths (260, 150/220, 90/48,
200/220/240/300). Use **one**: `Length::FillPortion(2)` for the label and
`FillPortion(3)` for the control.

### 2.4 Icons

There are two icon systems: Lucide SVG (`ui::Icon`) and text glyphs. The glyphs
render differently on every OS font. Add these Lucide SVGs to `crates/aflos/icons/`
and `ui::Icon`:

- `ChevronDown`, `ChevronRight`
- `Pin`, `Thread` (`messages-square`), `Smile`, `Reply`, `Copy`, `Pencil`,
  `Trash`, `Forward`
- `Check`, `CheckCheck`, `Bell`, `ArrowDown`, `File`, `FileImage`,
  `FileAudio`, `FileArchive`, `Loader`

Then replace the glyphs:

- folder `▾`/`▸` `:5736`;
- jump `◆ @ #` `:4918`;
- picker `+ @ #` `:5232`, `:5249`, `:5306`;
- message actions `⧉ 🙂 ↩ 📌 🧵 ✎ 🗑` `:7667-7768`;
- composer emoji toggle `🙂` `:6507`;
- ✓/✓✓ `:7619`;
- voice waveform glyphs `▁…█` (see §7.5);
- sound ▶ buttons.

---

## 3. Popups, dialogs and menus

### 3.1 One overlay slot (fixes four real bugs)

Ten `Option`s on `Session` are rendered by an if/else chain (`:5098-5118`), and
`Escape` closes them by a *different* chain (`:3565-3604`). That causes four
bugs:

- **Hidden overlays surface later.** Ctrl+K while the lightbox or a form is open
  sets `jump`, which you can't see until Esc. An async bot form
  (`integrations/chats.rs:363`) takes over from the jump palette, new chat or
  forward.
- **"More…" on the person card (`people.rs:353`) does nothing visible.** It sets
  `person_menu` while `card` is still `Some`, and `card` comes first in the
  chain.
- **Esc can't close some dialogs.** `form` and profile `confirm` /
  `link_dialog` are missing from Escape. DESIGN.md §1.4 promises "Esc closes
  dialogs".
- **The Esc order doesn't match the view order.** Esc checks `new_chat` before
  `add_friend`, `join` and `create`; the view checks it after.

Fix: replace the ten fields with

```rust
enum Overlay { Card(..), PersonMenu(..), Lightbox(..), AddFriend(..), JoinServer(..),
               Create, Form(..), Jump(..), NewChat(..), Forward(..), LinkDialog(..) }
session.overlay: Option<Overlay>
session.overlay_anim: Animation<bool>
session.overlay_closing: Option<Overlay>   // drawn until its out-animation ends
```

Opening an overlay replaces the current one. Escape does `overlay.take()` first.
Then the inline layers close in order: reaction picker, reply, edit, emoji
picker, settings. Keep the root-level integration dialogs (crash, safe, moved,
rescue, `view :4986`) separate, but render **at most one scrim**: if a session
overlay is up, a root dialog replaces it.

### 3.2 `ui::modal`, and the click-through fix

**Real bug: clicks go through the scrim.** iced 0.14 `Stack` passes an event to
the layer below unless the top layer *captures* it, or reports a non-`None`
mouse interaction (`iced_widget-0.14.2/src/stack.rs:249-274`). A styled
`container` reports `None`. The result:

- **add_friend, join, create, form, the person menu, the person card,
  `profile_ui` link_dialog and every `integrations/page.rs::dialog`** let clicks
  reach the shell behind them. `page::dialog` doesn't even make its card opaque.
- The `mouse_area` overlays (jump, new chat, forward, lightbox) stop clicks, but
  hover and wheel still reach the timeline. Hover bars appear behind the scrim,
  and the chat scrolls.

Add one helper and migrate every overlay to it:

```rust
pub enum Place { Center, Top }     // Top = 96 px from the top, for palettes/pickers
/// A dialog over a scrim. Blocks every pointer event behind it; `dismiss`
/// fires on a scrim click. `t` is the overlay's motion progress (1 when off).
pub fn modal<'a>(content: impl Into<Element<'a, Message>>, width: f32, place: Place,
                 dismiss: Option<Message>, t: f32, p: &Palette, l: &Layout) -> Element<'a, Message>
```

- Build it as
  `opaque(mouse_area(scrim).on_press_maybe(dismiss))` stacked under
  `opaque(shift(ui::pane(content.padding(l.pad()), true, ..).max_width(width), scale, 0, t, p.background()))`.
  - `opaque` on the scrim swallows hover and wheel too.
  - `opaque` on the card stops a click inside the card from dismissing it.
- Scrim is `alpha(p.background(), SCRIM * t)`, where `const SCRIM = 0.6`.
- Lightbox uses `SCRIM_MEDIA = 0.92`.
- Drop the one-off values: 0.7 (`page.rs:280`) and 0.82 (drop overlay `:5014`;
  use `SCRIM`).
- Scale is `lerp(popin, 1, t)` with `popin = Motion.windows_in.popin`
  (default 0.92). When closing, `lerp(0.96, 1, t)`.
- Every modal gets a ✕ in the top-right, and scrim-click closes it, **except
  forms that hold typed input**. For add_friend, join and form, a scrim click
  does nothing, so a typed invite isn't lost by a stray click.

Migrate these:

- jump `:5148`, new_chat `:5266`, forward `:5319`, form `:7335`;
- add_friend `:9827`, create `:9979`, join `:10059`;
- `people.rs:288`, `:368`;
- `profile_ui.rs:1241`;
- `integrations/page.rs:275`: drop its custom card and its hardcoded radius 10
  and padding 22;
- lightbox `:5181`.

### 3.3 Dialog details

- **Focus on open:**
  - the form's first field needs an id and a focus task;
  - the emoji picker search `:6690` needs one too;
  - `create_view` has no input, so focus its first button's row via the
    keyboard nav below.
- **Keyboard lists:**
  - add `selected: usize` to Jump, NewChat and Forward;
  - Up and Down move it, from `shortcut :4888` while one of them is open;
  - Enter picks `selected`. It is hard-wired to row 0 today, with an "Enter"
    hint drawn on that row.
  - Move the hint to the selected row, and give that row the `surface_alt`
    fill.
  - Do the same for the `/` command list and the @/# suggestions in the
    composer (`:6549-6584`), which are mouse-only today. Add Tab to accept.
- **Person menu as an anchored popover.** Today a right-click opens it as a
  centred modal (`people.rs:178`). Make it a real menu at the cursor:
  - `mouse_area.on_right_press` gives no position, so record the last cursor
    position from `on_move` in that `mouse_area`;
  - render `ui::menu` inside a stack with `pin`
    (`iced_widget-0.14.2/src/pin.rs`) at that point, clamped to the window.
  - If that is too fiddly, keep it centred but use `ui::menu` styling.
- **`ui::menu(items: Vec<MenuItem>)`**:
  - `MenuItem { icon: Option<Icon>, label, hint: Option<&str> /* keybind */,
    msg, danger: bool }`;
  - rows are `row_button` with padding `[8,12]`, and danger rows use `danger`
    text;
  - a separator item.
  - Use it for the person menu, the hover-bar overflow (§7.2) and the `/` list.
- **Destructive confirms.** Reuse the "click again to confirm" pattern that is
  already used (`integrations/panel.rs:112`, `:228`; `mesh_ui.rs:1448`), and
  make it a helper, `ui::confirm_button(label, armed, arm_msg, do_msg)`. Apply
  it to:
  - message delete-for-everyone `:7736-7757` (note that `session.confirm_delete`
    already exists but isn't used here);
  - mesh device Remove `mesh_ui.rs:1374`;
  - fx plugin Remove;
  - background remove `:8871`;
  - Sound Reset;
  - the integration crash dialog's Remove (`page.rs:305`). That one is also the
    **primary** accent button today; make **Keep** primary and Remove a danger
    button.
- **The rescue entry on the sign-in screen** (`page.rs:420`) is 12 px muted text
  in a corner. Make it an `outline_chip` with a warning dot when an integration
  has a problem.

---

## 4. Tooltips

Today 13 of the 14 tooltip sites have **no background**, so the text draws
straight over whatever is underneath:

- `:5667`, `:5796`, `:5868`, `:5876`, `:6175`, `:6704`, `:7619`, `:7677`,
  `:9082`;
- `integrations.rs:995/1009/1060`;
- `mesh_spaces.rs:247`.

On top of that:

- nothing sets `.delay`, so they flash instantly whenever the mouse passes over;
- nothing sets `.gap`;
- iced's default padding of 5 is added on top of the inner `[4,8]`;
- positions mix Top, Bottom and Right with no rule.

Only `ui::not_yet` (`ui.rs:312`) is styled.

### 4.1 `ui::tip`

```rust
pub fn tip<'a>(content: impl Into<Element<'a, Message>>, label: impl text::IntoFragment<'a>,
               side: tooltip::Position, p: &Palette) -> Element<'a, Message>
```

- **Body:** `ui::sans(label, T_MD, Normal, p.text_bright())` in a container with
  `panel_dim` fill, a 1 px `border_ctrl` border, `chip_radius()`, max width 280,
  padding `[4,8]`, and a subtle shadow (`Shadow { color: alpha(background, .4),
  offset: (0,2), blur: 8 }`). Panes don't use shadows, but a tooltip floats, so
  one is right here.
- **Optional keybind:** `tip_key(content, label, key, side, p)` appends the key
  in mono `T_SM` `text_muted`, e.g. "Mute · Ctrl+Shift+M".
- **Tooltip settings:**
  - `.gap(6)`;
  - `.padding(0)`;
  - `.delay(Duration::from_millis(450))`;
  - `.snap_within_viewport(true)`.
- **Placement rule:**
  - Right for the rail;
  - Top for anything in the composer, message hover bar, call bar or user
    panel;
  - Bottom for headers and the top bar.
- `not_yet` becomes `tip(content, why, Bottom, p)`.
- **Motion:** iced's tooltip has no animation hook. Don't fight it: the delay is
  the polish.

### 4.2 Missing tooltips (icon-only buttons)

Add a `ui::icon_button_tip(which, msg, active, label, side, p, l)` wrapper and
use it on:

- **Rail:** Home `:5606`. Connection chips in the top bar should show the
  account name or homeserver and the state (DESIGN.md §3.1 wants the name
  visible).
- **User panel:**
  - mic `:6115` ("Mute" / "Unmute", with the key);
  - headphones `:6122`;
  - hang up `:6133`, `:6135`;
  - settings `:6137`.
- **Chat header:**
  - call `:6317`, `:6329`, `:6364`;
  - video `:6337`;
  - members toggle `:6370`;
  - pins, search and threads.
- **Composer:**
  - attach `:6516`;
  - emoji `:6507`;
  - voice note `:6534`;
  - voice send/cancel `:6530-6531`;
  - send `:6536`.
- **Calls:**
  - `mesh_calls.rs:423-457`: mute, deafen, camera, screen, board, hang up;
  - soundboard × `:490`;
  - `integrations/calls.rs:402, 415, 429, 475, 490, 541, 548, 656`.
- **Message actions** (§7.2): every action, with its key.
- **Read ticks** `:7619`: "Sent", "Delivered" or "Read", with the time.
- **Timestamps:** hovering a short time shows the full date and time.
- **Emoji and sticker grid** `:6704`: `:shortcode:`, via `tip`, Top.
- **Truncated names** (rail tiles, channel rows, member rows): the full name.

---

## 5. Toasts (feedback that is visible everywhere)

The only transient feedback today is `session.status: Option<String>`. Its
problems:

- It is drawn only in the chat body above the composer (`:6410`).
- It is always `danger` red, even for "Copied." (`people.rs:86`, `:3906`),
  "Forwarding…" (`:4285`), "Device verified successfully." (`:2217`) and
  "Archiving…" (`:4218`).
- It is **invisible** in Settings, on Home and during a call. "theme.toml
  copied…" (`:3900`) is set while Settings is open, and nobody ever sees it.
- Settings changes (extras, sounds, audio, integration fields) give **no
  feedback at all**.

Replace it with a toast queue:

```rust
pub enum ToastKind { Info, Ok, Warn, Error }
struct Toast { id: u64, kind: ToastKind, text: String, at: Instant, anim: Animation<bool> }
session.toasts: VecDeque<Toast>   // max 3 visible
fn toast(session: &mut Session, kind: ToastKind, text: impl Into<String>)
```

- Render it in root `view()` (`:4997`), above everything including modals, in
  the bottom-right corner, offset by `gaps_out`.
- Each toast is a `ui::pane`-style chip with a kind-coloured 3 px left bar and
  an icon:
  - `success` for Ok;
  - `warning` for Warn;
  - `danger` for Error;
  - `accent` for Info.
- Toasts must **not** be wrapped in `opaque`. Only the toast itself catches
  clicks (to dismiss).
- **Lifetimes:**
  - Info and Ok last 3.5 s;
  - Warn lasts 6 s;
  - Error stays until it is clicked, or for 12 s.
- Reuse `StatusTick` (`:4590`) while the queue is non-empty, and add motion
  (§1.4).
- Migrate the roughly 45 `session.status = Some(..)` sites. The kind follows from
  the wording: "Couldn't…" / "failed" is Error, "Copied" / "verified" is Ok,
  "…ing…" is Info.
- **Inline errors stay inline:** dialog notes (`JoinServer.note`,
  `NewChat.error`) and form validation stay next to their field, and do not
  become toasts.
- Add a quiet **"Saved"** Ok toast, debounced, after `persist()` for Settings
  changes. Integration text settings save only on Enter (`panel.rs:200-205`);
  give them a Save button too.

---

## 6. Shell (rail, channels, top bar, members, user panel, calls)

**Rail**

- Give rail tiles hover and pressed states (§2.2).
- `rail_badge` hardcodes a 52×50 anchor box (`:5709`). On the full-width
  "Friends" row (`:5924`) the badge lands near the left icon and the row is
  forced to 50 px tall. Pass the tile size in, or stack the badge aligned to the
  tile's own corner.
- **Badges**: one `ui::badge(count, kind)`, with a `99+` cap and
  `chip_radius()`, replaces three styles:
  - the danger pill (rail);
  - `@n` (Discord rows `:6033`);
  - the `surface_alt` chip.

  Add the motion pop when the count goes up.
- **Bug:** closed built-in folders always pass a count of 0 (`:5635-5637`), so
  mentions are hidden. That contradicts the comment above it. Sum the tile
  counts.
- The "+" add tile should be muted with a dashed look (DESIGN.md §3.1). iced
  has no dashed border, so use a `text_muted` 1 px ring with a `Plus` icon at
  50%.
- The active space shows the accent ring plus a 3×24 accent pill on the rail's
  left edge, like a Hyprland workspace indicator. Under motion, the pill slides
  between tiles (y lerp).

**Pane focus**

- Clicking inside a pane often doesn't focus it. `tile()` uses
  `mouse_area.on_press(FocusPane)` (`:5407`), and iced 0.14 `mouse_area`
  ignores events a child already captured (`iced_widget-0.14.2/src/mouse_area.rs:241`).
  So clicks on buttons, inputs and scrollables never focus. Fix it by calling
  `set_focus` from the messages each pane's widgets send. The ~12 sites are in
  §1.8. Add:
  - `ChannelPicked` / `RoomSelected` → Channels then Chat;
  - composer input → Chat;
  - side pane actions → Members.
- Add Hyprland-style pane keys: `Alt+H/L` (or `Alt+←/→`) move focus between
  panes, and the focused pane's first control gets keyboard focus. Show them on
  the Keybinds page.

**Side panes**

- **Bug:** `RoomSelected` and `WebChatSelected` (`:3680-3691`) don't clear
  `pins`, `search` or `threads`. The side pane stays open showing the
  *previous* chat. Clear them, or reload them for the new chat.
- **Narrow windows (≤ `WIDE`).** Today side panes silently refuse to open, and
  the header toggle does nothing visible. Instead, render the side pane as an
  overlay drawer from the right: a `modal`-like stack without the dim, sliding
  in with `windows` motion. Below about 800 px, collapse the channel pane the
  same way, with a hamburger in the top bar.

**Top bar** (`top_bar :5442`)

- The breadcrumb only knows Matrix `selected_room` (`:5468`). Show the
  integration or mesh chat name too (`web_chat.name`, the mesh DM).
- Remove the dead `let _ = p;` (`:5480`).

**Channel list**

- The home filter chips (`:5901-5905`) are All, Aflos, Matrix and Discord only.
  Add a chip per linked integration network; `shows()` already supports them.
- `web_chat_row` (`:6040`) and `section_pane` (`integrations/panes.rs:103`)
  **ignore `extras.show_network_tags`**. Add a `ui::net_tag_if(extras, network)`
  helper.
- `web_chat_row` hardcodes `Network::Discord` for red @-mention badges and for
  hiding tags on server channels (`:6026`, `:6040`). Take that from the
  integration's capabilities.
- Ellipsize every name. iced 0.14 `text` has `.wrapping(Wrapping::None)`; pair it
  with a `Fill` width and clip.

**Members** (`member_pane :6771` and integrations `integrations/panes.rs:586`).
DESIGN.md §3.2 asks for:

- ONLINE / OFFLINE groups, a presence dot on the avatar, and offline members at
  60% (blend the text toward `text_muted`);
- clickable rows that open the person menu.

Fix these specifically:

- For integrations, use `ui::avatar(.., Some((dot, ring)))` at 32 px instead of
  22 px plus a separate swatch.
- dnd is `danger`, not `warning` (`panes.rs:615`).
- Don't push an empty `""` tag when tags are off (`:6782`).
- While `members` is empty right after a switch (`members.clear()` `:2072`,
  `:3690`), show a skeleton list (§7.6), not "MEMBERS — 0". An integration
  returns `None` when empty (`panes.rs:596`), so the pane vanishes; show
  "Loading members…" instead.

**User panel** (`user_panel :6088`)

- Show "Set up your profile" instead of "…" when there's no profile (`:6101`).
- Tooltips per §4.2.

**Call bar, video, audio**

- `call_bar :6917` and `audio_view :8297` use plain `text()` and default
  buttons. Use `ui::sans`, a `primary_button` (Accept) and a `danger_button`
  (Decline, Hang up), each with icons.
- **Ringing**: a pulsing accent ring around the caller's avatar (layers loop,
  §1.4), and the bar slides down in.
- Video tiles: radius `rounding`, and replace the fixed 320/110 heights with an
  aspect-ratio box.
- Speaking ring: a `success` border that fades in and out (border motion) rather
  than snapping.

---

## 7. Chat (timeline, messages, composer, media)

### 7.1 Timeline structure

- **Grouping** only breaks on sender or day (`:7069`, `:7088`), so a 6-hour gap
  from the same sender still merges. Also break after a 5-minute gap.
- The Cozy continuation spacer is a hardcoded 50 (`:7121`) that matches
  38 + 12 only by chance. Derive it from the avatar size + `gap()`.
- The bubble radius 12 (`:7209`) becomes `control_radius()`. Group shaping: the
  first bubble of a run has full corners. Later ones get a smaller radius on the
  sender's side (iced `border::Radius` per corner). That is the native-chat look.
- The hardcoded 48 px right spacer (`:7246`) and 32 px avatar (`:7242`) become
  tokens.
- **Typing names** are always coloured `net_color(Matrix)` (`:8185`). Use the
  chat's network.
- Header topic: replace `text().size(13)` (`:6356`) with `ui::sans`.
- **Empty states:**
  - "Pick a room…" (`:6444`) gets the logo mark at 40% plus the line and a
    Ctrl+K hint.
  - A chat with zero messages gets "No messages yet. Say hi 👋".
- **Loading state:** `RoomSelected` clears the timeline (`:2071`) and shows a
  blank pane. Show a skeleton timeline (§7.6) until the first page arrives.
- **Errors:** "Failed to load messages" (`:2111`) shows inline in the
  timeline with a **Retry** button, not as a toast.

### 7.2 Hover bar and message actions

- **Integration messages fan out into several rows that share a `web_id`**
  (media, text, poll, controls, cards and embed images are separate rows,
  `integrations/chats.rs:116-226`). Hovering one part therefore lights up the
  hover bar on every part (`:7591`), and the reaction picker opens under each
  part. Give the rows a `part: u8` and a `last: bool`, and draw the hover bar
  and reactions on one part only (`last`).
- Replace the emoji-glyph buttons (`:7667-7768`) with `ui::Icon` icon buttons,
  each with a `tip`.
- Show at most 4 inline: React, Reply, Thread, More. **More** opens `ui::menu`
  with Copy, Edit, Pin, Forward, Delete (danger, confirm).
- **Dedupe:** an Aflos chat (`:7689-7702`) plus an integration's `actions`
  (`:7703`) can both add React and Reply.
- **Bubble mode, own messages:** the bar sits at the far left because of the
  Fill spacer (`:7230`). Pin it next to the bubble instead, on the side away
  from the bubble's edge.
- **Plain mode:** the bar covers the text on long lines (`:7550`). Give the row
  `padding.right` equal to the bar width while hovered. The bar overlays
  anyway, so there is no layout shift.
- Add the hover fade and the 60 ms show delay (§1.8).
- Hovered rows get a faint `p.hover()` background in plain mode. This is the
  biggest single "feels like a real app" change.
- **Keyboard:**
  - `↑` in an empty composer edits your last message;
  - `Ctrl+↑/↓` moves a "keyboard hover" between messages;
  - `R` replies, `E` edits and `+` reacts on the keyboard-hovered message.

### 7.3 Reactions and the emoji picker

- **The quick-reaction picker is pushed inline** into the message column
  (`:7541-7543`, `quick_reactions :7773`), which shoves everything below it
  down. Render it as a floating strip anchored to the hover bar. A `stack`
  inside the row, aligned top-right, overflows nicely because `ui::pane` clips
  only at the pane.
- Add a `+` to the strip that opens the full emoji picker in reaction mode.
- Close it when the mouse clicks outside it.
- **Reaction pill:** your own reaction gets an accent outline and a faint accent
  fill, others get `border_ctrl`. Add the layers pop on toggle. Show a tooltip
  listing who reacted.
- **The emoji picker is inline above the composer** (`:6544`), so it pushes the
  timeline up. Make it a popover that floats above the composer: a `stack` over
  the chat pane, anchored bottom-right above the composer, so the timeline
  doesn't move. Then:
  - Fix the doc comment at `:6682`, which says "under".
  - Make the column count follow the width (not a fixed 8).
  - Add a **Recent** row and category tabs.
  - Make search available to **every** chat, not only integration picks
    (`:6690`), and focus it on open.
  - Arrow keys + Enter.
  - Close on a click outside it.

### 7.4 Composer (`composer :6471`)

- **Focus:** an accent border on `text_editor::Status::Focused` (`:6496`), plus
  a border-motion fade.
- **Send button:**
  - dim and disable it when the draft is empty and no attachment is pending;
  - while `sending_attachment`, swap the icon for a spinning `Loader` (rotation
    via `shift`; or just pulse the alpha);
  - block a double send.
- **Recording:** replace the static "● recording" (`:6529`) with a pulsing red dot
  plus an elapsed `0:07` timer in mono.
- **Reply bar:**
  - ellipsize the excerpt (`:6645`);
  - show a 32 px thumbnail when replying to media;
  - clicking it scrolls to the original (§7.5).
- **`/` and @/# lists:**
  - give them a selected row, arrow keys and Tab/Enter (§3.3);
  - unify their max widths, which are 520 and 420 today (`:6561`, `:6579`);
  - use `l.rounding`.
- **Disabled state:** when the chat is read-only or the network is offline, show
  a muted one-line explanation in place of the editor ("You can't send messages
  here", "Discord is offline, reconnecting…").
- **Hint:** hide the "Enter send" hint below about 700 px wide.

### 7.5 Scrolling

The timeline scrollable (`:6402-6409`) has **no `Id`**, so the app can't scroll
it. Give it `.id(TIMELINE_ID)`, then:

- **Track `at_bottom`** from `on_scroll` (`absolute_offset_reversed().y < 4`).
- **Jump to latest:** when not at the bottom, float a "↓ 3 new" pill at the
  bottom-centre of the timeline. It fades in. Clicking it, or sending a message,
  does `scrollable::snap_to_end(TIMELINE_ID)`.
- **Unread divider:** an accent hline with "NEW" in mono before the first unread
  message. The unread counts already exist (`mesh_dm.rs:629-637`). It stays
  until you leave the chat.
- **Loading older** (`TimelineScrolled` `< 300` → `chats::older`,
  `mesh_dm::older`): show a top row with a skeleton or "Loading older…". When
  there are no more pages (`int_history.more`, `mesh_pages.more`), show
  "Beginning of #channel", Discord-style. Matrix has no older paging at all;
  note that, but don't build it here.
- **Scroll to reply:** clicking a quote block (`quote_block :7634`) scrolls to the
  original message when it's loaded, and flashes it with an accent veil fade.

### 7.6 Media and skeletons

- Add a `ui::skeleton(w, h, p, l, now)` helper: a `surface_alt` block, radius
  `control_radius()`, alpha pulsing 0.5↔0.8 on the layers loop. When motion is
  off it is static. Use it for:
  - images and video posters while loading;
  - avatars without a picture yet (instead of initials flashing to a photo);
  - the member list;
  - timeline loading.
- **Images** (`image_figure :7938`):
  - With unknown dimensions the image falls back to 440×220 (`:7951`) and then
    jumps. Reserve a square box `min(320, BUBBLE_MAX)` instead.
  - Fade in on load (§1.8).
  - Don't show the caption for stickers.
- **Video** (`video_figure :8001`): the poster placeholder is an empty `Space`
  (`:8018`). Use a skeleton, and give the ▶ badge a hover state. "Click to
  play" opens an external player; say so ("Opens in your player").
- **Voice** (`voice_player :8055`):
  - The waveform is text glyphs at mono 16, which depend on the font and have
    uneven widths. Draw it with `canvas`: 32 rounded bars, played bars in
    accent, the playhead interpolated within a bar, not stepped.
  - Loading shows `…`; use a skeleton bar row.
- **Files** (`file_figure :8140`):
  - pick the icon by MIME type (§2.4);
  - "tap to open" (`:8148`) is mobile wording, so make it "Click to open";
  - ellipsize long names (`:8147`, `:7977`).
- **Lightbox** (`lightbox_view :5168`):
  - Today a click anywhere closes it, including on the image itself. Close it
    only from the scrim or ✕.
  - Add the windows pop-in.
  - Add ←/→ for the previous and next image in the chat, and Ctrl+S / a button
    to save.
  - Fit-to-screen and 1:1 toggle on double-click.
  - Show a skeleton while loading full size, not "loading…" text.
- **Link cards** (`card_view :7396`): a 3 px accent edge (fine), radius
  `control_radius()`. Integration embed images are separate rows; render them
  inside the card when they belong to it.
- **Drop overlay** (`:5004`): already good. Add a scrim fade and make the
  dashed-look border pulse gently.

---

## 8. Settings

**Shell** (`settings_shell :8332`)

- Pin `page_header` above the page's `scrollable` (`settings_page :8554`). Today
  it scrolls away with the content.
- Swap pages with fade motion: content veil 1→0, plus a 6 px slide up.
- `settings_nav :8443`:
  - "Friends" (`:8491-8495`) isn't an `item()`, so it uses different padding
    and has no accent bar. Make it a normal item with a ↗ icon, since it opens a
    dialog.
  - The selected item's accent bar slides between items under motion.

**Rice** (`rice_page :8573`)

- It's a single very long scroll. Split it into headed sections with jump links
  in the nav (sub-items under Rice): **Theme · Layout · Motion · Background ·
  Messages**.
- "Show platform tags" help says "mx / dc" (`:8748`). Say "mx · dc · wa…", or
  list the actual linked networks.
- Remove the dead "Share to #rice-showcase" `not_yet` (`:9228`).

**Privacy** (`:8517-8549`)

- It's built inline in `settings_page`. Move it into its own `privacy_page`, use
  `switch_row`s, and fix the subtitle (it covers IP and link previews, not only
  keys).

**Voice & audio** (`voice_page :9245`)

- There's an echo cancellation switch (`:9434`) and also the footer line "Aflos
  calls have no echo cancellation yet" (`:9277`). They contradict each other;
  remove the stale line.
- Remove the leftover built-in-Discord copy (`:9251-9257`).
- Add `heading`s: Devices, Processing, Quality, Plugins, Keys.
- Give the mic test a live level meter: a 4 px bar lerped smoothly, not stepped.

**Plugins** (`fx_ui.rs`)

- Each row has 8 controls (`:329-346`). Move them to a two-line row: name + on/off
  on top, then the knobs under it.
- Put a confirm on Remove.

**Keybinds** (`keybinds_page :9503`)

- It says "Rebinding isn't supported yet" (`:9527`), but push-to-talk and mute
  *are* rebindable on the Voice page (`hotkeys.rs:340`). Move them here, and list
  every shortcut: Ctrl+K, Alt+1..9, Esc, the new pane keys and the message keys.

**Update footer** (`:8376`)

- Use `ui::mono` for the failure text (`:8418`).
- Show download progress as a thin accent bar.

---

## 9. Sign-in and onboarding (`mesh_ui.rs`, `accounts.rs`)

- **Engine starting** (`mesh_ui.rs:1168`): it's static text. Show the logo with a
  breathing pulse (layers loop) plus "Starting…". If mesh-node is missing, show
  why and what to do, not an infinite wait.
- **Create, step 1** (`:1242`):
  - add one line saying what Aflos is;
  - a show-password eye toggle;
  - a caps-lock hint;
  - the reason the Continue button is disabled, shown under it (`can_continue
    :957` is silent today; `hint :1050` covers only some cases).
- **Errors** (`:1269`) are pushed at the bottom of the card. Put each one under
  the field that caused it.
- **Unlock:**
  - "Locked out? Start over…" is an accent link right under Unlock (`:1196`), so
    it's easy to misclick. Make it muted and move it lower.
  - Start-over delete (`:1170`) should use `danger_button`, aligned with
    `submit`.
- **Restore** (`:1198`): add a file-type hint, and show "none chosen" as a muted
  placeholder in a file field.
- **Link** (`:1233`):
  - add a code input mask;
  - show the code's expiry, which the other side already shows (`:1386-1389`).
- **Identity "manage"** (`:1282`) is a 380 px column of 9 sections. Give it
  section headings and anchors. Change:
  - "Log out" (`:1437`) from primary to flat;
  - "Remove device" (`:1374`) to need a confirm.
- **Accounts** (`accounts.rs:179`):
  - make the whole connected row clickable, not only "⋯" (`:217`, `:267`);
  - the Sync step's `switch_row`s have empty subtitles (`:600`);
  - "Coming soon" cards (`:408`) should not open full panels. Show a `tip`
    instead.
- **Moving between steps:** fade motion between onboarding steps, and the step
  bar (`accounts::progress :464`) fills with a width lerp.

---

## 10. Integrations: Discord and WhatsApp

Both are installed locally as external binaries (`aflos.discord`,
`aflos.whatsapp`, protocol 1). Everything they show is drawn by host code in
`integrations.rs` and `integrations/*.rs`, so every fix lives here and needs no
integration rebuild.

**One status vocabulary.** The same state is worded four different ways today:

| State | Panel `panel.rs:33-39` | Accounts `accounts.rs:240-245` | Installed list `page.rs:119` | Rail tooltip `integrations.rs:985` |
|---|---|---|---|---|
| online | ● connected | ● synced | on | — |
| signed out | signed out | ▲ sign in | on | not signed in |
| connecting | connecting… / ▲ offline | … connecting | on | not signed in (**wrong**) |

Make one `integrations::status_label(state) -> (dot_color, &str)` returning
**connected · connecting… · offline · sign in needed · turned off**, and use it
in all four places. The Accounts row subtitle for integrations is just
"integration" (`accounts.rs:262`); show `name · account` like the native rows.

**Install page** (`integrations/page.rs`)

- Use `page_header`, not its own 22/13 header (`:31-37`). Drop `max_width(720)`
  (`:163`), or apply it consistently to all pages.
- Hide the "Official" list while `OFFICIAL` is empty (`install.rs:237`).
- Each installed row gets the live status chip plus an **Open** button that goes
  to its Accounts panel.
- The busy state "Fetching…" gets a progress bar.
- The success or failure note (`:81-87`) becomes a toast.
- `flat_button_style` must show disabled while busy ("Choose a zip…" `:75`).

**Sign-in panel** (`integrations/panel.rs:252`)

- **WhatsApp QR:**
  - numbered steps: 1 Open WhatsApp on your phone · 2 Settings → Linked devices ·
    3 Link a device · 4 Scan this code;
  - the QR sits in a `rounding` card with a quiet-zone border;
  - when the code refreshes, cross-fade it (fade motion) and say "Code
    refreshed";
  - on success, the QR scales out and a ✓ pops in (overshot curve), then it
    moves on to the Accounts panel.
  - A "Link with phone number instead" option goes here **only if** the
    integration protocol offers it. Check `aflos-integration` before adding it,
    and don't invent protocol.
- **Discord (Web):** after the browser opens, show "Waiting for you to finish in
  the browser…" with a pulse, and a "Reopen browser" link.
- **Waiting states** (`:269-273`): replace the static text with the pulsing
  skeleton or spinner.
- **Code / form submit:** busy-disable it while in flight.
- **`SignIn::Failed`** (`:354`): add a **Retry** button next to the error.
- Reuse the native step bar (`accounts::progress`) so integrations feel the same
  as native networks.

**Per-integration settings** (`panel.rs:150`)

- Today it's a `toggler`, custom pill buttons (`:170-195`) and a bare
  `text_input`. Switch to `switch_row`, `ui::segmented`, and `setting_line` +
  input + Save, with a "Saved" toast.

**Servers / sections** (`integrations.rs:972`, `integrations/panes.rs`)

- The rail tiles are fine. They get the rail hover and pressed states and the
  workspace slide.
- Joining is offered twice: the rail "+" (`integrations.rs:1008`) and a "join by
  link" input in `section_pane` (`panes.rs:170-177`). Keep the rail one, and
  make the pane one a small link to it.
- Before the section syncs, the header shows an empty name and "0 chats"
  (`panes.rs:98-99`). Show a skeleton header and rows.
- Typing in a section shows as an indented mono line under the row (`:144-148`).
  Show three small pulsing dots on the row's right instead, matching the chat's
  typing dots.
- Channel categories get chevron icons, and collapse with a height lerp
  (layers).

**Members**: see §6. Discord dnd is red, idle is warning, and offline sits at
60%.

**Calls** (`integrations/calls.rs`)

- `call_bar`, `voice_bar` and `ring_bar` each have their own labels and button
  styles. Unify them into one call bar: who, network tag, timer, then icon
  buttons with `tip`s.
- The ring bar gets the pulsing ring and slides in.
- Voice-channel participants get the speaking-ring fade.

**Crash / safe / moved / rescue dialogs** (`page.rs:275-420`):

- move them onto `ui::modal` (fixing the click-through);
- make Keep primary, and Remove a danger button with a confirm;
- keep only one scrim when they stack over a session overlay.

---

## 11. Real bugs found during the audit (fix them even if you skip the polish)

1. **Overlay scrims let clicks through** to the shell: add_friend, join, create,
   form, the person menu, the card, link_dialog and every
   `integrations/page.rs` dialog. The palettes let hover and scroll through.
   See §3.2.
2. **"More…" on the person card** never shows its menu (`people.rs:353`). See
   §3.1.
3. **Ctrl+K and async forms open hidden overlays** that appear later. See §3.1.
4. **Esc doesn't close** `form` or the profile link and confirm dialogs. See
   §3.1.
5. **Side pane shows the previous chat** after switching chats (`:3680-3691`).
   See §6.
6. **Closed built-in rail folders hide mentions** (count 0, `:5635`). See §6.
7. **Clicking inside a pane doesn't focus it** (`mouse_area` capture). See §6.
8. **Status messages are invisible** in Settings, on Home and in calls, and
   successes show in red. See §5.
9. **`export_toml` drops the bubble settings** (`theme.rs:565`). See §1.2.
10. **The network-tags setting is ignored** in `web_chat_row` and `section_pane`.
    See §6.
11. **The integration rail tooltip says "not signed in"** while it's connecting
    (`integrations.rs:985`). See §10.
12. **The rain clock drifts** when ticks are late (`:3321`). See §1.5.
13. **The hover bar and reaction picker are duplicated** across the parts of one
    integration message. See §7.2.

---

## 12. Phases (one PR each, in this order)

| # | Phase | Contains | Done when |
|---|---|---|---|
| 1 | **Bugs** | §11 items 1–13, using the minimal fix where §3.1's full `Overlay` enum is too big for this PR | each bug reproduced before and gone after; `cargo test` passes |
| 2 | **Tokens + primitives** | §2: type scale, radii, spacing, width consts, palette tokens, all four button states, focus borders, `switch_row` disabled, `segmented`, `setting_line`, `danger_button`, icons | no hardcoded radius or size left in `ui.rs`; grep shows no `☑`/`☐`/`toggler(`/`checkbox(` in `src/` |
| 3 | **Overlays + tooltips + toasts** | §3, §4, §5 | one `Overlay` slot; every overlay through `ui::modal`; every tooltip through `ui::tip`; no `session.status` left |
| 4 | **Motion core** | §1.2–1.7: config, hyprland.conf parsing + tests, clock, `motion.rs` (`Curve`, `progress`, `shift`), Settings rows | toggling Motion off removes every frame subscription (check with a log in `Message::Frame`) |
| 5 | **Motion wiring** | §1.8, one row at a time; modals and pane border first | each row in §1.8 visibly animates, and renders identically with motion off |
| 6 | **Shell + chat polish** | §6, §7 | the §13 checklist for those screens |
| 7 | **Settings, onboarding, integrations** | §8, §9, §10 | the §13 checklist for those screens |

## 13. Acceptance checklist (run it in the real app)

- [ ] Tab through every screen. Every input shows an accent focus border, and
      Esc closes the topmost thing, one layer at a time.
- [ ] Hover, press and release every kind of button. Each state is visible, and
      hover differs from selected.
- [ ] Every icon-only button shows a styled tooltip after about 450 ms, and no
      tooltip draws without a background.
- [ ] With a modal open, clicking, hovering and scrolling the area behind it
      does nothing.
- [ ] Toasts appear in Settings, on Home and during a call, coloured by kind.
- [ ] With Motion **on**:
  - [ ] modals pop in with overshoot;
  - [ ] space switches slide in the direction of travel;
  - [ ] pane borders fade to the accent;
  - [ ] side panes grow in;
  - [ ] new live messages rise in, but history and chat switches don't animate;
  - [ ] typing dots pulse.
- [ ] With Motion **off**, every screen renders exactly as before the motion
      work, and the app is idle when nothing happens (no `Frame` messages).
- [ ] With a hyprland.conf containing a custom bezier and
      `animations { enabled = 0 }`, Aflos follows it, and "Follow
      hyprland.conf" off restores the Aflos defaults.
- [ ] Animation speed at 25% and 200% both look right, and nothing stalls while
      dragging or minimizing the window.
- [ ] At 800 px and 1100 px wide, the side panes open as drawers and nothing
      overflows. Long names are ellipsized everywhere.
- [ ] WhatsApp QR link, Discord web sign-in, integration crash, safe mode and
      rescue all show the new states, and Retry works.
