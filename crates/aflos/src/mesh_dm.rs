//! Aflos's own chats (SPEC-dm *Mesh-Voice*) on WhatsApp's path: the chats sit
//! in the sidebar with the DMs, open in the timeline and composer, and their
//! actions go to `mesh-node`. Message text and IDs are never logged.

use super::*;
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// How long "alice is typing…" stays after the last signal (the helper sends
/// one at most every 2 s while someone types).
pub(crate) const TYPING_SHOWN: Duration = Duration::from_secs(5);

/// A chat as the chat pane opens it.
pub(crate) fn web_chat(chat: &mesh::Chat) -> WebChat {
    WebChat {
        network: Network::Mesh,
        id: chat.id.clone(),
        name: chat.name.clone(),
        dm: chat.kind == mesh::ChatKind::Direct,
    }
}

/// Who's typing in `chat` now, by name.
pub(crate) fn typing<'a>(state: &'a App, chat: &str) -> &'a [String] {
    match &state.mesh.typing {
        Some((id, names, at)) if id == chat && at.elapsed() < TYPING_SHOWN => names,
        _ => &[],
    }
}

/// What the timeline needs from a page: its rows, which messages are ours
/// and which can be edited, each message's small mark ("sending · edited"),
/// and the picture previews to show at once (by media key).
pub(crate) struct Rows {
    pub timeline: Vec<TimelineMessage>,
    pub mine: HashSet<String>,
    pub editable: HashSet<String>,
    pub marks: HashMap<String, String>,
    pub previews: Vec<(String, Vec<u8>)>,
}

/// A message's file, fetched through `mesh-node` (`dmFetch`): `mesh-file:<chat>:<message>:<index>`.
pub(crate) fn file_url(chat: &str, message: &str, index: usize) -> String {
    format!("mesh-file:{chat}:{message}:{index}")
}

/// A page as timeline rows. `name` gives a person's name from their ID. A
/// message takes a row per file, then one for its text, as WhatsApp's do.
pub(crate) fn rows(page: &mesh::Page, me: &str, name: impl Fn(&str) -> String) -> Rows {
    let mut rows = Rows {
        timeline: Vec::new(),
        mine: HashSet::new(),
        editable: HashSet::new(),
        marks: HashMap::new(),
        previews: Vec::new(),
    };
    for m in &page.events {
        // ponytail: made-up `@<id>:mesh` user ids, as WhatsApp's `@wa_<number>`; Aflos IDs are lowercase bech32, so valid.
        let Ok(sender) = OwnedUserId::try_from(format!("@{}:mesh", m.from)) else {
            continue;
        };
        let quote = m.reply_to.as_ref().map(|target| match page.events.iter().find(|e| &e.id == target) {
            Some(e) => aflos_core::Quote {
                author: name(&e.from),
                text: e.text.chars().take(200).collect(),
            },
            None => aflos_core::Quote {
                author: String::new(),
                text: "an earlier message".to_string(),
            },
        });
        let reactions: Vec<aflos_core::Reaction> = (m.reactions.iter())
            .map(|r| aflos_core::Reaction {
                key: r.emoji.clone(),
                count: r.who.len(),
                mine: None,
                by_me: r.who.iter().any(|w| w == me),
            })
            .collect();
        let row = |body: String, kind| TimelineMessage {
            event_id: None,
            sender: sender.clone(),
            sender_name: name(&m.from),
            sender_avatar: None,
            sender_network: Network::Mesh,
            body,
            kind,
            reactions: Vec::new(),
            timestamp_ms: m.time,
            web_id: Some(m.id.clone()),
            sender_id: Some(m.from.clone()),
            name_color: None,
            inline: Vec::new(),
            reply_to: None,
            forwarded: false,
        };
        let first = rows.timeline.len();
        for (index, a) in m.attachments.iter().enumerate() {
            let full = file_url(&page.id, &m.id, index);
            let preview = (a.preview.as_deref().and_then(unhex))
                .filter(|_| a.mime.starts_with("image/"))
                .filter(|bytes| fits(bytes, PREVIEW_MAX_SIDE));
            let kind = match preview {
                // A picture: its preview at once, the full one when opened (PLAN-dm Task 18).
                Some(bytes) => {
                    // A sticker: 160 px wide from its preview (SPEC-stickers ST2).
                    let (width, height) = match is_sticker(&a.mime).then(|| dimensions(&bytes)).flatten() {
                        Some((w, h)) => (Some(160), Some(u64::from(h) * 160 / u64::from(w.max(1)))),
                        None => (None, None),
                    };
                    let key = format!("mesh-preview:{}:{index}", m.id);
                    rows.previews.push((key.clone(), bytes));
                    MessageKind::Image(aflos_core::ImageInfo {
                        media: MediaRef::web(key),
                        width,
                        height,
                        size: Some(a.size),
                        full: Some(MediaRef::web(full)),
                    })
                }
                None => {
                    let voice = voice_of(&a.mime);
                    MessageKind::File(aflos_core::FileInfo {
                        media: MediaRef::web(full),
                        name: a.name.clone(),
                        kind: if voice.is_some() { "Voice note" } else { "File" }.to_string(),
                        size: Some(a.size),
                        duration: voice.as_ref().map(|v| v.0 as f64 / 1000.0),
                        waveform: voice.map(|v| v.1).unwrap_or_default(),
                        thumbnail: None,
                    })
                }
            };
            rows.timeline.push(row(a.name.clone(), kind));
        }
        if let Some(poll) = &m.poll {
            rows.timeline.push(row(poll.question.clone(), MessageKind::Poll(Box::new(poll_info(poll, &m.votes, me, &name)))));
        } else if !m.text.is_empty() || m.attachments.is_empty() {
            rows.timeline.push(row(m.text.clone(), MessageKind::Text));
        }
        // Its sender's link preview: a card, its picture from the bytes that
        // came (readers never contact the site, SPEC-link-previews).
        if let Some(e) = &m.embed {
            let card = aflos_core::CardInfo {
                title: if e.title.is_empty() { e.url.clone() } else { e.title.clone() },
                url: Some(e.url.clone()),
                text: e.description.clone(),
                above: e.site.clone(),
                ..Default::default()
            };
            rows.timeline.push(row(card.title.clone(), MessageKind::Card(Box::new(card))));
            if let Some(bytes) = e.image.as_deref().and_then(unhex).filter(|b| fits(b, PREVIEW_MAX_SIDE)) {
                let key = format!("mesh-embed:{}", m.id);
                rows.previews.push((key.clone(), bytes));
                let image = aflos_core::ImageInfo { media: MediaRef::web(key), width: None, height: None, size: None, full: None };
                rows.timeline.push(row(String::new(), MessageKind::Image(image)));
            }
        }
        // The quote above the first row, the reactions under the last.
        if let Some(first) = rows.timeline.get_mut(first) {
            first.reply_to = quote;
        }
        if let Some(last) = rows.timeline.last_mut() {
            last.reactions = reactions;
        }
        if m.from == me {
            rows.mine.insert(m.id.clone());
            if m.attachments.is_empty() && m.poll.is_none() {
                rows.editable.insert(m.id.clone());
            }
        }
        let marks = [(m.from == me && !m.sent, "sending"), (m.edited, "edited"), (m.late, "late")];
        let mark: Vec<&str> = marks.iter().filter(|(on, _)| *on).map(|(_, label)| *label).collect();
        if !mark.is_empty() {
            rows.marks.insert(m.id.clone(), mark.join(" · "));
        }
    }
    rows
}

