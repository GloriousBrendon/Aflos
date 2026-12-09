//! An integration's chats in Aflos's panes (PLAN-integrations Task 6): its
//! messages as timeline rows, its media through the files folder, and what
//! its events change on screen.
//!
//! Its media are web media keyed `int:<slot>:<form>:<key>` (form `o` the file
//! as it is, `p` a voice note's samples, `f` a GIF's frames), so the
//! timeline's loading, caching and drawing work as they do for WhatsApp.

use crate::{
    App, Clients, Message, MessageKind, Player, Screen, TimelineMessage, cache, load_web_media,
    notify, open_url, play_voice, show_frames, sounds, speaker, web_media_loaded,
};
use aflos_core::OwnedUserId;
use aflos_core::{MediaRef, Network};
use aflos_integration::{Cmd, Event, FetchForm, Fetched, MediaKind};
use iced::Task;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// A web media key for one of its media in `form`.
pub(crate) fn url(network: Network, form: FetchForm, key: &str) -> String {
    let Network::Integration(slot) = network else {
        return String::new();
    };
    let form = match form {
        FetchForm::Original => 'o',
        FetchForm::Pcm => 'p',
        FetchForm::Frames => 'f',
    };
    format!("int:{slot}:{form}:{key}")
}

/// The integration, form and key a [`url`] names.
pub(crate) fn parse(url: &str) -> Option<(Network, FetchForm, &str)> {
    let mut parts = url.strip_prefix("int:")?.splitn(3, ':');
    let slot = parts.next()?.parse().ok()?;
    let form = match parts.next()? {
        "o" => FetchForm::Original,
        "p" => FetchForm::Pcm,
        "f" => FetchForm::Frames,
        _ => return None,
    };
    Some((Network::Integration(slot), form, parts.next()?))
}

/// Asks the integration behind `url` for it.
pub(crate) fn fetch(clients: &Clients, url: &str) {
    if let Some((network, form, key)) = parse(url) {
        clients.integrations.send(
            network,
            Cmd::Fetch {
                key: key.to_owned(),
                form,
            },
        );
    }
}

/// `#rrggbb` as RGB.
fn rgb(hex: &str) -> Option<[u8; 3]> {
    let c = u32::from_str_radix(hex.trim_start_matches('#'), 16).ok()?;
    Some([(c >> 16) as u8, (c >> 8) as u8, c as u8])
}

