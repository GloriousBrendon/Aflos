//! Aflos calls in the app (SPEC-calls C9): the call button on an Aflos DM, a
//! call bar like the other networks' (ringing, in call, mute, deafen, hang
//! up), voice channels in a Space's pane, and the ring. The audio runs in
//! `mesh-node`; this only sends its commands and shows its `meshCall` and
//! `meshVoice`. No ID or name is logged.

use super::*;
use iced::widget::{column, row};

#[derive(Debug, Clone)]
pub(crate) enum Msg {
    /// Calls a friend, by ID.
    Start(String),
    Answer,
    /// Hangs up, declines, or leaves a voice channel.
    Hangup,
    Mute,
    Deafen,
    /// Joins a voice channel: its Space and channel.
    Join(String, String),
    /// Push-to-talk switched on or off in settings.
    PttSetting(bool),
    /// Its key, pressed or let go.
    Ptt(bool),
    /// The input volume slider moved (percent); let go: save it.
    Gain(u32),
    GainSaved,
    /// A switch, the sensitivity or the output volume changed: sent at once,
    /// and kept if `true` (a switch); a slider is kept when let go
    /// (`AudioSaved`).
    Audio(mesh_ui::AudioPrefs, bool),
    AudioSaved,
    /// The mic test: `None` stops it, `Some(hear)` starts it.
    MicTest(Option<bool>),
    /// One person's volume moved (their ID, percent); let go: save it.
    PersonVolume(String, u32),
    PersonVolumeSaved,
    /// Our camera on or off (SPEC-video).
    Camera,
    /// Share (opening the picker) or stop sharing.
    Screen,
    SharePick(String),
    ShareCancel,
    /// The picker's frame rate: 15 or 30.
    ShareFps(u32),
    /// The picker's sound switch: with the share's sound, or without.
    ShareSound(bool),
    /// Watch someone's `camera` or `screen` (their ID), or stop.
    Watch(String, String, bool),
    /// The soundboard (PLAN-video Task 7): open or close it; add a clip
    /// (the file dialog, then its path); remove or play one.
    Board,
    SoundAdd,
    SoundAdded(String),
    SoundRemove(usize),
    SoundPlay(usize),
}

/// Aflos call tiles' ids in `App::video` start with this.
pub(crate) const TILE: &str = "mesh-";

/// The engine's push-to-talk mode for what's set and held.
fn ptt_mode(mesh: &mesh_ui::Mesh) -> &'static str {
    match (mesh.ptt, mesh.ptt_down) {
        (false, _) => "off",
        (true, false) => "up",
        (true, true) => "down",
    }
}

/// The microphone and speakers picked in settings, `""` for the default.
fn devices(state: &App) -> (String, String) {
    let pick = |s: &str| {
        if s == DEFAULT_DEVICE {
            String::new()
        } else {
            s.to_string()
        }
    };
    match &state.screen {
        Screen::LoggedIn(session) => (
            pick(&session.selected_input),
            pick(&session.selected_output),
        ),
        _ => (String::new(), String::new()),
    }
}