/// The biggest preview shown: twice what Aflos makes (320 px a side).
const PREVIEW_MAX_SIDE: u32 = 640;
/// The biggest picture shown inside Aflos (a 50 MP phone photo is 8,160 px
/// wide); past it, it's shown in its folder instead.
const FULL_MAX_SIDE: u32 = 10_000;

/// The open Aflos chat's messages, page by page (newest last).
#[derive(Debug, Default)]
pub(crate) struct Pages {
    chat: String,
    /// Pages before the newest, already joined, oldest first.
    older: Vec<mesh::DmMessage>,
    newest: Vec<mesh::DmMessage>,
    /// Whether there's more before what's shown.
    more: bool,
    /// The page asked for: before this message (its id and time).
    asked: Option<(String, u64)>,
}

impl Pages {
    /// A page in; everything to show out.
    pub(crate) fn take(&mut self, page: mesh::Page) -> mesh::Page {
        if self.chat != page.id {
            *self = Self { chat: page.id.clone(), ..Self::default() };
        }
        let older = self.asked.as_ref().is_some_and(|(id, at)| {
            !page.events.iter().any(|e| e.id == *id) && page.events.last().is_none_or(|e| e.time <= *at)
        });
        if older {
            self.asked = None;
            let mut events = page.events;
            events.retain(|e| !self.older.iter().any(|o| o.id == e.id));
            events.append(&mut self.older);
            self.older = events;
            self.more = page.more;
        } else {
            if self.older.is_empty() {
                self.more = page.more;
            }
            self.newest = page.events;
        }
        let first = self.newest.first().map_or(u64::MAX, |m| m.time);
        let mut events: Vec<mesh::DmMessage> = (self.older.iter())
            .filter(|m| m.time <= first && !self.newest.iter().any(|n| n.id == m.id))
            .cloned()
            .collect();
        events.extend(self.newest.iter().cloned());
        mesh::Page { id: self.chat.clone(), events, more: self.more }
    }

    /// The oldest message shown, if there's more before it not yet asked for.
    fn next(&mut self) -> Option<String> {
        let oldest = self.older.first().or(self.newest.first())?;
        if !self.more || self.asked.as_ref().is_some_and(|(id, _)| *id == oldest.id) {
            return None;
        }
        self.asked = Some((oldest.id.clone(), oldest.time));
        Some(oldest.id.clone())
    }
}

/// Near the top of an Aflos chat: the page before the oldest message shown,
/// once each (the engine pages its local store; nothing goes out).
pub(crate) fn older(state: &mut App) {
    let Some(node) = state.mesh.node.clone() else { return };
    let Screen::LoggedIn(session) = &mut state.screen else { return };
    let Some(chat) = session.web_chat.as_ref().filter(|c| c.network == Network::Mesh).map(|c| c.id.clone()) else { return };
    if session.mesh_pages.chat != chat {
        return;
    }
    let Some(before) = session.mesh_pages.next() else { return };
    match mesh_spaces::split(&chat) {
        Some((s, c)) => node.space_open(s, c, Some(&before)),
        None => node.dm_open(&chat, Some(&before)),
    }
}

/// Whether a picture's stated size, read from its header before anything
/// decodes it, is at most `side` pixels each way. A picture is shown
/// without a click, and its header is the sender's to write.
pub(crate) fn fits(bytes: &[u8], side: u32) -> bool {
    dimensions(bytes).is_some_and(|(w, h)| w <= side && h <= side)
}

/// A picture's size, from its header alone.
fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format();
    reader.ok()?.into_dimensions().ok()
}

/// Whether a file's type says it's a sticker (`image/png; sticker`).
fn is_sticker(mime: &str) -> bool {
    mime.starts_with("image/") && mime.split(';').skip(1).any(|p| p.trim() == "sticker")
}

/// The sticker collection: a folder on this device (SPEC-stickers ST3).
pub(crate) fn sticker_dir() -> PathBuf {
    data_dir().join("stickers")
}

/// The collection's pictures, by name.
pub(crate) fn stickers() -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = (std::fs::read_dir(sticker_dir()).into_iter().flatten().flatten())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| STICKER_TYPES.contains(&e.to_ascii_lowercase().as_str())))
        .collect();
    all.sort();
    all
}