/// Its messages as timeline rows: media first (one row each), then the
/// text; the quote above the first row, the reactions under the last.
pub(crate) fn timeline(
    network: Network,
    messages: &[aflos_integration::Message],
) -> Vec<TimelineMessage> {
    let Network::Integration(slot) = network else {
        return Vec::new();
    };
    let mut timeline = Vec::new();
    for m in messages {
        let local: String = m
            .author_id
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect();
        let local = if local.is_empty() {
            "someone".to_string()
        } else {
            local
        };
        let Ok(sender) = OwnedUserId::try_from(format!("@int{slot}_{local}:integration.aflos"))
        else {
            continue;
        };
        let row = |body: String, kind| TimelineMessage {
            event_id: None,
            sender: sender.clone(),
            sender_name: m.author.clone(),
            sender_avatar: m
                .avatar
                .as_deref()
                .map(|k| MediaRef::web(url(network, FetchForm::Original, k))),
            sender_network: network,
            body,
            kind,
            reactions: Vec::new(),
            timestamp_ms: m.at_ms,
            web_id: Some(m.id.clone()),
            sender_id: Some(m.author_id.clone()),
            name_color: m.author_color.as_deref().and_then(rgb),
            inline: m.emoji.iter().map(|e| (e.name.clone(), MediaRef::web(url(network, FetchForm::Original, &e.key)))).collect(),
            reply_to: None,
            forwarded: m.forwarded,
        };
        let first = timeline.len();
        if m.system {
            timeline.push(row(format!("{} {}", m.author, m.text), MessageKind::System));
            continue;
        }
        for media in &m.media {
            timeline.push(match media.kind {
                MediaKind::Image | MediaKind::Sticker | MediaKind::Gif => {
                    let (width, height, label) = match media.kind {
                        // Stickers are drawn 160 px wide, as WhatsApp's are.
                        MediaKind::Sticker => {
                            let scale = |v: Option<u64>| {
                                v.map(|v| v * 160 / media.width.unwrap_or(160).max(1))
                            };
                            (Some(160), scale(media.height), "sticker")
                        }
                        MediaKind::Gif => (media.width, media.height, "GIF"),
                        _ => (media.width, media.height, "photo"),
                    };
                    let form = if media.kind == MediaKind::Gif {
                        FetchForm::Frames
                    } else {
                        FetchForm::Original
                    };
                    let info = aflos_core::ImageInfo {
                        media: MediaRef::web(url(network, form, &media.key)),
                        width,
                        height,
                        size: media.size,
                        full: None,
                    };
                    row(label.to_string(), MessageKind::Image(info))
                }
                _ => {
                    let kind = match media.kind {
                        MediaKind::Video => "Video",
                        MediaKind::Voice => "Voice note",
                        MediaKind::Audio => "Audio",
                        _ => "Document",
                    };
                    let info = aflos_core::FileInfo {
                        media: MediaRef::web(url(network, FetchForm::Original, &media.key)),
                        name: media.name.clone(),
                        kind: kind.to_string(),
                        size: media.size,
                        duration: media.duration,
                        waveform: media.waveform.clone(),
                        thumbnail: media.preview.as_deref().map(|k| aflos_core::ImageInfo {
                            media: MediaRef::web(url(network, FetchForm::Original, k)),
                            width: media.width,
                            height: media.height,
                            size: None,
                            full: None,
                        }),
                    };
                    row(media.name.clone(), MessageKind::File(info))
                }
            });
        }
        if !m.text.is_empty() {
            timeline.push(row(m.text.clone(), MessageKind::Text));
        }
        if let Some(poll) = &m.poll {
            let info = aflos_core::PollInfo {
                question: poll.question.clone(),
                answers: poll.answers.iter().map(|a| (a.id.clone(), a.text.clone(), a.votes, a.mine)).collect(),
                multi: poll.multi,
                closed: poll.closed,
                ends_ms: poll.ends_ms,
                voters: Vec::new(),
            };
            timeline.push(row(poll.question.clone(), MessageKind::Poll(Box::new(info))));
        }
        if !m.components.is_empty() {
            let rows = m
                .components
                .iter()
                .map(|r| {
                    r.iter()
                        .map(|c| aflos_core::Control {
                            id: c.id.clone(),
                            label: c.label.clone(),
                            style: c.style.clone(),
                            url: c.url.clone(),
                            disabled: c.disabled,
                            menu: (c.kind == aflos_integration::ComponentKind::Select).then(|| (c.placeholder.clone(), c.options.iter().map(|o| (o.value.clone(), o.label.clone())).collect())),
                        })
                        .collect()
                })
                .collect();
            timeline.push(row(String::new(), MessageKind::Controls(Box::new(rows))));
        }
        // Each card, then its picture.
        for e in &m.embeds {
            let card = aflos_core::CardInfo {
                title: e.title.clone(),
                url: e.url.clone(),
                text: e.text.clone(),
                color: e.color.as_deref().and_then(rgb),
                above: [e.provider.as_str(), e.author.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "),
                footer: e.footer.clone(),
                fields: e.fields.iter().map(|f| (f.name.clone(), f.value.clone())).collect(),
            };
            if !(card.title.is_empty() && card.text.is_empty() && card.fields.is_empty() && card.above.is_empty()) {
                timeline.push(row(e.title.clone(), MessageKind::Card(Box::new(card))));
            }
            if let Some(media) = &e.image {
                let info = aflos_core::ImageInfo {
                    media: MediaRef::web(url(network, FetchForm::Original, &media.key)),
                    width: media.width,
                    height: media.height,
                    size: media.size,
                    full: None,
                };
                timeline.push(row("picture".to_string(), MessageKind::Image(info)));
            }
        }
        if let Some(q) = &m.quote
            && let Some(row) = timeline.get_mut(first)
        {
            row.reply_to = Some(aflos_core::Quote {
                author: q.author.clone(),
                text: q.text.clone(),
            });
        }
        if timeline.len() > first
            && let Some(row) = timeline.last_mut()
        {
            row.reactions = m
                .reactions
                .iter()
                .map(|r| aflos_core::Reaction {
                    key: r.emoji.clone(),
                    count: r.count as usize,
                    mine: None,
                    by_me: r.mine,
                })
                .collect();
        }
    }
    timeline
}

/// Our messages, and the marks beside their times: ticks for ours,
/// "edited" for an edited one.
pub(crate) fn marks(
    messages: &[aflos_integration::Message],
) -> (HashSet<String>, HashMap<String, String>) {
    let mine = messages
        .iter()
        .filter(|m| m.mine)
        .map(|m| m.id.clone())
        .collect();
    let marks = messages
        .iter()
        .filter_map(|m| {
            let mark = match (m.mine, m.ticks, m.edited) {
                (true, 1, _) => "✓ sent",
                (true, 2, _) => "✓✓ delivered",
                (true, 3, _) => "✓✓ read",
                (_, _, true) => "edited",
                _ => return None,
            };
            Some((m.id.clone(), mark.to_string()))
        })
        .collect();
    (mine, marks)
}

/// What an event changes on screen, beyond what `Integrations::apply` keeps.
pub(crate) fn on_event(state: &mut App, network: Network, event: &Event) -> Task<Message> {
    // The answer to an `away` hint: nothing to show either way.
    if state.integrations.live_mut(network).is_some_and(|l| l.away_answer(event)) {
        return Task::none();
    }
    super::calls::on_event(state, network, event);
    let name = network.spec().name;
    match event {
        Event::Messages { chat, messages } => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && session
                    .web_chat
                    .as_ref()
                    .is_some_and(|c| c.network == network && c.id == *chat)
            {
                let h = &mut session.int_history;
                if h.chat.as_ref() != Some(&(network, chat.clone())) {
                    *h = History { chat: Some((network, chat.clone())), more: true, ..History::default() };
                }
                h.latest = messages.clone();
                let all = h.all();
                (session.mesh_mine, session.web_marks) = marks(&all);
                session.timeline = timeline(network, &all);
                let clients = Clients {
                    mesh: state.mesh.node.as_ref(),
                    spaces: &state.mesh.spaces,
                    integrations: &state.integrations,
                };
                load_web_media(session, &clients);
            }
        }
        Event::Notify { chat, title, body } => {
            let open = match &state.screen {
                Screen::LoggedIn(session) => session
                    .web_chat
                    .as_ref()
                    .is_some_and(|c| c.network == network && c.id == *chat),
                Screen::Booting => false,
            };
            let quiet = super::chat(state, network, chat).is_some_and(|c| c.muted || c.archived)
                || !state
                    .integrations
                    .allows(network, aflos_integration::Permission::Notifications);
            if !(state.window_focused && open) && !quiet {
                sounds::play(
                    sounds::Sound::Message(network),
                    &state.sounds,
                    speaker(state),
                );
                notify(title.clone(), body.clone());
            }
        }
        Event::Fetched { key, form, result } => return fetched(state, network, key, *form, result),
        // An older page: before what's shown.
        Event::Older { chat, messages, more } => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && session.int_history.chat.as_ref() == Some(&(network, chat.clone()))
            {
                let h = &mut session.int_history;
                let known: std::collections::HashSet<String> = h.older.iter().chain(&h.latest).map(|m| m.id.clone()).collect();
                let mut page: Vec<_> = messages.iter().filter(|m| !known.contains(&m.id)).cloned().collect();
                h.more = *more && !page.is_empty();
                page.append(&mut h.older);
                h.older = page;
                let all = h.all();
                (session.mesh_mine, session.web_marks) = marks(&all);
                session.timeline = timeline(network, &all);
                let clients = Clients { mesh: state.mesh.node.as_ref(), spaces: &state.mesh.spaces, integrations: &state.integrations };
                load_web_media(session, &clients);
            }
        }
        // The `/` commands of the open chat.
        Event::Commands { chat, commands } => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && session.web_chat.as_ref().is_some_and(|c| c.network == network && c.id == *chat)
            {
                session.commands = Some((network, chat.clone(), commands.clone()));
            }
        }
        // A bot's form.
        Event::Form(form) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.overlay = Some(crate::Overlay::Form(crate::FormState::new(network, crate::FormFor::Modal(form.id.clone()), form.title.clone(), form.fields.clone())));
            }
        }
        // A chat's pins, for its open pane.
        Event::Pins { chat, messages } => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(x) = session.pins.as_mut().filter(|x| x.network == network && x.chat == *chat)
            {
                (x.list, x.loaded) = (messages.clone(), true);
            }
        }
        // A search's answer, while it's the one asked.
        Event::Found { query, hits, total, .. } => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(s) = session.search.as_mut().filter(|s| s.network == network && s.asked == *query)
            {
                (s.hits, s.total, s.busy) = (hits.clone(), *total, false);
            }
        }
        // Its friends view, and their pictures.
        Event::Friends { friends } => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                let clients = Clients { mesh: state.mesh.node.as_ref(), spaces: &state.mesh.spaces, integrations: &state.integrations };
                for key in friends.iter().filter_map(|f| f.avatar.as_deref()) {
                    let url = url(network, FetchForm::Original, key);
                    if crate::wants(&mut session.avatars, crate::cache::Kind::Avatar, &url) {
                        clients.fetch_media(&url);
                    }
                }
            }
            if let Some(live) = state.integrations.live_mut(network) {
                live.friends = friends.clone();
            }
        }
        // A chat's threads, for its open pane.
        Event::Threads { chat, threads, forum } => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(t) = session.threads.as_mut().filter(|t| t.network == network && t.chat == *chat)
            {
                (t.list, t.forum, t.loaded) = (threads.clone(), *forum, true);
            }
        }
        // What the `@` or `#` being typed could be, while it still is.
        Event::Suggestions { query, items, .. } => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && session.suggest_query == *query
            {
                session.suggestions = items.clone();
            }
        }
        // The picker's custom emoji and stickers, for the chat that's open.
        Event::Emojis { chat, emoji, stickers } => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && session.int_history.chat.as_ref() == Some(&(network, chat.clone()))
            {
                let picks = crate::Picks { network, chat: chat.clone(), emoji: emoji.clone(), stickers: stickers.clone() };
                let clients = Clients { mesh: state.mesh.node.as_ref(), spaces: &state.mesh.spaces, integrations: &state.integrations };
                picks.fetch(&session.pick_query, &mut session.images, &clients);
                session.picks = Some(picks);
            }
        }
        // A profile card: kept, and its pictures asked for.
        Event::Profile(profile) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.card_note = profile.note.clone().unwrap_or_default();
                let clients = Clients { mesh: state.mesh.node.as_ref(), spaces: &state.mesh.spaces, integrations: &state.integrations };
                for key in [&profile.avatar, &profile.banner].into_iter().flatten() {
                    let url = url(network, FetchForm::Original, key);
                    if crate::wants(&mut session.avatars, crate::cache::Kind::Avatar, &url) {
                        clients.fetch_media(&url);
                    }
                }
            }
            if let Some(live) = state.integrations.live_mut(network) {
                live.profile = Some(profile.clone());
            }
        }
        Event::Contacts { query, contacts } => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(crate::Overlay::NewChat(picker)) = &mut session.overlay
                && picker.network == network
                && picker.query == *query
            {
                picker.contacts = contacts.clone();
            }
        }
        // A chat it started or joined for us: open it, as if picked.
        Event::Show { chat } => {
            // A thread isn't in the chat list: its pane names it.
            let thread = match &state.screen {
                Screen::LoggedIn(session) => session.threads.as_ref().and_then(|t| t.list.iter().find(|x| x.id == *chat)).map(|x| (x.name.clone(), aflos_integration::ChatKind::Group)),
                _ => None,
            };
            let found = super::chat(state, network, chat).map(|c| (c.name.clone(), c.kind)).or(thread);
            let (name, kind) =
                found.unwrap_or_else(|| (chat.clone(), aflos_integration::ChatKind::Direct));
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.overlay.take_if(|o| matches!(o, crate::Overlay::NewChat(..)));
            }
            let open = crate::WebChat {
                network,
                id: chat.clone(),
                name,
                dm: kind == aflos_integration::ChatKind::Direct,
            };
            return Task::done(Message::WebChatSelected(open));
        }
        // An invite being joined in the join dialog.
        Event::Reply { id, ok, error } if matches!(&state.screen, Screen::LoggedIn(s) if matches!(&s.overlay, Some(crate::Overlay::JoinServer(d)) if d.waiting == Some(*id))) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(crate::Overlay::JoinServer(dialog)) = &mut session.overlay
            {
                (dialog.busy, dialog.waiting) = (false, None);
                dialog.note = Some(match (ok, error) {
                    (true, _) => ("✓ Joined.".to_string(), false),
                    (false, error) => (
                        format!("✗ {}", error.as_deref().unwrap_or("That didn't work.")),
                        true,
                    ),
                });
            }
        }
        Event::Reply {
            ok: false,
            error: Some(error),
            ..
        } => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                // A chat being started is waiting on this, most likely.
                match &mut session.overlay {
                    Some(crate::Overlay::NewChat(picker)) if picker.network == network && picker.busy => {
                        (picker.busy, picker.error) = (false, Some(error.clone()))
                    }
                    _ => session.toast(crate::ToastKind::Error, format!("{name}: {error}")),
                }
            }
        }
        _ => {}
    }
    Task::none()
}