pub(crate) fn update(state: &mut App, msg: Msg) -> Task<Message> {
    let Some(node) = state.mesh.node.clone() else {
        return Task::none();
    };
    let call = state.mesh.call.as_ref();
    let with_devices = |state: &App| {
        let (input, output) = devices(state);
        node.call_devices(&input, &output);
        node.call_ptt(ptt_mode(&state.mesh));
        node.call_gain(state.mesh.input_volume);
        node.call_audio(&state.mesh.audio.json());
        crate::fx_ui::send(state);
        for (id, percent) in &state.mesh.person_volumes {
            node.call_volume(id, *percent);
        }
    };
    match msg {
        Msg::Start(friend) => {
            with_devices(state);
            node.call_start(&friend);
        }
        Msg::Answer => {
            with_devices(state);
            node.call_answer();
        }
        Msg::Hangup => node.call_hangup(),
        Msg::Mute => node.call_mute(!call.is_some_and(|c| c.muted)),
        Msg::Deafen => node.call_deafen(!call.is_some_and(|c| c.deafened)),
        Msg::Join(space, channel) => {
            with_devices(state);
            node.voice_join(&space, &channel);
        }
        Msg::PttSetting(on) => {
            (state.mesh.ptt, state.mesh.ptt_down) = (on, false);
            persist(|c| c.push_to_talk = on);
            node.call_ptt(ptt_mode(&state.mesh));
        }
        // Repeats and the key with push-to-talk off change nothing.
        Msg::Ptt(down) if state.mesh.ptt && state.mesh.ptt_down != down => {
            state.mesh.ptt_down = down;
            node.call_ptt(ptt_mode(&state.mesh));
        }
        Msg::Ptt(_) => {}
        Msg::Gain(percent) => {
            state.mesh.input_volume = percent;
            node.call_gain(percent);
        }
        Msg::GainSaved => {
            let percent = state.mesh.input_volume;
            persist(|c| c.input_volume = Some(percent));
        }
        Msg::Audio(prefs, save) => {
            state.mesh.audio = prefs;
            node.call_audio(&prefs.json());
            if save {
                persist(|c| prefs.save(c));
            }
        }
        Msg::AudioSaved => {
            let prefs = state.mesh.audio;
            persist(|c| prefs.save(c));
        }
        Msg::MicTest(test) => {
            // The test uses the current settings, as a call would.
            with_devices(state);
            node.audio_test(test.is_some(), test == Some(true));
            state.mesh.mic_test = test;
            if test.is_none() {
                state.mesh.level = None;
            }
        }
        Msg::PersonVolume(id, percent) => {
            node.call_volume(&id, percent);
            state.mesh.person_volumes.insert(id, percent.min(200));
        }
        Msg::PersonVolumeSaved => {
            let volumes = state.mesh.person_volumes.clone();
            persist(|c| c.person_volumes = volumes);
        }
        Msg::Camera => {
            let on = !call.is_some_and(|c| c.camera);
            node.call_camera(on, "");
        }
        Msg::Screen => {
            if call.is_some_and(|c| c.screen) {
                node.call_screen(None, 0, false);
            } else {
                state.mesh.share = Some(Vec::new());
                node.video_sources();
            }
        }
        Msg::SharePick(source) => {
            state.mesh.share = None;
            node.call_screen(Some(&source), share_fps(&state.mesh), !state.mesh.share_quiet);
        }
        Msg::ShareCancel => state.mesh.share = None,
        Msg::ShareFps(fps) => state.mesh.share_fps = fps,
        Msg::ShareSound(on) => state.mesh.share_quiet = !on,
        Msg::Board => state.mesh.board_open = !state.mesh.board_open,
        Msg::SoundAdd => {
            return Task::perform(
                async {
                    let file = rfd::AsyncFileDialog::new()
                        .add_filter("Sounds", &["ogg", "opus", "oga", "mp3", "flac"])
                        .pick_file()
                        .await?;
                    Some(file.path().to_string_lossy().into_owned())
                },
                |path| path.map_or(Message::Noop, |p| Message::MeshCall(Msg::SoundAdded(p))),
            );
        }
        Msg::SoundAdded(path) => {
            if !state.mesh.soundboard.contains(&path) {
                state.mesh.soundboard.push(path);
                let board = state.mesh.soundboard.clone();
                persist(|c| c.soundboard = board);
            }
        }
        Msg::SoundRemove(i) => {
            if i < state.mesh.soundboard.len() {
                state.mesh.soundboard.remove(i);
                let board = state.mesh.soundboard.clone();
                persist(|c| c.soundboard = board);
            }
        }
        Msg::SoundPlay(i) => {
            if let Some(path) = state.mesh.soundboard.get(i) {
                node.call_sound(path, 100);
            }
        }
        Msg::Watch(who, track, on) => {
            node.call_watch(&who, &track, on);
            if !on {
                state.video.remove(&tile_id(&who, &track));
            }
        }
    }
    Task::none()
}

/// Whether the call's video fills the chat pane (the tiles' own toggle).
pub(crate) fn big(state: &App) -> bool {
    state.video_big && state.video.keys().any(|id| id.starts_with(TILE))
}

/// The frame rate a screen share goes at: 15 unless 30 was picked (V6).
fn share_fps(mesh: &mesh_ui::Mesh) -> u32 {
    if mesh.share_fps == 30 { 30 } else { 15 }
}