/// What a sticker may be, and how big (ST4).
pub(crate) const STICKER_TYPES: [&str; 5] = ["png", "webp", "gif", "jpg", "jpeg"];
const STICKER_BYTES: u64 = 1024 * 1024;

/// Copies a picture into the collection, under a name not taken yet.
pub(crate) fn add_sticker(from: &std::path::Path) -> Result<(), String> {
    let size = std::fs::metadata(from).map_err(|e| e.to_string())?.len();
    if size > STICKER_BYTES {
        return Err("a sticker is 1 MB at most".into());
    }
    let bytes = std::fs::read(from).map_err(|e| e.to_string())?;
    image::load_from_memory(&bytes).map_err(|_| "that isn't a picture Aflos can show".to_string())?;
    let name = safe_filename(&from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    std::fs::create_dir_all(sticker_dir()).map_err(|e| e.to_string())?;
    let mut to = sticker_dir().join(&name);
    let mut n = 1;
    while to.exists() {
        n += 1;
        to = sticker_dir().join(format!("{n}-{name}"));
    }
    std::fs::write(&to, bytes).map_err(|e| e.to_string())
}

/// A sticker's preview (ST1): itself when small, else a PNG thumbnail (it
/// keeps transparency), else a JPEG one; 16 KB at most, 640 px a side.
fn sticker_preview(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() <= PREVIEW_BYTES && fits(data, PREVIEW_MAX_SIDE) {
        return Some(data.to_vec());
    }
    let picture = image::load_from_memory(data).ok()?;
    [160, 128, 96, 64]
        .into_iter()
        .find_map(|side| {
            let mut png = Vec::new();
            picture.thumbnail(side, side).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
            (png.len() <= PREVIEW_BYTES).then_some(png)
        })
        .or_else(|| preview_of(data))
}

/// A sticker to send: its preview's file, beside mesh-node's other sends.
pub(crate) fn sticker_staged(path: &std::path::Path) -> Result<PathBuf, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let preview = sticker_preview(&bytes).ok_or("that sticker can't be shown")?;
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let dir = data_dir().join("node").join("files").join(format!("sending-{nanos}"));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let to = dir.join("preview");
    std::fs::write(&to, preview).map_err(|e| e.to_string())?;
    Ok(to)
}

/// The chat a pins or search answer is for: a DM's ID, or a channel's.
fn chat_of(id: &Option<String>, space: &Option<String>, channel: &Option<String>) -> Option<String> {
    match (id, space, channel) {
        (Some(id), _, _) => Some(id.clone()),
        (None, Some(s), Some(c)) => Some(mesh_spaces::chat_id(s, c)),
        _ => None,
    }
}

/// Messages as the pins and search panes list them, with names.
fn listed(state: &App, chat: &str, events: &[mesh::DmMessage]) -> Vec<aflos_integration::Message> {
    let space = mesh_spaces::space_of(&state.mesh, chat);
    (events.iter())
        .map(|m| aflos_integration::Message {
            id: m.id.clone(),
            author_id: m.from.clone(),
            author: mesh_spaces::name_in(&state.mesh, space, &m.from),
            text: m.text.clone(),
            at_ms: m.time,
            media: (m.attachments.iter())
                .map(|a| aflos_integration::Media { name: a.name.clone(), ..Default::default() })
                .collect(),
            ..Default::default()
        })
        .collect()
}

/// A poll as the timeline's card, counted here from the votes this device
/// holds (SPEC-polls PL4): a single-choice poll counts each first choice.
fn poll_info(poll: &mesh::Poll, votes: &[mesh::Vote], me: &str, name: &impl Fn(&str) -> String) -> aflos_core::PollInfo {
    let n = poll.options.len();
    let mut voters: Vec<Vec<String>> = vec![Vec::new(); n];
    let mut ours = vec![false; n];
    for v in votes {
        let mut chosen: Vec<usize> = v.choices.iter().map(|c| usize::from(*c)).filter(|c| *c < n).collect();
        chosen.dedup();
        if !poll.multi {
            chosen.truncate(1);
        }
        for c in chosen {
            voters[c].push(name(&v.who));
            ours[c] |= v.who == me;
        }
    }
    aflos_core::PollInfo {
        question: poll.question.clone(),
        answers: (poll.options.iter().enumerate())
            .map(|(i, o)| (i.to_string(), o.clone(), voters[i].len() as u64, ours[i]))
            .collect(),
        multi: poll.multi,
        closed: false,
        ends_ms: None,
        voters,
    }
}

/// Bars a voice note's kind carries (0-100 each, two hex digits a bar).
const VOICE_BARS: usize = 64;

/// A voice note's kind, the file's type parameters: `voice; ms=1200;
/// wave=<hex>`.
pub(crate) fn voice_kind(note: &aflos_core::VoiceNote) -> String {
    let w = &note.waveform;
    let bars: String = (0..VOICE_BARS.min(w.len()))
        .map(|i| {
            let (a, b) = (i * w.len() / VOICE_BARS.min(w.len()), ((i + 1) * w.len() / VOICE_BARS.min(w.len())).min(w.len()));
            let top = w[a..b.max(a + 1)].iter().copied().max().unwrap_or(0);
            format!("{:02x}", u32::from(top) * 100 / 255)
        })
        .collect();
    format!("voice; ms={}; wave={bars}", note.duration_ms)
}

/// A voice note's length (ms) and waveform, from its file's type
/// (`voice_kind`); `None` for any other file.
fn voice_of(mime: &str) -> Option<(u64, Vec<u8>)> {
    let mut params = mime.split(';').map(str::trim);
    if !params.next()?.starts_with("audio/") || !params.clone().any(|p| p == "voice") {
        return None;
    }
    let value = |key: &str| params.clone().find_map(|p| p.strip_prefix(key));
    let ms = value("ms=")?.parse().ok()?;
    let wave = value("wave=").and_then(unhex).unwrap_or_default();
    Some((ms, wave.into_iter().map(|b| b.min(100)).collect()))
}