/// A file it wrote for a fetch: shown, played, or opened.
fn fetched(
    state: &mut App,
    network: Network,
    key: &str,
    form: FetchForm,
    result: &Fetched,
) -> Task<Message> {
    let url = url(network, form, key);
    let opening = state.integrations.opening.remove(&url);
    let Screen::LoggedIn(session) = &mut state.screen else {
        return Task::none();
    };
    let path = match result {
        Fetched::Done { path, .. } => path,
        Fetched::Failed { error } => {
            match form {
                FetchForm::Original if !opening => {
                    return web_media_loaded(state, url, Err(error.clone()));
                }
                FetchForm::Frames => drop(session.images.remove(&url)),
                FetchForm::Pcm if session.player.as_ref().is_some_and(|pl| pl.loading) => {
                    session.player = None
                }
                _ => {}
            }
            session.toast(crate::ToastKind::Error, format!("Couldn't get that: {error}"));
            return Task::none();
        }
    };
    if opening {
        if let Err(e) = open_url(&path.to_string_lossy()) {
            session.toast(crate::ToastKind::Error, format!("Couldn't open that: {e}"));
        }
        return Task::none();
    }
    match form {
        FetchForm::Original => {
            let bytes = std::fs::read(path).map_err(|e| e.to_string());
            web_media_loaded(state, url, bytes)
        }
        FetchForm::Pcm => {
            let voice = self::url(network, FetchForm::Original, key);
            let waiting = session
                .player
                .as_ref()
                .is_some_and(|pl| pl.key == voice && pl.loading);
            match std::fs::read(path) {
                Ok(bytes) => {
                    let samples = bytes
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|b| i16::from_le_bytes(*b))
                        .collect();
                    session.voice_pcm.insert(voice.clone(), Arc::new(samples));
                    if waiting {
                        return play_voice(session, voice, 0);
                    }
                }
                Err(e) => {
                    session.toast(crate::ToastKind::Error, format!("Couldn't play that voice note: {e}"));
                    if waiting {
                        session.player = None;
                    }
                }
            }
            Task::none()
        }
        FetchForm::Frames => {
            let delay = match result {
                Fetched::Done { delay_ms, .. } => delay_ms.unwrap_or(100),
                Fetched::Failed { .. } => 100,
            };
            let mut files: Vec<_> = std::fs::read_dir(path)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .collect();
            files.sort();
            let frames: Vec<Vec<u8>> = files.iter().filter_map(|f| std::fs::read(f).ok()).collect();
            if frames.is_empty() {
                session.images.remove(&url);
            } else {
                cache::put(
                    cache::Kind::Media,
                    &url,
                    &crate::pack_frames(delay, &frames),
                );
                show_frames(
                    &mut session.images,
                    &mut session.animations,
                    &url,
                    delay,
                    frames,
                );
            }
            Task::none()
        }
    }
}