/// A watched track's tile id: `mesh-<id>`, or `mesh-<id>:screen`.
fn tile_id(who: &str, track: &str) -> String {
    if track == "screen" {
        format!("{TILE}{who}:screen")
    } else {
        format!("{TILE}{who}")
    }
}

/// A `meshVideo`, `meshVideoEnded` or `meshVideoSources`.
pub(crate) fn video_event(state: &mut App, event: mesh::Event) {
    use base64::Engine as _;
    let b64 = base64::engine::general_purpose::STANDARD;
    match event {
        mesh::Event::Video { track, local, jpeg } => {
            let Some(frame) = (b64.decode(jpeg).ok())
                .and_then(|b| image::load_from_memory_with_format(&b, image::ImageFormat::Jpeg).ok())
                .map(|i| i.into_rgba8())
            else {
                return;
            };
            let (w, h) = frame.dimensions();
            let label = tile_label(state, &track);
            let tile = VideoTile {
                frame: iced::widget::image::Handle::from_rgba(w, h, frame.into_raw()),
                local,
                at: std::time::Instant::now(),
                label,
            };
            state.video.insert(format!("{TILE}{track}"), tile);
        }
        mesh::Event::VideoEnded { track } => drop(state.video.remove(&format!("{TILE}{track}"))),
        mesh::Event::VideoSources { screens, .. } => {
            if state.mesh.share.is_some() {
                let choices = screens.iter().map(|s| ShareChoice {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    screen: s.kind == "screen",
                    thumbnail: b64.decode(&s.thumbnail).ok().map(iced::widget::image::Handle::from_bytes),
                });
                state.mesh.share = Some(choices.collect());
            }
        }
        _ => {}
    }
}

/// Whose a tile is: their name, or "<name>'s screen"; ours, our screen only.
fn tile_label(state: &App, track: &str) -> Option<String> {
    let (who, screen) = match track.strip_suffix(":screen") {
        Some(who) => (who, true),
        None => (track, false),
    };
    if who == "me" {
        return screen.then(|| "Your screen".to_string());
    }
    let space = (state.mesh.call.as_ref())
        .and_then(|c| c.space.as_ref())
        .and_then(|s| state.mesh.spaces.iter().find(|x| x.id == *s));
    let name = crate::mesh_spaces::name_in(&state.mesh, space, who);
    Some(if screen { format!("{name}'s screen") } else { name })
}

/// What to tell someone about how a call ended; nothing for a plain end.
fn ended_note(outcome: &str) -> Option<&'static str> {
    match outcome {
        "declined" => Some("The call was declined."),
        "missed" => Some("No answer."),
        "unreachable" => Some("They aren't reachable right now; they'll see a missed call."),
        "update" => Some("They need to update Aflos to take calls."),
        "lost" => Some("The call dropped."),
        "removed" => Some("You're no longer in that voice channel."),
        _ => None,
    }
}

/// A `meshCall`: kept while the call's on, gone when it ends.
pub(crate) fn event(state: &mut App, call: mesh::Call) -> Task<Message> {
    let was_ringing = state
        .mesh
        .call
        .as_ref()
        .is_some_and(|c| c.state == "ringing");
    if call.state == "ended" {
        state.mesh.call = None;
        state.mesh.share = None;
        state.video.retain(|id, _| !id.starts_with(TILE));
        if let (Some(note), Screen::LoggedIn(session)) = (
            call.outcome.as_deref().and_then(ended_note),
            &mut state.screen,
        ) {
            session.toast(crate::ToastKind::Info, note.to_string());
        }
    } else {
        if call.state == "ringing" && !was_ringing {
            notify(
                format!("{} is calling", state.mesh.name_of(&call.with)),
                "Aflos call".to_string(),
            );
        }
        state.mesh.call = Some(call);
    }
    sync_ringer(state);
    Task::none()
}

/// The ring for an Aflos call: theirs ringing us, or ours ringing them.
pub(crate) fn ring(state: &App) -> Option<sounds::Sound> {
    match state.mesh.call.as_ref().map(|c| c.state.as_str()) {
        Some("ringing") => Some(sounds::Sound::Ring(Network::Mesh)),
        Some("calling") => Some(sounds::Sound::Ringback),
        _ => None,
    }
}