/// A recorded voice note as a file to send (mesh-node keeps its own copy).
pub(crate) fn voice_file(note: &aflos_core::VoiceNote) -> std::io::Result<PathBuf> {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let dir = data_dir().join("node").join("files").join(format!("sending-{nanos}"));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("voice-note.ogg");
    std::fs::write(&path, &note.ogg)?;
    Ok(path)
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let digits = text.as_bytes();
    if !digits.len().is_multiple_of(2) {
        return None;
    }
    (digits.chunks(2))
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

/// What clicking a received file does (PLAN-dm Task 18).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Click {
    Open,
    ShowInFolder,
}

/// A received file opens in its app only when its name and its first bytes
/// both say the same known-safe type: pictures, PDF, audio, video, plain
/// text. Anything else is shown in its folder, so clicking never runs it
/// (on Windows `start` would run a `.bat`, whatever it holds).
pub(crate) fn on_click(name: &str, head: &[u8]) -> Click {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    let at = |offset: usize, magic: &[u8]| head.get(offset..offset + magic.len()) == Some(magic);
    let text = || {
        let valid = match std::str::from_utf8(head) {
            Ok(_) => true,
            // The head may end mid-character.
            Err(e) => e.error_len().is_none(),
        };
        valid && !head.iter().any(|b| b.is_ascii_control() && !matches!(b, b'\t' | b'\n' | b'\r'))
    };
    let safe = match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" => image::guess_format(head).is_ok(),
        "pdf" => at(0, b"%PDF-"),
        "mp3" => at(0, b"ID3") || at(0, &[0xff, 0xfb]) || at(0, &[0xff, 0xf3]) || at(0, &[0xff, 0xf2]),
        "ogg" | "oga" | "opus" => at(0, b"OggS"),
        "wav" => at(0, b"RIFF") && at(8, b"WAVE"),
        "flac" => at(0, b"fLaC"),
        "m4a" | "mp4" | "mov" => at(4, b"ftyp"),
        "webm" | "mkv" => at(0, &[0x1a, 0x45, 0xdf, 0xa3]),
        "txt" | "md" | "log" => text(),
        _ => false,
    };
    if safe { Click::Open } else { Click::ShowInFolder }
}

/// What clicking the received file at `path` does, by [`on_click`] on its
/// name and first bytes.
fn click_of(path: &std::path::Path) -> std::io::Result<(String, Click)> {
    use std::io::Read;
    let mut head = [0u8; 512];
    let n = std::fs::File::open(path)?.read(&mut head)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let click = on_click(&name, &head[..n]);
    Ok((name, click))
}

/// Opens `path` in its app, or shows it in its folder. The tests stop short
/// of starting another program.
fn act(path: &std::path::Path, click: Click) -> std::io::Result<()> {
    if cfg!(test) {
        return Ok(());
    }
    match click {
        Click::Open => open_url(&path.to_string_lossy()),
        Click::ShowInFolder => show_in_folder(path),
    }
}

fn show_in_folder(path: &std::path::Path) -> std::io::Result<()> {
    if cfg!(test) {
        return Ok(());
    }
    #[cfg(windows)]
    let shown = std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn();
    #[cfg(not(windows))]
    let shown = std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn();
    shown.map(|_| ())
}

/// Previews go in the message itself; mesh-node takes up to 16 KB (MAX_PREVIEW).
const PREVIEW_BYTES: usize = 16 * 1024;

/// A picture's preview: a small JPEG, shrunk until it fits.
pub(crate) fn preview_of(data: &[u8]) -> Option<Vec<u8>> {
    let picture = image::load_from_memory(data).ok()?;
    [320, 200, 120].into_iter().find_map(|side| {
        let mut jpeg = Vec::new();
        let small = image::DynamicImage::ImageRgb8(picture.thumbnail(side, side).to_rgb8());
        small.write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg).ok()?;
        (jpeg.len() <= PREVIEW_BYTES).then_some(jpeg)
    })
}

/// A file to send, as mesh-node takes it: a path, and a preview's path for a
/// picture. Both go in mesh-node's `files/`, which it empties at unlock and
/// lock; a picked file is sent from where it is.
pub(crate) fn staged(attachment: &Attachment) -> std::io::Result<(PathBuf, Option<PathBuf>)> {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let dir = data_dir().join("node").join("files").join(format!("sending-{nanos}"));
    let preview = match attachment.mime.starts_with("image/").then(|| preview_of(&attachment.data)).flatten() {
        Some(jpeg) => {
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join("preview.jpg"), jpeg)?;
            Some(dir.join("preview.jpg"))
        }
        None => None,
    };
    let path = match &attachment.path {
        Some(path) => path.clone(),
        None => {
            std::fs::create_dir_all(&dir)?;
            let path = dir.join(safe_filename(&attachment.filename));
            std::fs::write(&path, &attachment.data)?;
            path
        }
    };
    Ok((path, preview))
}