/// Sends picked files to an integration's chat, through its files folder,
/// the caption with the first.
pub(crate) fn send_files(
    session: &mut crate::Session,
    all: &super::Integrations,
    chat: &crate::WebChat,
    first: crate::Attachment,
    caption: String,
) {
    let sends = session
        .int_actions
        .get(&chat.network)
        .is_some_and(|a| a.contains(&aflos_integration::Action::SendFiles))
        && all.allows(chat.network, aflos_integration::Permission::Files);
    let dir = all
        .by_network(chat.network)
        .map(|(e, _)| super::dir(&e.id).join("files"));
    let Some(dir) = dir.filter(|_| sends) else {
        session.toast(crate::ToastKind::Warn, format!("{} can't send files.", chat.network.spec().name));
        return;
    };
    let rest = std::mem::take(&mut session.queued_attachments);
    for (n, file) in std::iter::once(first).chain(rest).enumerate() {
        let name = crate::safe_filename(&file.filename);
        let path = dir.join(format!("out-{}-{n}-{name}", std::process::id()));
        if let Err(err) = std::fs::write(&path, &file.data) {
            session.toast(crate::ToastKind::Error, format!("Couldn't send {}: {err}", file.filename));
            continue;
        }
        let caption = if n == 0 {
            caption.clone()
        } else {
            String::new()
        };
        all.send(
            chat.network,
            Cmd::SendFile {
                chat: chat.id.clone(),
                path,
                caption,
            },
        );
    }
    session.pending_attachment = None;
    session.message_draft = iced::widget::text_editor::Content::new();
}