/// The call bar, while an Aflos call is on.
pub(crate) fn bar(state: &App) -> Option<Element<'_, Message>> {
    let call = state.mesh.call.as_ref()?;
    let (p, l) = (&state.palette, &state.layout);
    let voice = call.space.as_ref().zip(call.channel.as_ref());
    let title = match voice {
        Some((s, c)) => {
            let space = state.mesh.spaces.iter().find(|x| x.id == *s);
            let channel = space.and_then(|x| x.channels.iter().find(|ch| ch.id == *c));
            format!(
                "🔊 {} · {}",
                channel.map_or("voice", |ch| ch.name.as_str()),
                space.map_or("Space", |x| x.name.as_str())
            )
        }
        None => state.mesh.name_of(&call.with),
    };
    let status = match call.state.as_str() {
        "calling" => "Ringing…".to_string(),
        "ringing" => "is calling you".to_string(),
        // A DM call names its path (P8); a voice channel has many.
        _ if call.speaking.is_empty() => match voice
            .is_none()
            .then(|| state.mesh.path_to(&call.with))
            .flatten()
        {
            Some(path) => format!("In call · {path}"),
            None => "In call".to_string(),
        },
        _ => {
            let space = voice.and_then(|(s, _)| state.mesh.spaces.iter().find(|x| x.id == *s));
            let names: Vec<String> = call
                .speaking
                .iter()
                .map(|id| crate::mesh_spaces::name_in(&state.mesh, space, id))
                .collect();
            format!("In call · {} speaking", names.join(", "))
        }
    };
    let act = |msg: Msg| Message::MeshCall(msg);
    let mut controls = row![].spacing(8).align_y(iced::Alignment::Center);
    // A DM call: the friend's volume for us (SPEC-audio A6).
    if voice.is_none() && call.state == "live" {
        controls = controls.push(volume_slider(&state.mesh, &call.with, 110.0));
    }
    if call.state == "ringing" {
        controls = controls
            .push(
                ui::primary_button(text("Accept").size(ui::T_UI), None, p, l)
                    .on_press(act(Msg::Answer))
                    .padding(8),
            )
            .push(
                ui::danger_button(text("Decline").size(ui::T_UI), None, p, l)
                    .on_press(act(Msg::Hangup))
                    .padding(8),
            );
    } else {
        let mic = if call.muted {
            ui::Icon::MicOff
        } else {
            ui::Icon::Mic
        };
        let ears = if call.deafened {
            ui::Icon::HeadphoneOff
        } else {
            ui::Icon::Headphones
        };
        controls = controls
            .push(ui::icon_button_tip(mic, Some(act(Msg::Mute)), call.muted, if call.muted { "Unmute" } else { "Mute" }, iced::widget::tooltip::Position::Top, p, l))
            .push(ui::icon_button_tip(
                ears,
                Some(act(Msg::Deafen)),
                call.deafened,
                if call.deafened { "Undeafen" } else { "Deafen" },
                iced::widget::tooltip::Position::Top,
                p,
                l,
            ))
            .push(ui::icon_button_tip(
                if call.camera { ui::Icon::Video } else { ui::Icon::VideoOff },
                Some(act(Msg::Camera)),
                !call.camera,
                if !call.camera { "Turn your camera on" } else { "Turn your camera off" },
                iced::widget::tooltip::Position::Top,
                p,
                l,
            ))
            .push(ui::icon_button_tip(
                if call.screen { ui::Icon::ScreenShare } else { ui::Icon::ScreenShareOff },
                Some(act(Msg::Screen)),
                !call.screen,
                if !call.screen { "Share your screen" } else { "Stop sharing" },
                iced::widget::tooltip::Position::Top,
                p,
                l,
            ))
            .push(ui::icon_button_tip(
                ui::Icon::Voice,
                Some(act(Msg::Board)),
                state.mesh.board_open,
                "Soundboard",
                iced::widget::tooltip::Position::Top,
                p,
                l,
            ))
            .push(ui::icon_button_tip(
                ui::Icon::PhoneOff,
                Some(act(Msg::Hangup)),
                true,
                "Hang up",
                iced::widget::tooltip::Position::Top,
                p,
                l,
            ));
    }
    // A DM call shows the friend's face (SPEC-profile); a voice channel the phone.
    let lead: Element<'_, Message> = match voice {
        None => crate::people::on_right(
            crate::profile_ui::face(state, &call.with, &title, 24.0),
            crate::people::Person::Mesh(call.with.clone()),
            l,
        ),
        Some(_) => ui::icon(ui::Icon::Phone, 17.0, p.accent()),
    };
    let mut body = column![
        row![
            lead,
            ui::mono_bold(Network::Mesh.tag(), 12.0, net_color(Network::Mesh, p)),
            text(title).size(ui::T_LG).color(p.text_bright()),
            text(status)
                .size(ui::T_UI)
                .color(p.text_muted())
                .width(Length::Fill),
            controls,
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center),
    ]
    .spacing(8);
    // The soundboard: a clip plays into the call; × takes it off the board.
    if state.mesh.board_open && call.state != "ringing" {
        let mut board = row![ui::mono("SOUNDBOARD", 11.0, p.text_muted())].spacing(6).align_y(iced::Alignment::Center);
        for (i, path) in state.mesh.soundboard.iter().enumerate() {
            let name = std::path::Path::new(path).file_stem().map_or_else(|| path.clone(), |s| s.to_string_lossy().into_owned());
            board = board
                .push(button(text(name).size(12)).on_press(act(Msg::SoundPlay(i))).padding([4, 10]).style(flat_button_style(p, l)))
                .push(button(text("×").size(12).color(p.text_muted())).on_press(act(Msg::SoundRemove(i))).padding([4, 6]).style(flat_button_style(p, l)));
        }
        board = board.push(button(text("Add sound…").size(12)).on_press(act(Msg::SoundAdd)).padding([4, 10]).style(flat_button_style(p, l)));
        body = body.push(board.wrap());
    }
    // What the others offer: watch to receive (SPEC-video V4).
    if !call.videos.is_empty() {
        let space = voice.and_then(|(s, _)| state.mesh.spaces.iter().find(|x| x.id == *s));
        let mut offers = row![].spacing(8).align_y(iced::Alignment::Center);
        for offer in &call.videos {
            let name = crate::mesh_spaces::name_in(&state.mesh, space, &offer.who);
            let what = if offer.track == "screen" { format!("{name}'s screen") } else { format!("{name}'s camera") };
            let (label, msg) = match (offer.watching, offer.full) {
                (true, _) => (format!("Stop watching {what}"), Some(act(Msg::Watch(offer.who.clone(), offer.track.clone(), false)))),
                (false, true) => (format!("{what}: full"), None),
                (false, false) => (format!("Watch {what}"), Some(act(Msg::Watch(offer.who.clone(), offer.track.clone(), true)))),
            };
            offers = offers.push(button(text(label).size(12)).on_press_maybe(msg).padding([4, 10]).style(flat_button_style(p, l)));
        }
        body = body.push(offers);
    }
    if let Some(choices) = &state.mesh.share {
        let fps = share_fps(&state.mesh);
        let rate = row![
            ui::mono("FRAME RATE", 11.0, p.text_muted()),
            button(text("15 fps").size(12)).on_press(act(Msg::ShareFps(15))).padding([4, 10]).style(flat_button_style(p, l)),
            button(text("30 fps").size(12)).on_press(act(Msg::ShareFps(30))).padding([4, 10]).style(flat_button_style(p, l)),
            ui::mono(if fps == 30 { "1080p30" } else { "1080p15" }, 11.0, p.accent()),
            button(text(if state.mesh.share_quiet { "Sound: off" } else { "Sound: on" }).size(12))
                .on_press(act(Msg::ShareSound(state.mesh.share_quiet)))
                .padding([4, 10])
                .style(flat_button_style(p, l)),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center);
        body = body.push(rate).push(crate::share_picker(
            choices,
            |id| Message::MeshCall(Msg::SharePick(id)),
            act(Msg::ShareCancel),
            p,
            l,
        ));
    }
    let tiles = state.video.iter().filter(|(id, _)| id.starts_with(TILE)).map(|(_, t)| t);
    if let Some(tiles) = video_tiles(tiles, big(state), p, l) {
        body = body.push(tiles);
    }
    let bar = container(body)
    .height(fill_if(big(state)))
    .padding([8, 12])
    .style({
        let (surface, border) = (p.surface_alt(), p.border());
        move |_| container::Style {
            background: Some(surface.into()),
            border: iced::border::rounded(l.rounding).color(border).width(1),
            ..container::Style::default()
        }
    });
    Some(bar.into())
}