/// The dm events (the rest go through `mesh_ui::event`).
pub(crate) fn event(state: &mut App, event: mesh::Event) -> Task<Message> {
    let open = |state: &App| match &state.screen {
        Screen::LoggedIn(session) => session.web_chat.as_ref().filter(|c| c.network == Network::Mesh).map(|c| c.id.clone()),
        _ => None,
    };
    match event {
        mesh::Event::DmChats(_) | mesh::Event::Spaces(_) => {
            let channels = matches!(event, mesh::Event::Spaces(_));
            match event {
                mesh::Event::DmChats(chats) => state.mesh.chats = chats,
                mesh::Event::Spaces(spaces) => state.mesh.spaces = spaces,
                _ => {}
            }
            // After an unlock or a helper restart, the open chat's page again.
            let empty = matches!(&state.screen, Screen::LoggedIn(session) if session.timeline.is_empty());
            if let (Some(id), Some(node), true) = (open(state), &state.mesh.node, empty)
                && mesh_spaces::split(&id).is_some() == channels
            {
                mesh_spaces::open(node, &id);
            }
        }
        mesh::Event::SpaceMessages(page) => {
            let lines = state
                .mesh
                .space_lines
                .entry(page.space.clone())
                .or_default();
            lines.extend(page.events.iter().map(|e| (e.from.clone(), e.text.clone())));
            let extra = lines.len().saturating_sub(200);
            lines.drain(..extra);
            let id = mesh_spaces::chat_id(&page.space, &page.channel);
            return self::event(
                state,
                mesh::Event::DmMessages(mesh::Page {
                    id,
                    events: page.events,
                    more: page.more,
                }),
            );
        }
        mesh::Event::DmMessages(page) => {
            if open(state).as_deref() != Some(page.id.as_str()) {
                return Task::none();
            }
            // The newest page comes again on every change; an older one
            // once, when scrolled up to. Both show, oldest first.
            let page = match &mut state.screen {
                Screen::LoggedIn(session) => session.mesh_pages.take(page),
                _ => page,
            };
            let me = state.mesh.my_id().unwrap_or_default();
            let space = mesh_spaces::space_of(&state.mesh, &page.id);
            let may_pin = mesh_spaces::may_pin(&state.mesh, &page.id);
            let Rows {
                mut timeline,
                mut mine,
                editable,
                marks,
                previews,
            } = rows(&page, &me, |id| {
                mesh_spaces::name_in(&state.mesh, space, id)
            });
            // An admin may delete anyone's line in a channel ("mine" is what
            // we can delete for everyone).
            if space.is_some_and(|s| matches!(s.role.as_deref(), Some("owner" | "admin"))) {
                mine.extend(page.events.iter().map(|m| m.id.clone()));
            }
            // Seen while looking at it: read up to the newest.
            let unread = match (space, mesh_spaces::split(&page.id)) {
                (Some(s), Some((_, channel))) => {
                    s.channels.iter().any(|c| c.id == channel && c.unread > 0)
                }
                _ => state
                    .mesh
                    .chats
                    .iter()
                    .any(|c| c.id == page.id && c.unread > 0),
            };
            if state.window_focused
                && unread
                && let (Some(node), Some(last)) = (&state.mesh.node, page.events.last())
            {
                mesh_spaces::read(node, &page.id, &last.id);
            }
            if let Screen::LoggedIn(session) = &mut state.screen {
                // In memory only: Aflos's pictures never go to the media cache.
                for (key, bytes) in previews {
                    if !session.images.contains_key(&key) {
                        show_image(&mut session.images, &mut session.animations, &key, bytes);
                    }
                }
                // Faces (SPEC-profile): a Space shows its cards, a chat friends' profile avatars.
                let in_space = mesh_spaces::split(&page.id).map(|(s, _)| s.to_owned());
                for t in &mut timeline {
                    let id = t.sender.localpart();
                    let key = match &in_space {
                        Some(space) => crate::profile_ui::card_key(space, id),
                        None => crate::profile_ui::avatar_key(id),
                    };
                    if session.avatars.get(&key).is_some_and(Option::is_some) {
                        t.sender_avatar = Some(aflos_core::MediaRef::web(key));
                    }
                }
                session.mesh_may_pin = may_pin;
                session.mesh_pinned = page.events.iter().filter(|e| e.pinned).map(|e| e.id.clone()).collect();
                (session.timeline, session.mesh_mine, session.mesh_editable, session.web_marks) = (timeline, mine, editable, marks);
            }
        }
        mesh::Event::Pins(pins) => {
            let Some(id) = chat_of(&pins.id, &pins.space, &pins.channel) else { return Task::none() };
            let list = listed(state, &id, &pins.events);
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(pane) = session.pins.as_mut().filter(|x| x.network == Network::Mesh && x.chat == id)
            {
                (pane.list, pane.loaded) = (list, true);
            }
        }
        mesh::Event::SpaceThreads(list) => {
            let chat = mesh_spaces::chat_id(&list.space, &list.channel);
            let space = state.mesh.spaces.iter().find(|s| s.id == list.space);
            let threads: Vec<aflos_integration::ThreadInfo> = (list.threads.iter())
                .map(|t| {
                    let who = t.from.as_deref().map(|f| mesh_spaces::name_in(&state.mesh, space, f)).unwrap_or_default();
                    aflos_integration::ThreadInfo {
                        id: mesh_spaces::chat_id(&list.space, &t.channel),
                        name: if t.name.trim().is_empty() { "Thread".to_string() } else { t.name.clone() },
                        detail: format!("{} message{} · started by {who}", t.lines, if t.lines == 1 { "" } else { "s" }),
                        archived: false,
                    }
                })
                .collect();
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(pane) = session.threads.as_mut().filter(|t| t.network == Network::Mesh && t.chat == chat)
            {
                (pane.list, pane.loaded) = (threads, true);
            }
        }
        mesh::Event::Found(found) => {
            let Some(id) = chat_of(&found.id, &found.space, &found.channel) else { return Task::none() };
            let name = (state.mesh.chats.iter().find(|c| c.id == id).map(|c| c.name.clone()))
                .or_else(|| match &state.screen {
                    Screen::LoggedIn(session) => session.web_chat.as_ref().filter(|c| c.id == id).map(|c| c.name.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            let hits: Vec<aflos_integration::Hit> = (listed(state, &id, &found.events).into_iter())
                .map(|message| aflos_integration::Hit { chat: id.clone(), chat_name: name.clone(), message })
                .collect();
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(s) = session.search.as_mut().filter(|s| s.network == Network::Mesh && s.chat == id && s.asked == found.query)
            {
                (s.hits, s.total, s.busy) = (hits, found.total, false);
            }
        }
        mesh::Event::DmNotify(n) => {
            if !(state.window_focused && open(state).as_deref() == Some(n.id.as_str())) {
                let from = state.mesh.name_of(&n.from);
                let title = match state.mesh.chats.iter().find(|c| c.id == n.id) {
                    Some(chat) if chat.kind == mesh::ChatKind::Group => format!("{from} in {}", chat.name),
                    _ => from,
                };
                sounds::play(sounds::Sound::Message(Network::Mesh), &state.sounds, speaker(state));
                notify(title, n.text);
            }
        }
        mesh::Event::SpaceNotify(n) => {
            let chat = mesh_spaces::chat_id(&n.space, &n.channel);
            let muted = state.mesh.muted_spaces.contains(&n.space) && !n.mention;
            if !muted && !(state.window_focused && open(state).as_deref() == Some(chat.as_str())) {
                let space = state.mesh.spaces.iter().find(|s| s.id == n.space);
                let from = mesh_spaces::name_in(&state.mesh, space, &n.from);
                let title = match space {
                    Some(s) => {
                        let channel = s
                            .channels
                            .iter()
                            .find(|c| c.id == n.channel)
                            .map_or("", |c| c.name.as_str());
                        format!("{from} in #{channel} · {}", s.name)
                    }
                    None => from,
                };
                sounds::play(sounds::Sound::Message(Network::Mesh), &state.sounds, speaker(state));
                notify(title, n.text);
            }
        }
        mesh::Event::SpaceTyping {
            space,
            channel,
            who,
        } => {
            let s = state.mesh.spaces.iter().find(|s| s.id == space);
            let names = who
                .iter()
                .map(|w| mesh_spaces::name_in(&state.mesh, s, w))
                .collect();
            state.mesh.typing = Some((
                mesh_spaces::chat_id(&space, &channel),
                names,
                Instant::now(),
            ));
        }
        mesh::Event::DmTyping { id, who } => {
            let names = who.iter().map(|w| state.mesh.name_of(w)).collect();
            state.mesh.typing = Some((id, names, Instant::now()));
        }
        mesh::Event::DmFile(file) => {
            let open = open(state);
            let Screen::LoggedIn(session) = &mut state.screen else { return Task::none() };
            // A channel's file comes back with its Space's ID alone.
            let chat = match open {
                Some(o) if mesh_spaces::split(&o).is_some_and(|(s, _)| s == file.id) => o,
                _ => file.id.clone(),
            };
            let key = file_url(&chat, &file.message, file.index);
            let path = std::path::Path::new(&file.path);
            if session.player.as_ref().is_some_and(|pl| pl.key == key && pl.loading) {
                // A voice note to play: decoded here (a few ms a minute).
                match std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| aflos_core::decode_voice(&b)) {
                    Ok(samples) => {
                        session.voice_pcm.insert(key.clone(), std::sync::Arc::new(samples));
                        return play_voice(session, key, 0);
                    }
                    Err(err) => {
                        session.player = None;
                        session.toast(crate::ToastKind::Error, format!("Couldn't play that voice note: {err}"));
                    }
                }
            } else if matches!(session.images.get(&key), Some(None)) {
                // A picture being viewed: shown from memory, never opened.
                match std::fs::read(path) {
                    Ok(bytes) if fits(&bytes, FULL_MAX_SIDE) => show_image(&mut session.images, &mut session.animations, &key, bytes),
                    Ok(_) => {
                        session.images.remove(&key);
                        session.overlay.take_if(|o| matches!(o, crate::Overlay::Lightbox(..)));
                        session.toast(crate::ToastKind::Warn, match show_in_folder(path) {
                            Ok(()) => "That picture is too big to show here, so it's shown in its folder.".to_string(),
                            Err(err) => format!("That picture is too big to show here, and its folder didn't open: {err}"),
                        });
                    }
                    Err(_) => {
                        session.images.remove(&key);
                        session.toast(crate::ToastKind::Error, "Couldn't read that picture.");
                    }
                }
            } else {
                match click_of(path) {
                    Ok((name, click)) => {
                        if let Err(err) = act(path, click) {
                            session.toast(crate::ToastKind::Error, format!("Couldn't open that file: {err}"));
                        }
                        state.mesh.last_click = Some((name, click));
                    }
                    Err(err) => session.toast(crate::ToastKind::Error, format!("Couldn't open that file: {err}")),
                }
            }
        }
        _ => {}
    }
    Task::none()
}

/// A dm command's error, for the chat's status line (`fn` starts with `dm`).
/// A fetch that failed leaves its pictures to be asked for again.
pub(crate) fn failed(state: &mut App, error: &mesh::Error) {
    if let Screen::LoggedIn(session) = &mut state.screen {
        if error.func == "dmFetch" || error.func == "spaceFetch" {
            session.images.retain(|key, image| !(key.starts_with("mesh-file:") && image.is_none()));
            if session.player.as_ref().is_some_and(|pl| pl.loading && pl.key.starts_with("mesh-file:")) {
                session.player = None;
            }
        }
        session.toast(crate::ToastKind::Error, error.message.clone());
    }
}

#[cfg(test)]
mod tests {
    /// A voice note's length and waveform ride in its file's type and back.
    #[test]
    fn voice_notes_say_how_long() {
        let note = aflos_core::VoiceNote { ogg: Vec::new(), duration_ms: 4200, waveform: (0..=255).collect() };
        let kind = voice_kind(&note);
        assert!(kind.len() < 200, "{kind}");
        let (ms, wave) = voice_of(&format!("audio/ogg; {kind}")).unwrap();
        assert_eq!((ms, wave.len()), (4200, VOICE_BARS));
        assert_eq!(wave.last(), Some(&100));
        assert!(voice_of("audio/ogg").is_none());
        assert!(voice_of("image/png; voice; ms=3").is_none());
    }

    use super::*;

    /// Counts come from the votes held: a single-choice poll counts each
    /// first choice, out-of-range ones not at all.
    #[test]
    fn polls_count_here() {
        let poll = mesh::Poll { question: "lunch?".into(), options: vec!["pizza".into(), "sushi".into()], multi: false };
        let votes = [
            mesh::Vote { who: "mesh1a".into(), choices: vec![1, 0] },
            mesh::Vote { who: "mesh1me".into(), choices: vec![1] },
            mesh::Vote { who: "mesh1c".into(), choices: vec![7] },
        ];
        let info = poll_info(&poll, &votes, "mesh1me", &|w: &str| w.to_uppercase());
        let counts: Vec<(u64, bool)> = info.answers.iter().map(|a| (a.2, a.3)).collect();
        assert_eq!(counts, [(0, false), (2, true)]);
        assert_eq!(info.voters[1], ["MESH1A", "MESH1ME"]);
    }

    /// SPEC-stickers ST1: a sticker's preview stays under 16 KB, and its
    /// type is told apart from other pictures'.
    #[test]
    fn stickers_preview_small_and_are_told_apart() {
        let big = image::RgbaImage::from_fn(512, 512, |x, y| image::Rgba([(x * 7 % 256) as u8, (y * 13 % 256) as u8, ((x ^ y) % 256) as u8, 200]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(big).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        assert!(png.len() > PREVIEW_BYTES);
        let preview = sticker_preview(&png).unwrap();
        assert!(preview.len() <= PREVIEW_BYTES && fits(&preview, PREVIEW_MAX_SIDE));
        assert!(is_sticker("image/png; sticker") && !is_sticker("image/png") && !is_sticker("audio/ogg; sticker"));
    }

    fn message(id: &str, from: &str, text: &str) -> mesh::DmMessage {
        mesh::DmMessage {
            id: id.into(),
            from: from.into(),
            text: text.into(),
            edited: false,
            reply_to: None,
            attachments: Vec::new(),
            reactions: Vec::new(),
            late: false,
            time: 1_794_428_384_000,
            sent: false,
            pinned: false,
            poll: None,
            votes: Vec::new(),
            embed: None,
        }
    }

    /// Scrolling up: an older page joins in front of the newest, which
    /// keeps coming again on its own; a new chat starts over.
    #[test]
    fn older_pages_join_the_newest() {
        let at = |id: &str, time: u64| mesh::DmMessage { time, ..message(id, "a", id) };
        let page = |events: Vec<mesh::DmMessage>, more| mesh::Page { id: "c".into(), events, more };
        let ids = |p: &mesh::Page| p.events.iter().map(|e| e.id.clone()).collect::<Vec<_>>();
        let mut pages = Pages::default();
        pages.take(page(vec![at("3", 3), at("4", 4)], true));
        assert_eq!(pages.next().as_deref(), Some("3"));
        assert_eq!(pages.next(), None, "asked once");
        // The newest page again (a new message) before the older one comes.
        assert_eq!(ids(&pages.take(page(vec![at("3", 3), at("4", 4), at("5", 5)], true))), ["3", "4", "5"]);
        assert_eq!(ids(&pages.take(page(vec![at("1", 1), at("2", 2)], false))), ["1", "2", "3", "4", "5"]);
        assert_eq!(pages.next(), None, "nothing more");
        assert_eq!(ids(&pages.take(mesh::Page { id: "d".into(), events: vec![at("9", 9)], more: false })), ["9"]);
    }

    /// A page maps onto timeline rows: names, replies, reactions, a picture
    /// (its preview first, the full one through dmFetch), a file, and the
    /// "sending", "edited" and "late" marks on the right rows. A message with
    /// files can't be edited, whatever its text.
    #[test]
    fn a_page_as_rows() {
        let mut sent = message("02", "mesh1me", "on my way");
        sent.sent = true;
        sent.edited = true;
        sent.reply_to = Some("01".into());
        sent.reactions = vec![mesh::Reaction {
            emoji: "🎉".into(),
            who: vec!["mesh1bob".into(), "mesh1me".into()],
        }];
        let mut picture = message("03", "mesh1me", "📎 looks like text");
        picture.attachments = vec![mesh::Attachment {
            name: "map.png".into(),
            mime: "image/png".into(),
            size: 2048,
            preview: Some(hex(&gif_claiming(16))),
        }];
        let mut file = message("04", "mesh1bob", "");
        file.late = true;
        file.attachments = vec![mesh::Attachment {
            name: "notes.pdf".into(),
            mime: "application/pdf".into(),
            size: 9,
            preview: None,
        }];
        let page = mesh::Page {
            id: "mesh1bob".into(),
            more: false,
            events: vec![message("01", "mesh1bob", "where are you?"), sent, picture, file],
        };
        let name = |id: &str| if id == "mesh1me" { "me".to_string() } else { "Bob".to_string() };
        let Rows {
            timeline,
            mine,
            editable,
            marks,
            previews,
        } = rows(&page, "mesh1me", name);
        // The picture's message takes two rows: the picture, then its text.
        assert_eq!(timeline.len(), 5);
        assert_eq!((timeline[0].sender_name.as_str(), timeline[0].web_id.as_deref()), ("Bob", Some("01")));
        assert_eq!(
            timeline[1].reply_to,
            Some(aflos_core::Quote {
                author: "Bob".into(),
                text: "where are you?".into()
            })
        );
        assert_eq!((timeline[1].reactions[0].count, timeline[1].reactions[0].by_me), (2, true));
        let MessageKind::Image(info) = &timeline[2].kind else {
            panic!("not a picture: {:?}", timeline[2].kind)
        };
        assert_eq!(info.media.web_url(), Some("mesh-preview:03:0"));
        assert_eq!(info.full.as_ref().and_then(MediaRef::web_url), Some("mesh-file:mesh1bob:03:0"));
        assert_eq!(previews, vec![("mesh-preview:03:0".to_string(), gif_claiming(16))]);
        assert_eq!(timeline[3].body, "📎 looks like text");
        let MessageKind::File(info) = &timeline[4].kind else { panic!("not a file") };
        assert_eq!(
            (info.name.as_str(), info.size, info.media.web_url()),
            ("notes.pdf", Some(9), Some("mesh-file:mesh1bob:04:0"))
        );
        assert_eq!(timeline[0].sender_network, Network::Mesh);
        assert_eq!(mine, HashSet::from(["02".to_string(), "03".to_string()]));
        assert_eq!(editable, HashSet::from(["02".to_string()]), "03 has a file");
        let marks: HashMap<&str, &str> = marks.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(marks, HashMap::from([("02", "edited"), ("03", "sending"), ("04", "late")]));
    }

    /// Clicking a received file never runs it: it opens only when both its
    /// contents and its name are a known-safe type; else it's shown in its
    /// folder (PLAN-dm Task 18).
    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// A GIF whose screen claims `side` by `side` pixels: a 2-colour table
    /// and one 1-pixel frame (GIF has no checksum).
    fn gif_claiming(side: u16) -> Vec<u8> {
        let mut gif = b"GIF89a".to_vec();
        gif.extend(side.to_le_bytes());
        gif.extend(side.to_le_bytes());
        gif.extend([0x80, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff]);
        gif.extend([0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
        gif.extend([0x02, 0x02, 0x44, 0x01, 0x00, b';']);
        gif
    }

    /// A PNG header claiming `side` by `side` pixels, with a right checksum.
    fn png_claiming(side: u32) -> Vec<u8> {
        let crc = |bytes: &[u8]| {
            let mut c = !0u32;
            for b in bytes {
                c ^= u32::from(*b);
                for _ in 0..8 {
                    c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
                }
            }
            !c
        };
        let mut ihdr = b"IHDR".to_vec();
        ihdr.extend(side.to_be_bytes());
        ihdr.extend(side.to_be_bytes());
        ihdr.extend([8, 6, 0, 0, 0]);
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend(13u32.to_be_bytes());
        png.extend(&ihdr);
        png.extend(crc(&ihdr).to_be_bytes());
        // The decoder reads up to the first image data before it tells the size.
        png.extend(0u32.to_be_bytes());
        png.extend(b"IDAT");
        png.extend(crc(b"IDAT").to_be_bytes());
        png
    }

    /// A received preview claiming 20,000 by 20,000 pixels is dropped before
    /// anything decodes it; the message still shows, its file as a file.
    #[test]
    fn a_huge_preview_is_dropped() {
        for huge in [gif_claiming(20_000), png_claiming(20_000)] {
            let mut m = message("05", "mesh1bob", "look");
            let preview = hex(&huge);
            m.attachments = vec![mesh::Attachment {
                name: "big.png".into(),
                mime: "image/png".into(),
                size: 9,
                preview: Some(preview),
            }];
            let page = mesh::Page {
                id: "mesh1bob".into(),
                more: false,
                events: vec![m],
            };
            let Rows { timeline, previews, .. } = rows(&page, "mesh1me", |_| "Bob".to_string());
            assert!(previews.is_empty(), "not shown");
            assert!(matches!(timeline[0].kind, MessageKind::File(_)), "{:?}", timeline[0].kind);
            assert_eq!(timeline[1].body, "look");
        }
        // What Aflos makes, and a little more, still shows.
        assert!(fits(&png_claiming(320), PREVIEW_MAX_SIDE));
        assert!(fits(&gif_claiming(640), PREVIEW_MAX_SIDE));
        assert!(!fits(&gif_claiming(641), PREVIEW_MAX_SIDE));
        assert!(!fits(b"not a picture", PREVIEW_MAX_SIDE));
        // A full picture: up to FULL_MAX_SIDE a side shows inside Aflos.
        assert!(fits(&png_claiming(8_000), FULL_MAX_SIDE));
        assert!(!fits(&png_claiming(20_000), FULL_MAX_SIDE));
    }

    /// A picture's preview fits in a message, however big the picture.
    #[test]
    fn a_preview_fits() {
        let big = image::RgbImage::from_fn(2000, 1500, |x, y| image::Rgb([(x % 251) as u8, (y % 241) as u8, ((x ^ y) % 239) as u8]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(big)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let preview = preview_of(&png).unwrap();
        assert!(preview.len() <= PREVIEW_BYTES, "{} bytes", preview.len());
        assert_eq!(image::guess_format(&preview).unwrap(), image::ImageFormat::Jpeg);
        assert!(preview_of(b"not a picture").is_none());
    }

    #[test]
    fn a_received_file_never_runs() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        let exe = b"MZ\x90\0\x03\0\0\0";
        for (name, head, click) in [
            ("map.png", &png[..], Click::Open),
            ("map.PNG", &png[..], Click::Open),
            ("notes.txt", &b"meet at the trailhead\n"[..], Click::Open),
            ("trail.pdf", &b"%PDF-1.7\n"[..], Click::Open),
            ("song.mp3", &b"ID3\x04\0"[..], Click::Open),
            ("clip.mp4", &b"\0\0\0\x18ftypmp42"[..], Click::Open),
            // A safe name with other contents, and the other way round.
            ("map.png", &exe[..], Click::ShowInFolder),
            ("notes.txt", &b"MZ\0\0"[..], Click::ShowInFolder),
            ("photo.exe", &png[..], Click::ShowInFolder),
            ("setup.exe", &exe[..], Click::ShowInFolder),
            ("run.bat", &b"echo hi\r\n"[..], Click::ShowInFolder),
            ("run.sh", &b"#!/bin/sh\necho hi\n"[..], Click::ShowInFolder),
            ("trail.lnk", &b"L\0\0\0"[..], Click::ShowInFolder),
            ("notes.txt.exe", &b"hello"[..], Click::ShowInFolder),
            ("README", &b"hello"[..], Click::ShowInFolder),
        ] {
            assert_eq!(on_click(name, head), click, "{name}");
        }
    }
}