/// Sends the edit being made to our message in an integration's chat;
/// false if the edit isn't in one.
pub(crate) fn edit(session: &mut crate::Session, all: &super::Integrations, body: &str) -> bool {
    // Only take the edit when it's theirs: an Aflos chat's goes on below.
    let Some(network @ Network::Integration(_)) = session.web_chat.as_ref().map(|c| c.network)
    else {
        return false;
    };
    let Some(id) = session.editing.take() else {
        return false;
    };
    all.send(
        network,
        Cmd::Edit {
            message: id,
            text: body.to_owned(),
        },
    );
    session.message_draft = iced::widget::text_editor::Content::new();
    true
}

/// Starts a voice note's samples loading, for the player.
pub(crate) fn want_voice(state: &mut App, key: String) {
    let Some((network, _, media)) = parse(&key) else {
        return;
    };
    state.integrations.send(
        network,
        Cmd::Fetch {
            key: media.to_owned(),
            form: FetchForm::Pcm,
        },
    );
    if let Screen::LoggedIn(session) = &mut state.screen {
        session.player = Some(Player {
            key,
            position: 0,
            out: None,
            loading: true,
        });
    }
}

/// Opens one of its files: fetched, then opened where it was written.
pub(crate) fn open(state: &mut App, url: String) {
    let Some((network, _, key)) = parse(&url) else {
        return;
    };
    if !state
        .integrations
        .allows(network, aflos_integration::Permission::Files)
    {
        if let Screen::LoggedIn(session) = &mut state.screen {
            session.toast(crate::ToastKind::Warn, format!(
                "{} wasn't allowed files when it was installed.",
                network.spec().name
            ));
        }
        return;
    }
    state.integrations.send(
        network,
        Cmd::Fetch {
            key: key.to_owned(),
            form: FetchForm::Original,
        },
    );
    state.integrations.opening.insert(url);
    if let Screen::LoggedIn(session) = &mut state.screen {
        session.toast(crate::ToastKind::Info, "Opening…");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aflos_integration::{Media, Quote, Reaction};

    #[test]
    fn urls_round_trip_with_colons_in_the_key() {
        let n = Network::Integration(4);
        for form in [FetchForm::Original, FetchForm::Pcm, FetchForm::Frames] {
            let u = url(n, form, "media:abc:1");
            assert_eq!(parse(&u), Some((n, form, "media:abc:1")), "{u}");
        }
        assert_eq!(parse("wa-file:1"), None);
        assert_eq!(parse("int:x:o:k"), None);
        assert_eq!(parse("int:1:z:k"), None);
    }

    #[test]
    fn messages_become_rows_media_first_quote_on_top_reactions_last() {
        let n = Network::Integration(2);
        let m = aflos_integration::Message {
            id: "m1".into(),
            author_id: "u-1".into(),
            author: "Ann".into(),
            avatar: Some("av".into()),
            text: "look at this".into(),
            at_ms: 5,
            media: vec![
                Media {
                    key: "img".into(),
                    kind: MediaKind::Image,
                    width: Some(640),
                    height: Some(480),
                    ..Media::default()
                },
                Media {
                    key: "vn".into(),
                    kind: MediaKind::Voice,
                    duration: Some(3.0),
                    waveform: vec![1, 2],
                    ..Media::default()
                },
            ],
            quote: Some(Quote {
                id: None,
                author: "You".into(),
                text: "Photo".into(),
            }),
            reactions: vec![Reaction {
                emoji: "👍".into(),
                count: 2,
                mine: true,
            }],
            ..aflos_integration::Message::default()
        };
        let rows = timeline(n, &[m]);
        assert_eq!(rows.len(), 3);
        assert!(matches!(&rows[0].kind, MessageKind::Image(i) if i.media.key() == "int:2:o:img"));
        assert!(
            matches!(&rows[1].kind, MessageKind::File(f) if f.kind == "Voice note" && f.media.key() == "int:2:o:vn")
        );
        assert!(matches!(rows[2].kind, MessageKind::Text));
        assert!(rows[0].reply_to.is_some() && rows[2].reply_to.is_none());
        assert!(rows[2].reactions.len() == 1 && rows[0].reactions.is_empty());
        assert!(
            rows.iter()
                .all(|r| r.web_id.as_deref() == Some("m1") && r.sender_network == n)
        );
        assert_eq!(
            rows[0].sender_avatar.as_ref().map(MediaRef::key).as_deref(),
            Some("int:2:o:av")
        );
    }

    #[test]
    fn a_gif_loads_as_frames_and_a_sticker_is_160_wide() {
        let n = Network::Integration(0);
        let media = |kind, w, h| Media {
            key: "k".into(),
            kind,
            width: Some(w),
            height: Some(h),
            ..Media::default()
        };
        let m = aflos_integration::Message {
            id: "m".into(),
            author_id: "a".into(),
            author: "A".into(),
            media: vec![
                media(MediaKind::Gif, 200, 100),
                media(MediaKind::Sticker, 512, 256),
            ],
            ..aflos_integration::Message::default()
        };
        let rows = timeline(n, &[m]);
        let MessageKind::Image(gif) = &rows[0].kind else {
            panic!()
        };
        assert_eq!(gif.media.key(), "int:0:f:k");
        let MessageKind::Image(sticker) = &rows[1].kind else {
            panic!()
        };
        assert_eq!((sticker.width, sticker.height), (Some(160), Some(80)));
    }

    #[test]
    fn ticks_for_ours_and_edited_for_theirs() {
        let m = |id: &str, mine, ticks, edited| aflos_integration::Message {
            id: id.into(),
            mine,
            ticks,
            edited,
            ..aflos_integration::Message::default()
        };
        let (mine, marks) = marks(&[
            m("a", true, 3, false),
            m("b", false, 0, true),
            m("c", false, 0, false),
            m("d", true, 0, false),
        ]);
        assert_eq!(mine, HashSet::from(["a".to_string(), "d".to_string()]));
        assert_eq!(marks.get("a").map(String::as_str), Some("✓✓ read"));
        assert_eq!(marks.get("b").map(String::as_str), Some("edited"));
        assert!(!marks.contains_key("c") && !marks.contains_key("d"));
    }
}

/// An open integration chat's older pages (P3), loaded as the person
/// scrolls up; gone when another chat opens.
#[derive(Debug, Default)]
pub(crate) struct History {
    pub chat: Option<(Network, String)>,
    /// Older pages, oldest first, then the latest it sent.
    pub older: Vec<aflos_integration::Message>,
    pub latest: Vec<aflos_integration::Message>,
    /// The message the last page was asked for before.
    pub asked: Option<String>,
    pub more: bool,
}

impl History {
    /// Everything to show, oldest first, each once.
    fn all(&self) -> Vec<aflos_integration::Message> {
        let newest: std::collections::HashSet<&str> = self.latest.iter().map(|m| m.id.as_str()).collect();
        let first = self.latest.first().map_or(u64::MAX, |m| m.at_ms);
        let mut all: Vec<_> = self.older.iter().filter(|m| !newest.contains(m.id.as_str()) && m.at_ms <= first).cloned().collect();
        all.extend(self.latest.iter().cloned());
        all
    }
}

/// Near the top of an integration chat: asks for the page before the
/// oldest message shown, once each.
pub(crate) fn older(state: &mut App) {
    let Screen::LoggedIn(session) = &mut state.screen else { return };
    let h = &mut session.int_history;
    let Some((network, chat)) = h.chat.clone() else { return };
    let can = state.integrations.by_network(network).and_then(|(_, l)| l.hello.as_ref()).is_some_and(|x| x.supports.actions.contains(&aflos_integration::Action::Older));
    let Some(oldest) = h.older.first().or(h.latest.first()).map(|m| m.id.clone()) else { return };
    if !can || !h.more || h.asked.as_ref() == Some(&oldest) {
        return;
    }
    h.asked = Some(oldest.clone());
    state.integrations.send(network, aflos_integration::Cmd::Older { chat, before: oldest });
}