/// `id`'s volume for us, 0 to 200%, kept per ID (SPEC-audio A6).
pub(crate) fn volume_slider<'a>(mesh: &mesh_ui::Mesh, id: &str, width: f32) -> Element<'a, Message> {
    let id = id.to_owned();
    let at = mesh.person_volumes.get(&id).copied().unwrap_or(100);
    iced::widget::slider(0.0..=200.0, at as f32, move |v| {
        Message::MeshCall(Msg::PersonVolume(id.clone(), v.round() as u32))
    })
    .step(5.0_f32)
    .on_release(Message::MeshCall(Msg::PersonVolumeSaved))
    .width(width)
    .into()
}

/// A voice channel in a Space's pane: join on click, and who's in it.
pub(crate) fn voice_row<'a>(
    mesh: &'a mesh_ui::Mesh,
    space: &'a mesh::Space,
    channel: &'a mesh::SpaceChannel,
    p: &'a theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let here = mesh
        .call
        .as_ref()
        .is_some_and(|c| c.channel.as_deref() == Some(channel.id.as_str()));
    let color = if here { p.text_bright() } else { p.text() };
    let label = row![
        ui::icon(ui::Icon::Headphones, 14.0, p.text_muted()),
        ui::sans(channel.name.clone(), 14.0, Weight::Normal, color).width(Length::Fill),
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center);
    let join = (!here).then(|| Message::MeshCall(Msg::Join(space.id.clone(), channel.id.clone())));
    let mut col = iced::widget::column![
        ui::row_button(label, join.unwrap_or(Message::Noop), here, p, l).padding(iced::Padding {
            top: 6.0,
            right: 8.0,
            bottom: 6.0,
            left: 10.0
        })
    ];
    let people = mesh.voice.get(&(space.id.clone(), channel.id.clone()));
    for id in people.into_iter().flatten() {
        let speaking = mesh
            .call
            .as_ref()
            .is_some_and(|c| here && c.speaking.contains(id));
        let dot = if speaking {
            p.success()
        } else {
            p.text_muted()
        };
        let mut who = row![
            ui::swatch(dot, 6.0, 6.0, 3.0),
            ui::sans(
                crate::mesh_spaces::name_in(mesh, Some(space), id),
                12.0,
                Weight::Normal,
                p.text()
            )
        ];
        // Their volume for us, while we're in the channel with them (A6).
        if here && mesh.my_id().as_deref() != Some(id.as_str()) {
            who = who.push(volume_slider(mesh, id, 90.0));
        }
        // Full width, so the hover bar spans the row.
        let who = who.spacing(6).align_y(iced::Alignment::Center).width(Length::Fill).padding(iced::Padding {
            top: 2.0,
            bottom: 2.0,
            left: 32.0,
            ..iced::Padding::ZERO
        });
        col = col.push(crate::people::on_right(who, crate::people::Person::Mesh(id.clone()), l));
    }
    col.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_to_talk_modes() {
        let mut m = mesh_ui::Mesh::default();
        assert_eq!(ptt_mode(&m), "off");
        m.ptt_down = true;
        assert_eq!(ptt_mode(&m), "off", "held with it off is nothing");
        m.ptt = true;
        assert_eq!(ptt_mode(&m), "down");
        m.ptt_down = false;
        assert_eq!(ptt_mode(&m), "up");
    }

    /// Every way a call ends that needs saying says something; a plain end
    /// or leaving doesn't.
    #[test]
    fn how_it_ended() {
        for o in [
            "declined",
            "missed",
            "unreachable",
            "update",
            "lost",
            "removed",
        ] {
            assert!(ended_note(o).is_some(), "{o}");
        }
        for o in ["ended", "left", "elsewhere"] {
            assert!(ended_note(o).is_none(), "{o}");
        }
    }
}
