#![recursion_limit = "1024"]
// No console window next to the app on Windows (debug builds keep it for logs).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accounts;
mod cache;
#[cfg(test)]
mod checkpoint;
mod fx_ui;
mod hotkeys;
mod integrations;
mod link_preview;
mod mesh_calls;
mod mesh_dm;
mod mesh_spaces;
mod mesh_ui;
mod migrate;
mod motion;
mod people;
mod profile_ui;
mod rain;
mod sounds;
mod theme;
mod titlebar;
mod ui;
mod update;

use chrono::{DateTime, Local, TimeZone};
use iced::font::Weight;
use iced::widget::{
    Space, button, column, container, mouse_area, pick_list, responsive, row, scrollable, stack,
    slider, text, text_editor, text_input,
};
use iced::{Element, Length, Subscription, Task, Theme as IcedTheme, keyboard};
use aflos_core::{
    BackupStatus, AflosClient, MemberInfo, AflosUpdate, MyProfile, OwnedRoomId, OwnedUserId,
    MediaRef, MessageKind, Network, OwnedEventId, PendingContact, RoomSummary, SasEmoji, SpaceGroup, TimelineMessage,
    group_by_space,
};
use aflos_mesh::mesh;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// How many messages to fetch when opening a room.
const TIMELINE_LIMIT: u16 = 50;

/// `AFLOS_DATA` runs a second, separate copy (on Windows `dirs` ignores
/// `APPDATA`, so it's the only way), e.g. `$env:AFLOS_DATA='C:\meshB'`.
fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("AFLOS_DATA").or_else(|| std::env::var_os("MESH_DATA")) {
        return dir.into();
    }
    migrate::pick(&dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")))
}

fn theme_path() -> PathBuf {
    config_dir().join("theme.toml")
}

fn config_path() -> PathBuf {
    config_dir().join("config.toml")
}

/// With `AFLOS_DATA` set, the settings live there too, so a second copy
/// never writes over the first one's.
fn config_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("AFLOS_DATA").or_else(|| std::env::var_os("MESH_DATA")) {
        return dir.into();
    }
    migrate::pick(&dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")))
}

/// Spawns the never-ending sync loop in the background and hands back a
/// shareable client handle. Detached from the `Task` that created it: sync
/// keeps running for as long as the process is alive.
async fn start_session(client: AflosClient) -> Arc<AflosClient> {
    let client = Arc::new(client);
    let sync_client = client.clone();
    tokio::spawn(async move {
        if let Err(err) = sync_client.run_sync().await {
            tracing::error!("sync loop stopped: {err}");
        }
    });
    client
}

/// Bridges the sync-driven update channel into the iced runtime, so the UI
/// reacts when sync delivers something instead of polling on a timer.
fn watch_updates(client: Arc<AflosClient>) -> Task<Message> {
    let receiver = client.subscribe_updates();
    Task::stream(iced::futures::stream::unfold(
        receiver,
        |mut receiver| async move {
            receiver.recv().await.map(|update| (Message::Update(update), receiver))
        },
    ))
}

struct App {
    palette: theme::Palette,
    theme_choice: String,
    /// The Rice page's open color editor (Custom theme only).
    color_edit: Option<ColorEdit>,
    /// `background_image`, loaded.
    background: Option<(PathBuf, iced::widget::image::Handle)>,
    iced_theme: IcedTheme,
    layout: theme::Layout,
    layout_from_hyprland: bool,
    density: theme::Density,
    extras: theme::Extras,
    /// hyprland.conf's `animations {}` (none without the file), and the
    /// timings it and the Rice page's switches give.
    motion_conf: Option<motion::Conf>,
    motion: motion::Motion,
    /// The animation clock, set by `Frame` while something animates.
    now: std::time::Instant,
    /// Frames run until then: the end of the longest animation started.
    motion_until: Option<std::time::Instant>,
    /// When the theme files were last (re)read, "HH:MM", for the Rice page.
    theme_reloaded: String,
    /// Sound settings (config.toml `[sounds]`).
    sounds: sounds::Settings,
    /// The ring playing, and what for.
    ringer: Option<(sounds::Sound, sounds::Ringer)>,
    /// Networks that have been linked (so a sign-out elsewhere reads as
    /// "needs relink"), and the sync switches that are off (`wa:groups`).
    linked: Vec<String>,
    sync_off: Vec<String>,
    accounts: accounts::Panel,
    /// The call's video, by track: the latest frame of each camera
    /// (WhatsApp's ids start `wa-`).
    video: HashMap<String, VideoTile>,
    /// The call's video fills the chat pane (else a strip above the chat).
    video_big: bool,
    /// The integrations Aflos runs, and what each has said.
    integrations: integrations::Integrations,
    /// Check for updates: where it's got to.
    update: Updating,
    /// The chat we last said we're typing in, and when (sent once every 5 s).
    typed: Option<(String, std::time::Instant)>,
    /// Whether Aflos's window has focus (no notifications for the chat in view).
    window_focused: bool,
    /// Theme source files and their last-seen mtimes, polled for hot reload.
    theme_files: Vec<PathBuf>,
    theme_stamps: Vec<Option<std::time::SystemTime>>,
    /// `mesh-node` beside Aflos's own binary, when it's there; Aflos then opens
    /// with its identity screens (`mesh_ui`) before anything else.
    mesh_node: Option<PathBuf>,
    mesh: mesh_ui::Mesh,
    matrix_login: LoginForm,
    screen: Screen,
    /// Elapsed seconds driving the animated background.
    rain_time: f32,
    /// When the background's clock started: `rain_time` is the time since,
    /// so a late tick doesn't slow it down.
    rain_start: std::time::Instant,
    /// The window reports a zero size: minimised. The background stops.
    minimized: bool,
    /// The window is being dragged (`WINDOW_MOVED_MS` is recent). The
    /// background stops until it's been still for `MOVE_SETTLE_MS`.
    moving: bool,
    /// Files are being dragged over the window: the drop overlay shows.
    drop_hover: bool,
}

enum Screen {
    /// Before Aflos opens (its identity screens draw over this).
    Booting,
    LoggedIn(Session),
}

/// Matrix's sign-in form, on its Accounts card.
#[derive(Default, Clone)]
pub(crate) struct LoginForm {
    pub homeserver: String,
    pub username: String,
    pub password: String,
    /// Sent; waiting for the homeserver.
    pub busy: bool,
    pub error: Option<String>,
}

/// The new chat picker for an integration: a name to search its contacts,
/// or a number.
#[derive(Default)]
struct NewChat {
    /// The integration it starts a chat on.
    network: Network,
    query: String,
    contacts: Vec<aflos_integration::Contact>,
    /// Waiting for it to open the chat.
    busy: bool,
    error: Option<String>,
}

/// One camera in a call: its latest frame, already decoded (a handle from
/// pixels draws in the same frame, so swapping frames never blanks).
struct VideoTile {
    frame: iced::widget::image::Handle,
    /// Ours (the self view), drawn small.
    local: bool,
    /// When the last frame came; a camera that stops sending goes away.
    at: std::time::Instant,
    /// Whose it is, shown on it (Discord: a member's name, or their screen).
    label: Option<String>,
}

/// A camera that sent nothing for this long is off (or the call ended).
const VIDEO_STALE: std::time::Duration = std::time::Duration::from_millis(1500);
/// WhatsApp says when a video stops, and sends few frames of a still or
/// weak picture: its last frame stays up this long without a new one.
const WA_VIDEO_STALE: std::time::Duration = std::time::Duration::from_secs(10);

/// Whether a video tile is still showing (WhatsApp's ids start `wa-`).
fn video_live(id: &str, tile: &VideoTile) -> bool {
    if id.starts_with(crate::mesh_calls::TILE) {
        return true;
    }
    let stale = if id.starts_with("wa-") || id.starts_with("int-") {
        WA_VIDEO_STALE
    } else {
        VIDEO_STALE
    };
    tile.at.elapsed() < stale
}

/// `Fill` when `on`, else `Shrink`.
fn fill_if(on: bool) -> Length {
    if on { Length::Fill } else { Length::Shrink }
}

/// A GIF as one sprite sheet (its frames in a grid), drawn a frame at a time
/// by cropping. One image rather than one per frame, because iced evicts
/// images that weren't drawn last frame and re-decodes them on a worker,
/// which blanks a frame-per-image GIF between frames (it flashes).
struct Animation {
    sheet: iced::widget::image::Handle,
    /// One frame's size.
    frame: (u32, u32),
    cols: u32,
    count: u32,
    delay_ms: u64,
}

/// The voice note playing (or paused) in Aflos.
struct Player {
    /// Its media key (`wa-file:<id>`).
    key: String,
    /// Where it's paused, in samples of the original (while `out` is `None`).
    position: usize,
    out: Option<Playing>,
    /// Waiting for WhatsApp to decode it (or for it to be sped up).
    loading: bool,
}

/// A voice note coming out of the speaker.
struct Playing {
    _stream: aflos_core::PlaybackHandle,
    /// Samples still to play.
    left: Arc<std::sync::Mutex<std::collections::VecDeque<i16>>>,
    /// How many were queued, starting `from` samples into the original, at `speed`.
    queued: usize,
    from: usize,
    speed: f32,
}

impl Player {
    /// How far in it is, in samples of the original.
    fn position(&self) -> usize {
        match &self.out {
            Some(p) => {
                let played = p.queued.saturating_sub(p.left.lock().map(|l| l.len()).unwrap_or(0));
                p.from + (played as f32 * p.speed) as usize
            }
            None => self.position,
        }
    }
}

/// What's up over the shell. Opening one replaces the one before it.
enum Overlay {
    /// Someone's integration profile card: network, their id.
    Card(Network, String),
    PersonMenu(people::Person),
    /// The full-screen image: shown media key, bigger copy's key.
    Lightbox(String, Option<String>),
    AddFriend(AddFriend),
    JoinServer(JoinServer),
    /// The "+" menu.
    Create,
    /// A command's options, a bot's form, a poll.
    Form(FormState),
    /// The Ctrl+K jump palette, and its query.
    Jump(String),
    NewChat(NewChat),
    /// The forward picker: message web id, chat filter.
    Forward(String, String),
}

struct Session {
    /// Matrix, while it's signed in; it's optional, like the other networks.
    client: Option<Arc<AflosClient>>,
    rooms: Vec<RoomSummary>,
    selected_room: Option<OwnedRoomId>,
    timeline: Vec<TimelineMessage>,
    message_draft: text_editor::Content,
    /// Short notes in the bottom-right corner, oldest first.
    toasts: std::collections::VecDeque<Toast>,
    verification: Option<VerificationPrompt>,
    show_settings: bool,
    settings_page: SettingsPage,
    call: Option<CallUi>,
    members: Vec<MemberInfo>,
    my_profile: Option<MyProfile>,
    /// Your Aflos username, for the user panel when Matrix isn't signed in.
    mesh_name: Option<String>,
    /// Your Aflos ID: the user panel shows the picture you published.
    mesh_id: Option<String>,
    self_muted: bool,
    self_deafened: bool,
    backup: BackupUi,
    /// Audio device pickers (each list has [`DEFAULT_DEVICE`] first).
    input_devices: Vec<String>,
    output_devices: Vec<String>,
    selected_input: String,
    selected_output: String,
    /// From config.toml; shows the 🎧 Discord voice button when set.
    discord_voice: Option<theme::DiscordVoice>,
    /// The pane with the accent border.
    focused: Pane,
    show_members: bool,
    /// Home first, then one group per space (the rail).
    groups: Vec<SpaceGroup>,
    /// The space shown in the channel pane; `None` is Home.
    active_space: Option<OwnedRoomId>,
    /// The Aflos Space (SPEC-spaces) shown in the channel pane instead.
    active_mesh_space: Option<String>,
    /// An integration's section open in the channel pane (a server, its
    /// groups): its network and the section's id.
    active_section: Option<(Network, String)>,
    /// Which rail folders are expanded, by `folder_index`.
    folders_open: [bool; 4],
    /// Integrations' rail folders that are closed (they start open).
    folders_closed: Vec<Network>,
    /// Home's network chip; `None` is All.
    home_filter: Option<Network>,
    /// The emoji picker is open under the composer.
    emoji_open: bool,
    /// The sticker collection, when the picker is open in an Aflos chat.
    mesh_stickers: Vec<PathBuf>,
    /// An integration chat's custom emoji and stickers for the picker, and
    /// what's typed in its search.
    picks: Option<Picks>,
    pick_query: String,
    /// An integration's friends view in the chat pane, while open.
    int_friends: Option<integrations::panes::Friends>,
    /// The open integration chat's `/` commands, once asked for.
    commands: Option<(Network, String, Vec<aflos_integration::SlashCommand>)>,
    /// A voice note being recorded for an integration chat: where it goes.
    recording: Option<(WebChat, aflos_core::Recorder)>,
    /// The open Aflos chat's pages: the newest and the older ones scrolled
    /// up to.
    mesh_pages: mesh_dm::Pages,
    /// The pins pane beside an integration chat, while open.
    pins: Option<integrations::panes::Pins>,
    /// The search pane beside an integration chat, while open.
    search: Option<integrations::panes::Search>,
    /// The threads pane beside an integration chat, while open.
    threads: Option<integrations::panes::Threads>,
    /// The `@` or `#` being typed in an integration chat, and what it could be.
    suggest_query: String,
    suggestions: Vec<aflos_integration::Suggestion>,
    /// A file chosen in the composer, waiting to send (with the draft as caption).
    pending_attachment: Option<Attachment>,
    /// More files dropped at once, sent after it (without a caption).
    queued_attachments: Vec<Attachment>,
    /// Show the composer's one-time tip to paste files (`paste_tip_due`).
    paste_tip: bool,
    /// A file send is in flight (so the send button waits).
    sending_attachment: bool,
    /// The message under the mouse (its web id), for the action bar.
    hovered: Option<String>,
    /// The message whose quick-reaction strip is open.
    reacting: Option<String>,
    /// The message the next send replies to: (web id, quote).
    replying: Option<(String, aflos_core::Quote)>,
    /// Playing GIFs' frames, by media key (their first frame is in `images`).
    animations: HashMap<String, Animation>,
    /// The GIF clock, advanced by `MediaTick`.
    anim_ms: u64,
    /// Decoded voice notes (48 kHz mono), by media key.
    voice_pcm: HashMap<String, Arc<Vec<i16>>>,
    /// The voice note playing (or paused) in Aflos.
    player: Option<Player>,
    /// Voice note speed: 1, 1.5 or 2.
    voice_speed: f32,
    /// Archived chats are listed (under Home).
    show_archived: bool,
    /// The integration chat whose Delete is waiting for a yes.
    confirm_delete: Option<String>,
    /// The Discord text channel or DM shown in the chat pane (through the
    /// hidden client) instead of `selected_room`.
    web_chat: Option<WebChat>,
    /// In an Aflos chat: the messages that are ours (deleted for everyone; in
    /// a WhatsApp or Discord chat just for drawing them as ours),
    /// the ones that can be edited (ours, without files), each message's
    /// small mark ("sending · edited · late"), and the one being edited.
    mesh_mine: std::collections::HashSet<String>,
    /// Each integration's message actions (its hello), for the hover bar.
    int_actions: HashMap<Network, Vec<aflos_integration::Action>>,
    mesh_editable: std::collections::HashSet<String>,
    /// The open Aflos chat's pinned messages, by ID (SPEC-pins).
    mesh_pinned: std::collections::HashSet<String>,
    /// We may pin there: anyone in a chat, the owner or an admin in a Space.
    mesh_may_pin: bool,
    web_marks: HashMap<String, String>,
    editing: Option<String>,
    /// Who's typing, per room.
    typing: HashMap<OwnedRoomId, Vec<String>>,
    /// Why the open room's messages didn't load (shown in place, with Retry).
    load_error: Option<String>,
    /// Downloaded images by media key; `None` while loading.
    images: HashMap<String, Option<iced::widget::image::Handle>>,
    /// An integration chat's older pages (P3): the chat, the pages loaded so
    /// far, the latest it sent, the oldest id asked about, and whether
    /// there's more.
    int_history: integrations::chats::History,
    /// The dialog, menu or picker up over the shell: one at a time.
    overlay: Option<Overlay>,
    /// The open dialog's pop-in, restarted whenever a different one opens.
    overlay_anim: iced::animation::Animation<bool>,
    /// Each pane's border fading to or from the accent, by `Pane`.
    focus_anim: [iced::animation::Animation<bool>; 4],
    /// The channel and chat panes sliding in after a space switch, and
    /// which way (-1 or 1, from the rail order).
    space_anim: iced::animation::Animation<bool>,
    space_dir: f32,
    /// A side pane (members, pins, search, threads) growing in.
    side_anim: iced::animation::Animation<bool>,
    /// Settings swapping in over the shell.
    settings_anim: iced::animation::Animation<bool>,
    /// The hovered message's action bar fading in.
    hover_anim: iced::animation::Animation<bool>,
    /// The message that just arrived live, and when: it rises in.
    entering: Option<(String, std::time::Instant)>,
    /// Images that just finished downloading, and when: they fade in.
    /// Empty with fades off.
    image_at: HashMap<String, std::time::Instant>,
    /// Our note on the open profile card (P2), being typed.
    card_note: String,
    /// Avatar thumbnails by media key; `None` while loading.
    avatars: HashMap<String, Option<iced::widget::image::Handle>>,
}

/// Text input id of the jump palette, to focus it on open.
const JUMP_INPUT: &str = "jump";
const FORWARD_INPUT: &str = "forward";
const NEW_CHAT_INPUT: &str = "new-chat";

/// Text input id of the message composer, to refocus after picking an emoji.
const COMPOSER_INPUT: &str = "composer";

/// Puts the cursor in the message box (on opening a chat, picking an emoji).
/// The composer's text, without the trailing newline the editor may keep.
fn draft(session: &Session) -> String {
    session.message_draft.text().trim_end().to_owned()
}

fn focus_composer() -> Task<Message> {
    iced::widget::operation::focus(iced::widget::Id::new(COMPOSER_INPUT))
}

/// What a form being filled in is for.
#[derive(Debug, Clone)]
enum FormFor {
    /// A command's options: (chat, command id).
    Command(String, String),
    /// A bot's form, by its id.
    Modal(String),
    /// A new poll in an Aflos chat (SPEC-polls).
    MeshPoll(String),
}

/// A form on screen: a command's options or a bot's form.
#[derive(Debug, Clone)]
struct FormState {
    network: Network,
    target: FormFor,
    title: String,
    fields: Vec<aflos_integration::FormField>,
    values: Vec<String>,
}

impl FormState {
    fn new(network: Network, target: FormFor, title: String, fields: Vec<aflos_integration::FormField>) -> Self {
        let values = fields.iter().map(|f| f.value.clone()).collect();
        Self { network, target, title, fields, values }
    }

    /// A command's options as fields: choices as a menu, yes/no for a switch.
    fn for_command(network: Network, chat: String, command: &aflos_integration::SlashCommand) -> Self {
        let fields = command
            .options
            .iter()
            .map(|o| {
                let choices = if o.kind == "boolean" {
                    ["true", "false"].map(|v| aflos_integration::Choice { value: v.into(), label: v.into(), description: String::new() }).to_vec()
                } else {
                    o.choices.clone()
                };
                aflos_integration::FormField {
                    id: o.name.clone(),
                    label: if o.description.is_empty() { o.name.clone() } else { format!("{} — {}", o.name, o.description) },
                    kind: if choices.is_empty() { "short".into() } else { "choice".into() },
                    required: o.required,
                    placeholder: o.kind.clone(),
                    value: String::new(),
                    choices,
                }
            })
            .collect();
        Self::new(network, FormFor::Command(chat, command.id.clone()), format!("/{}", command.name), fields)
    }
}

/// An integration chat's custom emoji and stickers ([`aflos_integration::Event::Emojis`]).
#[derive(Debug, Clone)]
struct Picks {
    network: Network,
    chat: String,
    emoji: Vec<aflos_integration::Pickable>,
    stickers: Vec<aflos_integration::Pickable>,
}

impl Picks {
    /// What the picker shows for `query` (a name's part): 64 emoji, 16 stickers.
    fn shown<'a>(&'a self, query: &str) -> (Vec<&'a aflos_integration::Pickable>, Vec<&'a aflos_integration::Pickable>) {
        let q = query.trim().to_lowercase();
        let hit = |x: &&aflos_integration::Pickable| q.is_empty() || x.name.to_lowercase().contains(&q);
        (self.emoji.iter().filter(hit).take(64).collect(), self.stickers.iter().filter(hit).take(16).collect())
    }

    /// Asks for the pictures of what's shown.
    fn fetch(&self, query: &str, images: &mut HashMap<String, Option<iced::widget::image::Handle>>, clients: &Clients) {
        let (emoji, stickers) = self.shown(query);
        for x in emoji.into_iter().chain(stickers) {
            let url = integrations::chats::url(self.network, aflos_integration::FetchForm::Original, &x.key);
            if !images.contains_key(&url) {
                match cache::get(cache::Kind::Media, &url) {
                    Some(bytes) => {
                        images.insert(url, Some(iced::widget::image::Handle::from_bytes(bytes)));
                    }
                    None => {
                        images.insert(url.clone(), None);
                        clients.fetch_media(&url);
                    }
                }
            }
        }
    }
}

/// A small curated set for the composer's emoji picker; expand if it's missed.
const EMOJI: &[&str] = &[
    "😀", "😂", "🙂", "😉", "😍", "😘", "😎", "🤔", "😅", "😭", "😡", "🥳", "😴", "🙄", "😇", "🤗",
    "👍", "👎", "👏", "🙏", "💪", "👌", "🤝", "🫶", "❤️", "🔥", "✨", "🎉", "💯", "😢", "😱", "🤷",
];

/// How many matches the jump palette lists.
const JUMP_RESULTS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsPage {
    Accounts,
    Integrations,
    Privacy,
    Rice,
    Keybinds,
    Voice,
    Sounds,
}

/// A color being edited: its theme.toml key, the hex field as typed, and HSL
/// kept here so the hue stays put while the color is grey.
#[derive(Debug, Clone)]
struct ColorEdit {
    key: &'static str,
    hex: String,
    hsl: [f32; 3],
}

/// Check for updates, as the Settings footer shows it.
#[derive(Debug, Clone, PartialEq)]
enum Updating {
    Idle,
    Checking,
    UpToDate,
    Available(update::Release),
    Installing(String),
    Failed(String),
}

/// The Rice page's switches.
#[derive(Debug, Clone, Copy)]
enum Extra {
    Translucent,
    Tags,
    PlainText,
    Bubbles,
    Motion,
    MotionFollow,
    MotionWindows,
    MotionWorkspaces,
    MotionBorder,
    MotionFade,
}

/// The tiled shell's panes, for focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pane {
    Rail,
    Channels,
    Chat,
    Members,
}

/// Sentinel shown in the device pickers for "use the system default".
const DEFAULT_DEVICE: &str = "(System default)";

/// Secure Backup UI state, shown in settings.
#[derive(Default)]
struct BackupUi {
    status: Option<BackupStatus>,
    /// A freshly generated recovery key to show the user once.
    new_key: Option<String>,
    /// The recovery key the user is typing to restore.
    key_input: String,
    busy: bool,
    message: Option<String>,
}

impl Session {
    /// Puts up a toast. The same text again just restarts its clock.
    fn toast(&mut self, kind: ToastKind, text: impl Into<String>) {
        let text = text.into();
        let at = std::time::Instant::now();
        if let Some(last) = self.toasts.back_mut().filter(|t| t.text == text) {
            (last.kind, last.at) = (kind, at);
            return;
        }
        let id = self.toasts.back().map_or(0, |t| t.id + 1);
        self.toasts.push_back(Toast { id, kind, text, at });
        if self.toasts.len() > TOASTS {
            self.toasts.pop_front();
        }
    }

    fn new(client: Option<Arc<AflosClient>>) -> Self {
        Self {
            client,
            rooms: Vec::new(),
            selected_room: None,
            timeline: Vec::new(),
            message_draft: text_editor::Content::new(),
            toasts: std::collections::VecDeque::new(),
            verification: None,
            show_settings: false,
            settings_page: SettingsPage::Rice,
            call: None,
            members: Vec::new(),
            my_profile: None,
            mesh_name: None,
            mesh_id: None,
            self_muted: false,
            self_deafened: false,
            backup: BackupUi::default(),
            input_devices: Vec::new(),
            output_devices: Vec::new(),
            selected_input: DEFAULT_DEVICE.to_string(),
            selected_output: DEFAULT_DEVICE.to_string(),
            discord_voice: theme::load_discord_voice(&config_path()),
            focused: Pane::Chat,
            show_members: true,
            groups: Vec::new(),
            active_space: None,
            active_mesh_space: None,
            active_section: None,
            folders_open: [true; 4],
            folders_closed: Vec::new(),
            home_filter: None,
            emoji_open: false,
            mesh_stickers: Vec::new(),
            picks: None,
            pick_query: String::new(),
            threads: None,
            search: None,
            pins: None,
            recording: None,
            mesh_pages: mesh_dm::Pages::default(),
            commands: None,
            int_friends: None,
            suggest_query: String::new(),
            suggestions: Vec::new(),
            pending_attachment: None,
            queued_attachments: Vec::new(),
            paste_tip: false,
            sending_attachment: false,
            hovered: None,
            reacting: None,
            replying: None,
            animations: HashMap::new(),
            anim_ms: 0,
            voice_pcm: HashMap::new(),
            player: None,
            voice_speed: 1.0,
            show_archived: false,
            confirm_delete: None,
            web_chat: None,
            mesh_mine: Default::default(),
            int_actions: HashMap::new(),
            mesh_editable: Default::default(),
            mesh_pinned: Default::default(),
            mesh_may_pin: false,
            web_marks: HashMap::new(),
            editing: None,
            typing: HashMap::new(),
            load_error: None,
            images: HashMap::new(),
            overlay: None,
            overlay_anim: iced::animation::Animation::new(true),
            focus_anim: [Pane::Rail, Pane::Channels, Pane::Chat, Pane::Members].map(|pane| iced::animation::Animation::new(pane == Pane::Chat)),
            space_anim: iced::animation::Animation::new(true),
            space_dir: 1.0,
            side_anim: iced::animation::Animation::new(true),
            settings_anim: iced::animation::Animation::new(true),
            hover_anim: iced::animation::Animation::new(true),
            entering: None,
            image_at: HashMap::new(),
            int_history: Default::default(),
            card_note: String::new(),
            avatars: HashMap::new(),
        }
    }
}

/// A file chosen in the composer, ready to send.
#[derive(Debug, Clone)]
struct Attachment {
    filename: String,
    mime: String,
    data: Vec<u8>,
    /// Where it was picked from; `None` for a pasted picture.
    path: Option<PathBuf>,
    /// A picture's preview for the composer, made once.
    preview: Option<iced::widget::image::Handle>,
}

/// The largest file Aflos sends, on any network (dm D12).
const MAX_ATTACHMENT: u64 = 100 * 1024 * 1024;

impl Attachment {
    fn new(filename: String, mime: String, data: Vec<u8>, path: Option<PathBuf>) -> Self {
        let preview = mime.starts_with("image/").then(|| iced::widget::image::Handle::from_bytes(data.clone()));
        Self { filename, mime, data, path, preview }
    }
}

/// Reads a picked or dropped file, refusing folders and anything over
/// [`MAX_ATTACHMENT`] before reading it in.
fn read_attachment(path: &std::path::Path) -> Result<Attachment, String> {
    let filename = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let meta = std::fs::metadata(path).map_err(|e| format!("Couldn't read {filename}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("{filename} is a folder; drop files instead."));
    }
    if meta.len() > MAX_ATTACHMENT {
        return Err(format!("{filename} is {}, over the 100 MB Aflos sends.", human_size(meta.len())));
    }
    let data = std::fs::read(path).map_err(|e| format!("Couldn't read {filename}: {e}"))?;
    let mime = mime_guess_from(&filename);
    Ok(Attachment::new(filename, mime, data, Some(path.to_owned())))
}

/// What Ctrl+V found on the clipboard besides text.
#[derive(Debug, Clone)]
enum Pasted {
    /// Copied files (a file manager's `text/uri-list`, or Explorer's list),
    /// each read in or refused, and the clipboard's text, which the composer
    /// may have pasted too (some file managers offer the paths as text).
    Files(Vec<Result<Attachment, String>>, Option<String>),
    /// A picture (a screenshot), or nothing.
    Image(Option<Attachment>),
}

/// Reads the clipboard for Ctrl+V: copied files if there are any, else a
/// picture. `arboard` reads the file list on Wayland, X11 and Windows.
fn pasted() -> Pasted {
    let Ok(mut clipboard) = arboard::Clipboard::new() else { return Pasted::Image(None) };
    match clipboard.get().file_list() {
        Ok(paths) if !paths.is_empty() => Pasted::Files(read_files(&paths), clipboard.get_text().ok()),
        _ => Pasted::Image(clipboard_image()),
    }
}

/// Each pasted file read in, with the same checks as a drop.
fn read_files(paths: &[PathBuf]) -> Vec<Result<Attachment, String>> {
    paths.iter().map(|path| read_attachment(path)).collect()
}

/// Attaches pasted files (the ones that could be read) and says why the
/// others weren't. Returns how many were attached.
fn attach_files(session: &mut Session, read: Vec<Result<Attachment, String>>) -> usize {
    let mut attached = 0;
    let mut refused = Vec::new();
    for file in read {
        match file {
            Ok(attachment) => {
                let before = (session.pending_attachment.is_some(), session.queued_attachments.len());
                attach(session, attachment);
                attached += usize::from(before != (session.pending_attachment.is_some(), session.queued_attachments.len()));
            }
            Err(why) => refused.push(why),
        }
    }
    if !refused.is_empty() {
        session.toast(ToastKind::Warn, refused.join(" "));
    }
    attached
}

/// Files can't be dropped on Aflos under Wayland yet (winit#4571), so the
/// composer says once to paste them instead, until it's closed or used.
const PASTE_TIP_SEEN: &str = "paste-tip-seen";

fn paste_tip_due() -> bool {
    cfg!(target_os = "linux")
        && std::env::var_os("WAYLAND_DISPLAY").is_some()
        && !config_dir().join(PASTE_TIP_SEEN).exists()
}

fn paste_tip_done(session: &mut Session) {
    if std::mem::take(&mut session.paste_tip) {
        let _ = std::fs::create_dir_all(config_dir());
        let _ = std::fs::write(config_dir().join(PASTE_TIP_SEEN), b"");
    }
}

/// Where files dropped on the window would go.
#[derive(Debug, PartialEq)]
enum DropTarget {
    /// The open chat, by name.
    Chat(String),
    /// The open chat is on a network Aflos can't send files to yet.
    NoFiles(&'static str),
    /// No chat is open.
    Nowhere,
}

fn drop_target(session: &Session) -> DropTarget {
    match &session.web_chat {
        Some(chat) if chat.network == Network::Discord => DropTarget::NoFiles("Discord"),
        Some(chat) => DropTarget::Chat(chat.name.clone()),
        None => match &session.selected_room {
            Some(id) => DropTarget::Chat(
                session.rooms.iter().find(|r| &r.id == id).map(|r| r.name.clone()).unwrap_or_else(|| "this chat".into()),
            ),
            None => DropTarget::Nowhere,
        },
    }
}

/// Adds a picked, pasted or dropped file to the composer: the first waits
/// with the draft as its caption, more queue behind it. A chat that can't
/// take files says so instead.
fn attach(session: &mut Session, attachment: Attachment) {
    if let DropTarget::NoFiles(network) = drop_target(session) {
        session.toast(ToastKind::Warn, format!("{network} chats can't take files in Aflos yet, so nothing was attached."));
        return;
    }
    if session.pending_attachment.is_none() {
        session.pending_attachment = Some(attachment);
    } else {
        session.queued_attachments.push(attachment);
    }
}

/// When the window last moved, in ms since the Unix epoch: kept by the
/// event listener (which can't hold state), read by `MoveSettle`.
static WINDOW_MOVED_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// How long the window must be still before the background goes on.
const MOVE_SETTLE_MS: u64 = 300;

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Whether the background animates: on, and the window open and
/// not being dragged. It's drawn (still) either way.
fn rain_running(state: &App) -> bool {
    state.extras.digital_rain && !state.minimized && !state.moving
}

/// Whether frames should run: an animation is under way and the window is
/// open and still. Motion off never starts one, so this stays false.
fn motion_running(state: &App) -> bool {
    let busy = state.motion_until.is_some_and(|until| state.now < until) || state.motion.layers.on && typing_shown(state);
    busy && !state.minimized && !state.moving
}

/// Whether the open chat shows someone typing: its dots pulse while it does.
fn typing_shown(state: &App) -> bool {
    let Screen::LoggedIn(s) = &state.screen else { return false };
    match &s.web_chat {
        Some(c) if c.network == Network::Mesh => !mesh_dm::typing(state, &c.id).is_empty(),
        Some(c) if matches!(c.network, Network::Integration(_)) => !integrations::typing(state, c.network, &c.id).is_empty(),
        Some(_) => false,
        None => s.selected_room.as_ref().and_then(|r| s.typing.get(r)).is_some_and(|names| !names.is_empty()),
    }
}

/// Re-reads the motion timings after the config or Rice page changed.
/// Off: anything mid-way stops at its end state.
fn refresh_motion(state: &mut App) {
    state.motion = motion::Motion::resolve(state.motion_conf.as_ref(), state.extras.motion());
    if !state.extras.motion {
        state.motion_until = None;
    }
}

/// What the shell shows, before and after a message, so `step` can start
/// the animations for whatever changed.
#[derive(PartialEq)]
struct Marks {
    overlay: Option<std::mem::Discriminant<Overlay>>,
    focused: Pane,
    /// The rail selection, and its place on the rail.
    space: (String, usize),
    /// Which side pane is open: 0 none, then pins, search, threads, members.
    side: u8,
    settings: bool,
    hovered: Option<String>,
    /// The open chat and its newest message, to spot one arriving live.
    newest: (String, Option<String>),
    /// The newest toast and when it went up (a repeat restarts its clock).
    toast: Option<(u64, std::time::Instant)>,
}

impl Marks {
    fn of(state: &App) -> Option<Self> {
        let Screen::LoggedIn(s) = &state.screen else { return None };
        let at = s.groups.iter().position(|g| g.id() == s.active_space.as_ref()).unwrap_or(0);
        // ponytail: Mesh spaces and integration sections slide forward; order them on the rail if it matters.
        let at = at + usize::from(s.active_mesh_space.is_some() || s.active_section.is_some()) * s.groups.len();
        let side = match () {
            _ if s.pins.is_some() => 1,
            _ if s.search.is_some() => 2,
            _ if s.threads.is_some() => 3,
            _ if s.show_members => 4,
            _ => 0,
        };
        Some(Self {
            overlay: s.overlay.as_ref().map(std::mem::discriminant),
            focused: s.focused,
            space: (format!("{:?}{:?}{:?}", s.active_space, s.active_mesh_space, s.active_section), at),
            side,
            settings: s.show_settings,
            hovered: s.hovered.clone(),
            newest: (format!("{:?}{:?}", s.selected_room, s.web_chat.as_ref().map(|c| &c.id)), s.timeline.last().and_then(hover_id)),
            toast: s.toasts.back().map(|t| (t.id, t.at)),
        })
    }
}

/// Starts each animation whose state changed (UI-POLISH §1.8). With motion
/// off the specs are off, so these all sit at their end state.
fn start_motion(state: &mut App, before: &Marks, after: &Marks) {
    if before == after {
        return;
    }
    let m = state.motion;
    let mut started = Vec::new();
    let Screen::LoggedIn(s) = &mut state.screen else { return };
    let now = std::time::Instant::now();
    if after.overlay.is_some() && after.overlay != before.overlay {
        s.overlay_anim = m.windows_in.anim(false).go(true, now);
        started.push(m.windows_in);
    }
    if after.focused != before.focused {
        s.focus_anim[before.focused as usize] = m.border.anim(true).go(false, now);
        s.focus_anim[after.focused as usize] = m.border.anim(false).go(true, now);
        started.push(m.border);
    }
    if after.space.0 != before.space.0 {
        s.space_dir = if after.space.1 < before.space.1 { -1.0 } else { 1.0 };
        s.space_anim = m.workspaces.anim(false).go(true, now);
        started.push(m.workspaces);
    }
    // ponytail: a closing side pane goes at once; keep it to animate out if that jars.
    if after.side != 0 && after.side != before.side {
        s.side_anim = m.windows_in.anim(false).go(true, now);
        started.push(m.windows_in);
    }
    if after.settings != before.settings {
        s.settings_anim = m.windows_in.anim(false).go(true, now);
        started.push(m.windows_in);
    }
    if after.hovered.is_some() && after.hovered != before.hovered {
        s.hover_anim = m.fade.anim(false).go(true, now);
        started.push(m.fade);
    }
    // Only a message that arrives in the open chat: never a chat switch,
    // a first load or older history (that leaves the newest alone).
    if after.newest.0 == before.newest.0 && before.newest.1.is_some() && after.newest.1 != before.newest.1 {
        s.entering = after.newest.1.clone().map(|id| (id, now));
        started.push(m.layers);
    }
    if after.toast.is_some() && after.toast != before.toast {
        started.push(m.fade);
    }
    for spec in started {
        animate(state, spec);
    }
}

/// Starts the clock for an animation of `spec` beginning now: frames run
/// until it ends. Returns the start instant; nothing runs for a group that's off.
fn animate(state: &mut App, spec: motion::Spec) -> std::time::Instant {
    let now = std::time::Instant::now();
    state.now = now;
    if spec.on {
        let end = now + std::time::Duration::from_millis(u64::from(spec.ms));
        state.motion_until = Some(state.motion_until.map_or(end, |until| until.max(end)));
    }
    now
}

/// The clipboard's image (a screenshot, say) as a PNG attachment.
fn clipboard_image() -> Option<Attachment> {
    let image = arboard::Clipboard::new().ok()?.get_image().ok()?;
    let pixels = image::RgbaImage::from_raw(image.width as u32, image.height as u32, image.bytes.into_owned())?;
    let mut data = Vec::new();
    pixels.write_to(&mut std::io::Cursor::new(&mut data), image::ImageFormat::Png).ok()?;
    let filename = format!("screenshot-{}.png", Local::now().format("%Y%m%d-%H%M%S"));
    let mime = "image/png".to_string();
    Some(Attachment::new(filename, mime, data, None))
}

/// A best-effort MIME type from a filename's extension (images and the common
/// ones), else a generic binary type. ponytail: small built-in map; the
/// backends re-sniff as needed.
fn mime_guess_from(filename: &str) -> String {
    let ext = filename.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "ogg" | "oga" => "audio/ogg",
        "pdf" => "application/pdf",
        "txt" => "text/plain",
        _ => "application/octet-stream",
    };
    mime.to_string()
}

/// A chat from a hidden web client (a Discord channel or DM, a WhatsApp
/// chat), as the chat pane needs it.
#[derive(Debug, Clone, PartialEq)]
struct WebChat {
    network: Network,
    id: String,
    name: String,
    /// One-to-one (a Discord DM, a WhatsApp chat with one person): @ icon, call button.
    dm: bool,
}

/// `Clients` from `App`'s fields (a macro, so it can sit beside a `&mut` session).
macro_rules! clients {
    ($state:expr) => {
        Clients {
            mesh: $state.mesh.node.as_ref(),
            spaces: &$state.mesh.spaces,
            integrations: &$state.integrations,
        }
    };
}

/// The hidden web clients, for sending a web chat's actions to its own.
/// Built from `App`'s fields, so it can sit beside a `&mut` session.
struct Clients<'a> {
    mesh: Option<&'a mesh::Node>,
    /// For a channel's mentions.
    spaces: &'a [mesh::Space],
    integrations: &'a integrations::Integrations,
}

impl Clients<'_> {
    /// Streams the chat's messages into the timeline; false if its client
    /// isn't running.
    fn open(&self, chat: &WebChat) -> bool {
        match chat.network {
            Network::Mesh => self.mesh.map(|n| mesh_spaces::open(n, &chat.id)).is_some(),
            Network::Integration(_) => {
                let open = aflos_integration::Cmd::Open {
                    chat: Some(chat.id.clone()),
                };
                self.integrations.send(chat.network, open).is_some()
            }
            Network::Matrix | Network::Discord => false,
        }
    }
    fn close(&self, chat: &WebChat) {
        match chat.network {
            Network::Integration(_) => self
                .integrations
                .send(chat.network, aflos_integration::Cmd::Open { chat: None })
                .map(drop),
            // Opening another chat is enough for mesh-node.
            Network::Mesh | Network::Matrix | Network::Discord => None,
        };
    }
    /// `reply_to` (a web message id) quotes that message; WhatsApp and Aflos.
    fn send(&self, chat: &WebChat, text: &str, reply_to: Option<&str>) -> bool {
        match chat.network {
            Network::Mesh => self.mesh.map(|n| mesh_spaces::send(n, self.spaces, &chat.id, text, reply_to)).is_some(),
            Network::Integration(_) => {
                let send = aflos_integration::Cmd::Send {
                    chat: chat.id.clone(),
                    text: text.to_owned(),
                    reply_to: reply_to.map(str::to_owned),
                };
                self.integrations.send(chat.network, send).is_some()
            }
            Network::Matrix | Network::Discord => false,
        }
    }
    /// Aflos's own files through mesh-node; integrations' media through them.
    fn fetch_media(&self, url: &str) {
        if let Some(rest) = url.strip_prefix("mesh-file:") {
            // `<chat>:<message>:<index>`, a channel's chat holding a `:` too;
            // it comes back as `DmFile` (mesh_dm).
            let mut parts = rest.rsplitn(3, ':');
            if let (Some(Ok(index)), Some(message), Some(chat), Some(node)) = (parts.next().map(str::parse), parts.next(), parts.next(), self.mesh) {
                mesh_spaces::fetch(node, chat, message, index);
            }
        } else if url.starts_with("int:") {
            integrations::chats::fetch(self, url);
        }
    }
}

/// A picture a hidden client fetched: into whichever cache is waiting for it.
fn web_media_loaded(state: &mut App, url: String, bytes: Result<Vec<u8>, String>) -> Task<Message> {
    let Screen::LoggedIn(session) = &state.screen else {
        return Task::none();
    };
    let pending = |map: &HashMap<String, Option<iced::widget::image::Handle>>| matches!(map.get(&url), Some(None));
    if pending(&session.avatars) {
        update(state, Message::AvatarLoaded(url, bytes))
    } else if pending(&session.images) {
        update(state, Message::ImageLoaded(url, bytes))
    } else {
        Task::none()
    }
}

/// Plays a decoded voice note from `from` (samples of the original) at the
/// chosen speed on the chosen speaker, replacing whatever was playing. A
/// speed it hasn't been stretched to yet is worked out off the UI thread
/// first (`VoiceStretched` then plays it).
fn play_voice(session: &mut Session, key: String, from: usize) -> Task<Message> {
    let Some(pcm) = session.voice_pcm.get(&key).cloned() else {
        return Task::none();
    };
    session.player = None; // stops the old stream first
    let speed = session.voice_speed;
    let from = from.min(pcm.len());
    let source = if speed == 1.0 {
        pcm
    } else if let Some(fast) = session.voice_pcm.get(&stretched_key(&key, speed)) {
        fast.clone()
    } else {
        session.player = Some(Player { key: key.clone(), position: from, out: None, loading: true });
        return Task::perform(async move { Arc::new(aflos_core::time_stretch(&pcm, speed)) }, move |samples| {
            Message::VoiceStretched { key: key.clone(), speed, samples, from }
        });
    };
    let start = ((from as f32 / speed) as usize).min(source.len());
    let device = (session.selected_output != DEFAULT_DEVICE).then(|| session.selected_output.clone());
    match aflos_core::start_playback(device) {
        Ok((stream, left)) => {
            if let Ok(mut left) = left.lock() {
                left.extend(&source[start..]);
            }
            let playing = Playing { _stream: stream, left, queued: source.len() - start, from, speed };
            session.player = Some(Player { key, position: from, out: Some(playing), loading: false });
        }
        Err(err) => session.toast(ToastKind::Error, format!("Couldn't play it: {err}")),
    }
    Task::none()
}

/// Where a voice note sped up to `speed` is kept in `voice_pcm`.
fn stretched_key(key: &str, speed: f32) -> String {
    format!("{key}@{speed}")
}

/// What a toast is about: its colour, icon and how long it stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Ok,
    Warn,
    Error,
}

impl ToastKind {
    /// How long it stays up. An error also goes when it's clicked.
    fn lasts(self) -> std::time::Duration {
        std::time::Duration::from_millis(match self {
            ToastKind::Info | ToastKind::Ok => 3500,
            ToastKind::Warn => 6000,
            ToastKind::Error => 12000,
        })
    }
}

/// A note in the corner: "Copied.", "Forwarding…", an error.
struct Toast {
    id: u64,
    kind: ToastKind,
    text: String,
    at: std::time::Instant,
}

/// The most toasts up at once; a new one pushes the oldest out.
const TOASTS: usize = 3;

/// How often `MediaTick` fires (a GIF frame is ~83 ms).
const MEDIA_TICK_MS: u64 = 80;

/// Shows a GIF: its first frame as the still in `images`, all of them in
/// `animations`.
fn show_frames(
    images: &mut HashMap<String, Option<iced::widget::image::Handle>>,
    animations: &mut HashMap<String, Animation>,
    key: &str,
    delay_ms: u64,
    frames: Vec<Vec<u8>>,
) {
    let decoded = frames.iter().filter_map(|f| image::load_from_memory(f).ok().map(|i| i.to_rgba8())).collect();
    show_decoded(images, animations, key, delay_ms, decoded);
}

fn show_decoded(
    images: &mut HashMap<String, Option<iced::widget::image::Handle>>,
    animations: &mut HashMap<String, Animation>,
    key: &str,
    delay_ms: u64,
    decoded: Vec<image::RgbaImage>,
) {
    let Some(first) = decoded.first() else {
        return;
    };
    let still = iced::widget::image::Handle::from_rgba(first.width(), first.height(), first.as_raw().clone());
    let (w, h) = first.dimensions();
    let count = decoded.len() as u32;
    let cols = (count as f32).sqrt().ceil() as u32;
    let mut sheet = image::RgbaImage::new(w * cols, h * count.div_ceil(cols));
    for (i, frame) in (0..).zip(&decoded) {
        image::imageops::replace(&mut sheet, frame, i64::from(i % cols * w), i64::from(i / cols * h));
    }
    let sheet = iced::widget::image::Handle::from_rgba(sheet.width(), sheet.height(), sheet.into_raw());
    images.insert(key.to_string(), Some(still));
    animations.insert(key.to_string(), Animation { sheet, frame: (w, h), cols, count, delay_ms: delay_ms.max(20) });
}

/// A downloaded picture: animated (GIF, APNG, WebP: stickers, Discord GIFs) plays, the rest is a still.
fn show_image(
    images: &mut HashMap<String, Option<iced::widget::image::Handle>>,
    animations: &mut HashMap<String, Animation>,
    key: &str,
    bytes: Vec<u8>,
) {
    match animated_frames(&bytes) {
        Some((delay_ms, frames)) => show_decoded(images, animations, key, delay_ms, frames),
        None => {
            images.insert(key.to_string(), Some(iced::widget::image::Handle::from_bytes(bytes)));
        }
    }
}

/// Largest frame side an animation keeps; frames live decoded in one sprite sheet.
const ANIM_MAX_SIDE: u32 = 256;
/// ponytail: frames past this are dropped (a long GIF loops early); stream frames if that shows.
const ANIM_MAX_FRAMES: usize = 150;

/// An animated picture's frames (shrunk to `ANIM_MAX_SIDE`) and its first frame's delay;
/// `None` for a still or anything that isn't GIF, APNG or animated WebP.
fn animated_frames(bytes: &[u8]) -> Option<(u64, Vec<image::RgbaImage>)> {
    use image::AnimationDecoder as _;
    let cursor = std::io::Cursor::new(bytes);
    let frames = match image::guess_format(bytes).ok()? {
        image::ImageFormat::Gif => image::codecs::gif::GifDecoder::new(cursor).ok()?.into_frames(),
        image::ImageFormat::Png => {
            let png = image::codecs::png::PngDecoder::new(cursor).ok()?;
            if !png.is_apng().ok()? {
                return None;
            }
            png.apng().ok()?.into_frames()
        }
        image::ImageFormat::WebP => {
            let webp = image::codecs::webp::WebPDecoder::new(cursor).ok()?;
            if !webp.has_animation() {
                return None;
            }
            webp.into_frames()
        }
        _ => return None,
    };
    let frames: Vec<image::Frame> = frames.take(ANIM_MAX_FRAMES).collect::<Result<_, _>>().ok()?;
    if frames.len() < 2 {
        return None;
    }
    let (num, den) = frames[0].delay().numer_denom_ms();
    let delay_ms = u64::from(num / den.max(1)).max(20);
    let shrink = |img: image::RgbaImage| {
        let (w, h) = img.dimensions();
        if w.max(h) <= ANIM_MAX_SIDE {
            return img;
        }
        let scale = ANIM_MAX_SIDE as f32 / w.max(h) as f32;
        let (nw, nh) = (((w as f32 * scale) as u32).max(1), ((h as f32 * scale) as u32).max(1));
        image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle)
    };
    Some((delay_ms, frames.into_iter().map(|f| shrink(f.into_buffer())).collect()))
}

/// GIF frames for the disk cache: the delay, then each frame length-prefixed.
fn pack_frames(delay_ms: u64, frames: &[Vec<u8>]) -> Vec<u8> {
    let mut out = (delay_ms as u32).to_le_bytes().to_vec();
    for frame in frames {
        out.extend((frame.len() as u32).to_le_bytes());
        out.extend(frame);
    }
    out
}

fn unpack_frames(bytes: &[u8]) -> Option<(u64, Vec<Vec<u8>>)> {
    let word = |b: &[u8]| b.get(..4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]) as usize);
    let delay = word(bytes)? as u64;
    let (mut rest, mut frames) = (&bytes[4..], Vec::new());
    while !rest.is_empty() {
        let len = word(rest)?;
        frames.push(rest.get(4..4 + len)?.to_vec());
        rest = &rest[4 + len..];
    }
    (!frames.is_empty()).then_some((delay, frames))
}

/// The image to draw for `key`: a GIF's current frame (cropped out of its
/// sprite sheet), else the downloaded picture.
fn drawn_image(session: &Session, key: &str) -> Option<iced::widget::Image<iced::widget::image::Handle>> {
    if let Some(anim) = session.animations.get(key) {
        let i = (session.anim_ms / anim.delay_ms) as u32 % anim.count;
        let (w, h) = anim.frame;
        let region = iced::Rectangle { x: i % anim.cols * w, y: i / anim.cols * h, width: w, height: h };
        return Some(iced::widget::image(anim.sheet.clone()).crop(region));
    }
    let image = session.images.get(key)?.as_ref().map(|handle| iced::widget::image(handle.clone()))?;
    // Fades in over its placeholder once it's downloaded.
    Some(match session.image_at.get(key) {
        Some(at) => {
            let (m, now) = motion::clock();
            image.opacity(motion::since(*at, &m.fade, now))
        }
        None => image,
    })
}

/// How long a downloaded image's fade-in start is kept (well past any fade).
const IMAGE_FADE_KEEP: std::time::Duration = std::time::Duration::from_secs(2);

/// Whether `key` still needs downloading into `map`: false when it's there
/// already or was on disk (loaded now); otherwise it's marked loading.
fn wants(map: &mut HashMap<String, Option<iced::widget::image::Handle>>, kind: cache::Kind, key: &str) -> bool {
    if map.contains_key(key) {
        return false;
    }
    let cached = cache::get(kind, key).map(iced::widget::image::Handle::from_bytes);
    let missing = cached.is_none();
    map.insert(key.to_string(), cached);
    missing
}

/// Where a bigger copy of a profile picture comes from: Discord's CDN takes a
/// size. Matrix: just the small one.
fn full_avatar(url: &str) -> Option<String> {
    if url.starts_with("https://cdn.discordapp.com/") {
        Some(url.replace("size=64", "size=1024"))
    } else {
        None
    }
}

/// `face` (a drawn avatar) as a button opening `key` full screen.
fn zoomable<'a>(face: Element<'a, Message>, key: Option<String>) -> Element<'a, Message> {
    match key {
        Some(key) => {
            let full = full_avatar(&key);
            mouse_area(face).on_press(Message::OpenImage(key, full)).interaction(iced::mouse::Interaction::Pointer).into()
        }
        None => face,
    }
}

/// A downloaded Discord picture (from `load_snapshot_media`), if there is one.
fn web_picture<'a>(session: &'a Session, url: Option<&str>) -> Option<&'a iced::widget::image::Handle> {
    session.avatars.get(url?)?.as_ref()
}

/// Asks the hidden Discord client for the timeline's web avatars and images
/// that aren't cached or loading; they arrive as `Event::Media`.
fn load_web_media(session: &mut Session, clients: &Clients) {
    for message in &session.timeline {
        // A video's preview (WhatsApp's come inline, so they're already in).
        if let MessageKind::File(info) = &message.kind
            && let Some(url) = info.thumbnail.as_ref().and_then(|t| t.media.web_url())
            && !session.images.contains_key(url)
        {
            session.images.insert(url.to_string(), None);
            clients.fetch_media(url);
        }
        if let Some(url) = message.sender_avatar.as_ref().and_then(MediaRef::web_url)
            && wants(&mut session.avatars, cache::Kind::Avatar, url)
        {
            clients.fetch_media(url);
        }
        // Custom emoji in the text.
        for url in message.inline.iter().filter_map(|(_, m)| m.web_url()) {
            if !session.images.contains_key(url) {
                match cache::get(cache::Kind::Media, url) {
                    Some(bytes) => show_image(&mut session.images, &mut session.animations, url, bytes),
                    None => {
                        session.images.insert(url.to_string(), None);
                        clients.fetch_media(url);
                    }
                }
            }
        }
        if let MessageKind::Image(info) = &message.kind
            && let Some(url) = info.media.web_url()
        {
            let frames = url.starts_with("wa-gif:")
                || integrations::chats::parse(url)
                    .is_some_and(|(_, form, _)| form == aflos_integration::FetchForm::Frames);
            if frames {
                if !session.images.contains_key(url) {
                    match cache::get(cache::Kind::Media, url).and_then(|b| unpack_frames(&b)) {
                        Some((delay, frames)) => show_frames(&mut session.images, &mut session.animations, url, delay, frames),
                        None => {
                            session.images.insert(url.to_string(), None);
                            clients.fetch_media(url);
                        }
                    }
                }
            } else if !session.images.contains_key(url) {
                match cache::get(cache::Kind::Media, url) {
                    Some(bytes) => show_image(&mut session.images, &mut session.animations, url, bytes),
                    None => {
                        session.images.insert(url.to_string(), None);
                        clients.fetch_media(url);
                    }
                }
            }
        }
    }
}

/// UI-side view of the single active voice call.
struct CallUi {
    call_id: String,
    /// Human label for the other party (room name or caller id).
    peer: String,
    state: CallUiState,
}

#[derive(PartialEq)]
enum CallUiState {
    /// We placed a call and are waiting for the other side to answer.
    OutgoingRinging,
    /// Someone is calling us; waiting for accept/decline.
    IncomingRinging,
    /// Answered on both sides; media is negotiating.
    Connecting,
    /// Media is flowing.
    Connected,
}

impl CallUiState {
    fn label(&self) -> &'static str {
        match self {
            CallUiState::OutgoingRinging => "Ringing…",
            CallUiState::IncomingRinging => "Incoming call",
            CallUiState::Connecting => "Connecting…",
            CallUiState::Connected => "In call",
        }
    }
}

struct VerificationPrompt {
    user_id: OwnedUserId,
    flow_id: String,
    stage: VerifyStage,
}

enum VerifyStage {
    /// Incoming request, waiting for the user to accept or decline.
    Requested,
    /// Accepted; waiting for the SAS emojis to be negotiated.
    Accepted,
    /// Emojis on screen, waiting for the user to compare them.
    Emojis(Vec<SasEmoji>),
    /// User confirmed; waiting for the other side to do the same.
    Confirmed,
}

#[derive(Debug, Clone)]
enum Message {
    /// The window's close button: quit.
    CloseRequested,
    /// The main window's raw id (its HWND on Windows), for the title bar.
    WindowReady(u64),
    RestoreFinished(Result<Arc<AflosClient>, String>),
    HomeserverChanged(String),
    UsernameChanged(String),
    PasswordChanged(String),
    LoginSubmitted,
    LoginFinished(Result<Arc<AflosClient>, String>),
    RoomsLoaded(Vec<RoomSummary>),
    RoomSelected(OwnedRoomId),
    TimelineLoaded(OwnedRoomId, Result<Vec<TimelineMessage>, String>),
    Update(AflosUpdate),
    ComposerEdit(text_editor::Action),
    /// A fire-and-forget task finished; nothing to do.
    Noop,
    ToggleEmoji,
    InsertEmoji(&'static str),
    /// A custom emoji's token, into the draft.
    InsertText(String),
    /// The picker's search.
    PickQuery(String),
    /// Send a sticker (its id) to the open integration chat.
    SendSticker(String),
    /// Send a sticker from the collection to the open Aflos chat; add one
    /// (the file dialog, then its path) (SPEC-stickers).
    MeshSticker(PathBuf),
    MeshStickerAdd,
    MeshStickerAdded(PathBuf),
    /// Finish the `@` or `#` being typed with this.
    Suggested(String),
    /// The threads pane: open for the chat shown, close, a new one's name
    /// and first message, create it.
    ThreadsOpen,
    ThreadsClose,
    /// The search pane: open, close, what's typed, search all the
    /// section's chats or not, and run it.
    SearchOpen,
    SearchClose,
    /// A button pressed or a menu picked: (message web id, component id, values).
    Press(String, String, Vec<String>),
    /// A `/` command picked (its id): run, or its options asked for first.
    CommandPick(String),
    /// The form on screen: a field's value, send it, close it.
    FormValue(usize, String),
    FormSubmit,
    FormClose,
    /// The composer's mic: start a voice note, or stop and send it; drop it.
    VoiceNote,
    VoiceNoteCancel,
    /// Our vote in a poll: the message's web id and every answer picked.
    Vote(String, Vec<String>),
    /// The new-poll form, in an Aflos chat (SPEC-polls).
    MeshPollNew,
    /// Opens the thread on a Space channel's line (its ID, and words for
    /// its name) (SPEC-threads).
    MeshThread(String, String),
    /// The pins pane: open, close; pin or unpin a message (its id).
    PinsOpen,
    PinsClose,
    Pin(String, bool),
    SearchQuery(String),
    SearchEverywhere(bool),
    SearchRun,
    /// An integration's friends view: open it, pick a tab, type a name to
    /// add, and act on someone.
    IntFriendsOpen(Network),
    IntFriendsTab(integrations::panes::FriendTab),
    IntFriendName(String),
    IntFriendAct(String, aflos_integration::FriendAct),
    ThreadName(String),
    ThreadText(String),
    ThreadCreate,
    /// Open the native file picker for an attachment.
    PickAttachment,
    /// The picker finished (None if cancelled or unreadable).
    AttachmentPicked(Option<Attachment>),
    /// Ctrl+V: attach the clipboard's image, if it holds one (text pastes
    /// into the input as usual).
    PasteImage,
    ClearAttachment,
    /// A web client's file send finished.
    AttachmentSent(Result<(), String>),
    SendMessage,
    MessageSent(Result<(), String>),
    AcceptVerification,
    ConfirmVerification,
    CancelVerification,
    VerificationActionFinished(Result<(), String>),
    ToggleSettings,
    OpenDiscordVoice,
    ThemeChosen(String),
    /// Opens the editor for a theme.toml color (again: closes it).
    EditColor(Option<&'static str>),
    ColorHex(String),
    /// Hue (0), saturation (1) or lightness (2).
    ColorHsl(usize, f32),
    /// A derived color back to derived.
    ColorReset,
    LogOut,
    PlaceCall,
    AcceptCall,
    HangUp,
    ToggleMute,
    ToggleDeafen,
    MembersLoaded(OwnedRoomId, Vec<MemberInfo>),
    ProfileLoaded(MyProfile),
    CallActionFinished(Result<(), String>),
    /// Animation frame for the background.
    Tick,
    /// A frame while something animates: moves the motion clock.
    Frame(std::time::Instant),
    /// The Rice page's motion speed slider, in percent.
    MotionSpeed(u8),
    /// Poll the theme files for changes.
    ThemeCheck,
    FocusPane(Pane),
    ToggleMembers,
    SpaceSelected(Option<OwnedRoomId>),
    /// Alt+n: the n-th space on the rail.
    SpaceKey(usize),
    OpenJump,
    JumpInput(String),
    /// Enter in the jump palette: go to the top match.
    JumpSubmit,
    JumpTo(OwnedRoomId),
    /// A Ctrl+K result picked: close the palette, then go there.
    JumpPick(Box<Message>),
    ImageLoaded(String, Result<Vec<u8>, String>),
    AvatarLoaded(String, Result<Vec<u8>, String>),
    /// Click on a reaction pill: add ours, or take it back (`mine`).
    ToggleReaction {
        event_id: OwnedEventId,
        key: String,
        mine: Option<OwnedEventId>,
    },
    ReactionDone(Result<(), String>),
    OpenSettings(SettingsPage),
    Mesh(mesh::Event),
    MeshForm(mesh_ui::Msg),
    MeshSpace(mesh_spaces::Msg),
    MeshCall(mesh_calls::Msg),
    Profile(profile_ui::Msg),
    /// The person menu (right-click someone).
    People(people::Msg),
    /// The mute and push-to-talk keys (N3).
    Keys(hotkeys::Msg),
    Fx(fx_ui::Msg),
    /// The Hide my IP switch (SPEC-connection-privacy P6).
    MeshHideIp(bool),
    /// The Link previews switch (SPEC-link-previews LP1).
    MeshLinkPreviews(bool),
    /// A line to send once its link's preview is fetched (or failed).
    MeshSendWith(WebChat, String, Option<String>, Option<link_preview::Embed>),
    SoundsEnabled(bool),
    SoundVolume(f32),
    /// The volume slider let go: save it.
    SoundVolumeSaved,
    SoundTest(sounds::Sound),
    SoundPick(sounds::Sound),
    SoundPicked(sounds::Sound, Option<PathBuf>),
    SoundReset(sounds::Sound),
    /// Drop video from cameras that stopped sending.
    VideoPrune,
    /// An integration started, or reported something.
    Integration(String, integrations::Update),
    /// Open an integration's section (a server, its groups) in the channel pane.
    IntegrationSection(Network, String),
    /// The Accounts panel's sign-in, restart, turn off and remove.
    Integrations(integrations::Act),
    /// A call or voice room button for an integration.
    IntegrationCall(Network, integrations::calls::CallAct),
    /// The call's video fills the chat pane, or goes back above the chat.
    VideoBig(bool),
    /// An Aflos Space on the rail (its ID).
    MeshSpaceSelected(String),
    /// Mutes or unmutes an Aflos Space (its ID), kept in config.toml.
    MeshSpaceMute(String, bool),
    /// Expand or collapse a rail folder.
    ToggleFolder(Network),
    HomeFilter(Option<Network>),
    /// Accounts page: show this network (by registry id) in the setup panel.
    AccountsPick(&'static str),
    /// Open the Accounts page on a network (the top bar's status dots).
    AccountsOpen(&'static str),
    /// Pick a network and start signing it in again.
    AccountsReconnect(&'static str),
    AccountsStep(usize),
    AccountsDone,
    /// Unlink a network (asks once, then does it).
    SignOut(Network),
    /// Flip a sync switch: network id, item key.
    ToggleSync(&'static str, &'static str),
    /// Show a Discord text channel or DM in the chat pane.
    WebChatSelected(WebChat),
    WindowFocused(bool),
    /// The window started moving (dragged): the background stops.
    WindowMoved,
    /// While it's moving: has it been still long enough to go on?
    MoveSettle,
    /// Its size changed; zero means minimised.
    WindowResized(iced::Size),
    /// Enter that no field took: submits a form that has no field.
    EnterKey,
    /// Tab (true) and Shift+Tab (false): the next or previous field.
    FocusMove(bool),
    /// Files are being dragged over the window.
    FileHovered,
    /// One file was dropped (one message per file).
    FileDropped(PathBuf),
    /// The files left the window without being dropped.
    FilesLeft,
    /// A dropped or picked file, read in (or why it couldn't be).
    AttachmentRead(Result<Attachment, String>),
    /// What Ctrl+V found: files or a picture.
    Pasted(Pasted),
    /// The composer's paste tip was closed.
    PasteTipDone,
    /// Look for a newer Aflos on GitHub (true: asked for, so say if there's none).
    CheckUpdate(bool),
    UpdateChecked(bool, Result<Option<update::Release>, String>),
    /// Download, check and install the newer Aflos found, then restart.
    InstallUpdate,
    UpdateInstalled(Result<(), String>),
    /// The "+" menu: everything you can make or join, on any network.
    OpenCreate,
    /// A "+" menu choice: closes the menu, then does these.
    Create(Vec<Message>),
    /// Join by an invite link on an integration.
    OpenJoinServer(Network),
    JoinServerLink(String),
    /// Open a link from a message in the default browser.
    OpenUrl(String),
    /// The mouse entered / left a message (by web id).
    HoverMessage(String),
    /// The timeline scrolled: nothing is hovered until the mouse moves.
    /// The timeline scrolled; `true` near its top (load older messages).
    TimelineScrolled(bool),
    UnhoverMessage(String),
    /// Open or close a message's quick-reaction strip.
    ToggleReactPicker(String),
    /// React to a web message; "" takes ours back.
    React { id: String, emoji: String },
    /// Reply to a web message with the next send.
    ReplyTo(String, aflos_core::Quote),
    /// Copy a message's text to the clipboard.
    CopyText(String),
    CancelReply,
    /// Edit one of our Aflos messages: its text goes into the composer.
    MeshEdit(String, String),
    /// Delete an Aflos message: for everyone (ours), or only here.
    MeshDelete(String, bool),
    /// Play or pause a voice note (by media key).
    VoiceToggle(String),
    /// Play a voice note from this far in (0–1).
    VoiceSeek(String, f32),
    /// Cycle voice note speed: 1× → 1.5× → 2×.
    VoiceSpeed,
    /// A voice note sped up (off the UI thread), ready to play from `from`.
    VoiceStretched { key: String, speed: f32, samples: Arc<Vec<i16>>, from: usize },
    /// Advances GIFs and the voice player's progress.
    MediaTick,
    /// Takes down toasts that have been up long enough.
    StatusTick,
    /// A toast was clicked: take it down.
    DismissToast(u64),
    /// Show an image full screen: (its media key, a bigger copy's key).
    OpenImage(String, Option<String>),
    CloseLightbox,
    /// Open the new chat picker for an integration.
    NewChatOpen(Network),
    /// Start a chat with someone on an integration (from its member list).
    NewChatStartWith(Network, String),
    NewChatQuery(String),
    /// Open the chat with this contact id or phone number.
    NewChatStart(String),
    /// Show or hide archived chats.
    ToggleArchived,
    /// Archive (true) or unarchive an integration's chat.
    ChatArchive(Network, String, bool),
    /// Ask before deleting an integration's chat, then do or don't.
    /// Take back one reaction of ours (message web id, the reaction).
    Unreact { id: String, emoji: String },
    ChatDeleteAsk(String),
    ChatDeleteConfirm,
    ChatDeleteCancel,
    /// Open the forward picker for a web message.
    ForwardStart(String),
    ForwardQuery(String),
    ForwardTo(String),
    /// Download a message attachment (by its media key) and open it in the
    /// OS's default app.
    OpenMedia(String),
    /// Accept the pasted invite through the hidden Discord client.
    JoinServerSubmit,
    DensityChosen(theme::Density),
    ToggleExtra(Extra),
    /// The animated background, or `None` for none.
    AnimationChosen(Option<theme::Animation>),
    /// A bubble colour, for ours (true) or theirs.
    BubbleColorChosen(bool, theme::BubbleColor),
    /// The bubble opacity slider moved (percent); let go: save it.
    BubbleOpacity(u8),
    /// A slider was let go: save the Rice page.
    ExtrasSaved,
    PickBackground,
    BackgroundPicked(Option<PathBuf>),
    ClearBackground,
    /// Copy the generated theme.toml to the clipboard.
    ExportTheme,
    OpenAddFriend,
    /// Matrix and Discord's add-friend dialog (Aflos's is Home → Friends).
    OpenAddFriendDialog,
    /// Home → Friends, at a tab: closes the open chat and Settings.
    ShowFriends(mesh_ui::Tab),
    FriendMode(FriendMode),
    FriendQuery(String),
    /// A profile lookup finished: (user id, display name).
    FriendProfile(String, Option<String>),
    FriendSend,
    FriendSent(Result<OwnedRoomId, String>),
    PendingLoaded(Vec<PendingContact>),
    PendingAccept(OwnedRoomId),
    PendingIgnore(OwnedRoomId),
    PendingCancel(OwnedRoomId, OwnedUserId),
    PendingDone(Result<(), String>),
    /// Esc: close settings (and any open dialog).
    Escape,
    SetupBackup,
    BackupSetupFinished(Result<String, String>),
    RecoveryKeyInput(String),
    RestoreBackup,
    BackupRestoreFinished(Result<(), String>),
    /// Result of the automatic backup enable on login.
    EnsureBackupFinished(Result<Option<String>, String>),
    InputDeviceSelected(String),
    OutputDeviceSelected(String),
}

fn boot() -> (App, Task<Message>) {
    let config = theme::load_config(&config_path());
    let theme_choice = theme::load_choice(&config_path());
    let palette = theme::palette_for_choice(&theme_choice, &theme_path());
    let iced_theme = palette.to_iced_theme();
    let theme_files = theme::watched_files(&theme_choice, &theme_path());

    let mesh_node = mesh_node();
    let screen = Screen::Booting;

    let mut app = App {
        palette,
        theme_choice,
        color_edit: None,
        background: config
            .background_image
            .as_ref()
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .map(|p| (p.clone(), iced::widget::image::Handle::from_path(p))),
        iced_theme,
        layout: theme::layout_for_config(&config_path()),
        layout_from_hyprland: config.layout_from_hyprland.unwrap_or(true),
        motion_conf: theme::hyprland_motion(),
        motion: motion::Motion::default(),
        now: std::time::Instant::now(),
        motion_until: None,
        density: config.density.unwrap_or_default(),
        extras: config.extras,
        theme_reloaded: Local::now().format("%H:%M").to_string(),
        sounds: config.sounds.clone(),
        ringer: None,
        linked: config.linked.clone(),
        sync_off: config.sync_off.clone(),
        accounts: accounts::Panel::default(),
        video: HashMap::new(),
        video_big: false,
        integrations: integrations::Integrations {
            volumes: config.integration_volumes.clone(),
            ..integrations::Integrations::new(config.integrations.clone())
        },
        update: Updating::Idle,
        typed: None,
        window_focused: true,
        theme_stamps: theme::stamps(&theme_files),
        theme_files,
        mesh_node,
        mesh: mesh_ui::Mesh::default(),
        matrix_login: LoginForm::default(),
        screen,
        rain_time: 0.0,
        rain_start: std::time::Instant::now(),
        minimized: false,
        moving: false,
        drop_hover: false,
    };
    (app.mesh.muted_spaces, app.mesh.ptt) = (config.muted_spaces.clone(), config.push_to_talk);
    app.mesh.keys.mute = config.mute_key.clone();
    app.mesh.keys.ptt = config.ptt_key.clone().unwrap_or_else(|| hotkeys::DEFAULT_PTT.to_string());
    app.mesh.hide_ip = config.hide_ip;
    app.mesh.link_previews = config.link_previews;
    app.mesh.input_volume = config.input_volume.unwrap_or(100).min(200);
    app.mesh.audio = mesh_ui::AudioPrefs::from_config(&config);
    app.mesh.profile.autoplay = config.autoplay_songs;
    (app.mesh.fx.chain, app.mesh.fx.dirs) = (config.fx_plugins.clone(), config.fx_dirs.clone());
    app.mesh.person_volumes = config.person_volumes.clone();
    app.mesh.soundboard = config.soundboard.clone();
    mesh_ui::HIDE_IP.store(config.hide_ip, std::sync::atomic::Ordering::Relaxed);
    // With mesh-node, everything else waits until the Aflos identity is open.
    let task = if app.mesh_node.is_some() {
        Task::none()
    } else {
        start_app(&mut app)
    };
    let check = Task::done(Message::CheckUpdate(false));
    // A crash while handling an integration is named on the next start; two
    // unnamed start-up crashes, or `--safe`, start them paused (spec T8, T9).
    refresh_motion(&mut app);
    let rescue = data_dir().join("integrations");
    integrations::rescue::install_hook(rescue.clone());
    let safe = std::env::args().any(|a| a == "--safe");
    app.integrations
        .start_up(integrations::rescue::on_start(&rescue, safe));
    let fine = Task::perform(tokio::time::sleep(integrations::rescue::STEADY), |()| {
        Message::Integrations(integrations::Act::StartedFine)
    });
    // Integrations' updates, once things have settled (spec T4: shown, never applied).
    let updates = Task::perform(
        tokio::time::sleep(std::time::Duration::from_secs(60)),
        |()| Message::Integrations(integrations::Act::CheckUpdates),
    );
    (
        app,
        Task::batch([task, open_window(), check, fine, updates]),
    )
}

/// Starts the app proper: the session, and Matrix in the background when it
/// was signed in before.
fn start_app(state: &mut App) -> Task<Message> {
    enter_session(state);
    if !AflosClient::has_saved_session(&data_dir()) {
        return Task::none();
    }
    Task::perform(
        async move {
            match AflosClient::restore(data_dir()).await {
                Ok(client) => Ok(start_session(client).await),
                Err(err) => Err(err.to_string()),
            }
        },
        Message::RestoreFinished,
    )
}

/// Opens Aflos's window; the title bar takes the theme's colors once it exists.
fn open_window() -> Task<Message> {
    let (_, opened) = iced::window::open(window_settings());
    opened.then(iced::window::raw_id::<Message>).map(Message::WindowReady)
}

fn window_settings() -> iced::window::Settings {
    iced::window::Settings {
        icon: iced::window::icon::from_file_data(include_bytes!("../assets/aflos.png"), None).ok(),
        // Closing quits (helpers and calls included): see `CloseRequested`.
        exit_on_close_request: false,
        // Wayland takes the icon from the .desktop file named after this.
        #[cfg(target_os = "linux")]
        platform_specific: iced::window::settings::PlatformSpecific { application_id: "aflos".into(), ..Default::default() },
        ..iced::window::Settings::default()
    }
}

/// Enters the logged-in screen and kicks off the room list load plus the
/// push-update stream.
fn enter_session(state: &mut App) {
    let mut session = Session::new(None);
    session.mesh_name = state.mesh.identity.as_ref().and_then(|i| i.username.clone());
    session.mesh_id = state.mesh.my_id();
    session.paste_tip = paste_tip_due();
    state.screen = Screen::LoggedIn(session);
}

/// Matrix signed in (restored or just now): attach it to the session and
/// kick off the room list load plus the push-update stream.
fn attach_matrix(state: &mut App, client: Arc<AflosClient>) -> Task<Message> {
    let Screen::LoggedIn(session) = &mut state.screen else { return Task::none() };
    session.client = Some(client.clone());
    accounts::remember_linked(state, Network::Matrix);
    let rooms_client = client.clone();
    let profile_client = client.clone();
    let backup_client = client.clone();
    Task::batch([
        Task::perform(async move { rooms_client.rooms().await }, Message::RoomsLoaded),
        Task::perform(
            async move { profile_client.my_profile().await },
            Message::ProfileLoaded,
        ),
        // Make sure key backup is on so keys persist going forward.
        Task::perform(
            async move { backup_client.ensure_secure_backup().await },
            Message::EnsureBackupFinished,
        ),
        watch_updates(client),
    ])
}

fn load_members(client: Option<Arc<AflosClient>>, room_id: OwnedRoomId) -> Task<Message> {
    let Some(client) = client else { return Task::none() };
    Task::perform(
        async move {
            let members = client.room_members(&room_id).await;
            (room_id, members)
        },
        |(room_id, members)| Message::MembersLoaded(room_id, members),
    )
}

/// Starts thumbnail downloads for avatars that aren't cached or loading.
fn load_avatars(session: &mut Session, media: impl IntoIterator<Item = MediaRef>) -> Task<Message> {
    let mut tasks = Vec::new();
    for media in media {
        let key = media.key();
        // Web media (Discord) comes through the hidden client instead.
        if media.web_url().is_some() || !wants(&mut session.avatars, cache::Kind::Avatar, &key) {
            continue;
        }
        let Some(client) = session.client.clone() else { continue };
        tasks.push(Task::perform(
            async move { client.avatar_thumbnail(&media).await.map_err(|e| e.to_string()) },
            move |result| Message::AvatarLoaded(key.clone(), result),
        ));
    }
    Task::batch(tasks)
}

/// A downloaded avatar, if there is one.
fn picture<'a>(session: &'a Session, media: Option<&MediaRef>) -> Option<&'a iced::widget::image::Handle> {
    session.avatars.get(&media?.key())?.as_ref()
}

/// Starts downloads for the timeline's images that aren't cached or loading.
fn load_images(session: &mut Session) -> Task<Message> {
    let mut tasks = Vec::new();
    for message in &session.timeline {
        let MessageKind::Image(info) = &message.kind else {
            continue;
        };
        let key = info.media.key();
        if info.media.web_url().is_some() || !wants(&mut session.images, cache::Kind::Media, &key) {
            continue;
        }
        let (Some(client), media) = (session.client.clone(), info.media.clone()) else { continue };
        tasks.push(Task::perform(
            async move { client.media(&media).await.map_err(|e| e.to_string()) },
            move |result| Message::ImageLoaded(key.clone(), result),
        ));
    }
    Task::batch(tasks)
}

fn load_timeline(client: Option<Arc<AflosClient>>, room_id: OwnedRoomId) -> Task<Message> {
    let Some(client) = client else { return Task::none() };
    Task::perform(
        async move {
            let timeline = client
                .timeline(&room_id, TIMELINE_LIMIT)
                .await
                .map_err(|e| e.to_string());
            (room_id, timeline)
        },
        |(room_id, timeline)| Message::TimelineLoaded(room_id, timeline),
    )
}

/// Runs one message. When it brings a different form to the front (an
/// identity screen, a Space's name box), that form's first field gets the
/// focus, so typing can start at once.
fn update(state: &mut App, message: Message) -> Task<Message> {
    let before = front_form(state).map(|(form, _)| form);
    let task = step(state, message);
    match front_form(state) {
        Some((form, field)) if Some(form) != before => {
            Task::batch([task, iced::widget::operation::focus(iced::widget::Id::new(field))])
        }
        _ => task,
    }
}

/// The form in front, by name, and the ID of its first field.
fn front_form(state: &App) -> Option<(&'static str, &'static str)> {
    mesh_ui::first_field(state).or_else(|| mesh_spaces::first_field(&state.mesh))
}

/// The pane a message's widget sits in. A tile's `mouse_area` never sees a
/// click its button, input or scroller took, so these focus it instead.
fn pane_of(message: &Message) -> Option<Pane> {
    use Message as M;
    Some(match message {
        M::SpaceSelected(..) | M::MeshSpaceSelected(..) | M::ToggleFolder(..) => Pane::Rail,
        M::HomeFilter(..) | M::ToggleArchived => Pane::Channels,
        M::ComposerEdit(..) | M::ToggleEmoji | M::PickAttachment | M::SendMessage | M::TimelineScrolled(..)
        | M::ReplyTo(..) | M::ToggleReactPicker(..) | M::VoiceToggle(..) | M::VoiceSeek(..) => Pane::Chat,
        M::SearchQuery(..) | M::SearchEverywhere(..) | M::SearchRun | M::ThreadName(..) | M::ThreadText(..) => Pane::Members,
        _ => return None,
    })
}

fn step(state: &mut App, message: Message) -> Task<Message> {
    // Clock ticks change nothing the shell shows: skip the snapshot.
    let clock = matches!(message, Message::Frame(_) | Message::Tick | Message::MediaTick);
    let before = (!clock).then(|| Marks::of(state)).flatten();
    if let (Some(pane), Screen::LoggedIn(session)) = (pane_of(&message), &mut state.screen) {
        session.focused = pane;
    }
    let task = handle(state, message);
    if let (Some(before), Some(after)) = (before, Marks::of(state).filter(|_| !clock)) {
        start_motion(state, &before, &after);
    }
    sync_ringer(state);
    // A quiet "Saved." for a settings change; repeats only restart its clock.
    let saved = SAVED.swap(0, std::sync::atomic::Ordering::Relaxed);
    if let Screen::LoggedIn(session) = &mut state.screen
        && session.show_settings
    {
        match saved {
            1 => session.toast(ToastKind::Ok, "Saved."),
            2 => session.toast(ToastKind::Error, "Couldn't save your settings."),
            _ => {}
        }
    }
    task
}

/// The speaker picked in settings (`None`: the system's), for sounds.
fn speaker_of(session: &Session) -> Option<String> {
    (session.selected_output != DEFAULT_DEVICE).then(|| session.selected_output.clone())
}

fn speaker(state: &App) -> Option<String> {
    match &state.screen {
        Screen::LoggedIn(session) => speaker_of(session),
        _ => None,
    }
}

/// The ring a call wants right now: a call ringing us (each network its own),
/// else ours ringing out. ponytail: no ringback for Discord DM calls, Aflos can't
/// tell who a call of ours is still ringing.
fn wanted_ring(state: &App) -> Option<sounds::Sound> {
    use sounds::Sound;
    let matrix = match &state.screen {
        Screen::LoggedIn(session) => session.call.as_ref().map(|c| &c.state),
        _ => None,
    };
    let integration = integrations::calls::ring(&state.integrations);
    if let Some(mesh) = mesh_calls::ring(state) {
        Some(mesh)
    } else if let Some(ring @ Sound::Ring(_)) = integration {
        Some(ring)
    } else if matrix == Some(&CallUiState::IncomingRinging) {
        Some(Sound::Ring(Network::Matrix))
    } else if matrix == Some(&CallUiState::OutgoingRinging) || integration.is_some() {
        Some(Sound::Ringback)
    } else {
        None
    }
}

/// Starts, swaps or stops the ring to match the calls.
fn sync_ringer(state: &mut App) {
    let wanted = wanted_ring(state).filter(|_| state.sounds.enabled);
    if state.ringer.as_ref().map(|(sound, _)| *sound) != wanted {
        state.ringer = None; // stops the old one
        state.ringer = wanted.map(|sound| (sound, sounds::ring(sound, &state.sounds, speaker(state))));
    }
}

fn handle(state: &mut App, message: Message) -> Task<Message> {
    match message {
        Message::RestoreFinished(Ok(client)) => attach_matrix(state, client),
        Message::Mesh(event) => {
            let task = mesh_ui::event(state, event);
            // The user panel shows your Aflos picture by this ID.
            let id = state.mesh.my_id();
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.mesh_id = id;
            }
            task
        }
        Message::MeshForm(msg) => mesh_ui::update(state, msg),
        Message::MeshSpace(msg) => mesh_spaces::update(state, msg),
        Message::MeshCall(msg) => mesh_calls::update(state, msg),
        Message::Profile(msg) => {
            // The editor shows in the chat pane, which Settings would hide.
            if matches!(msg, profile_ui::Msg::Edit)
                && let Screen::LoggedIn(session) = &mut state.screen
            {
                session.show_settings = false;
            }
            profile_ui::update(state, msg)
        }
        Message::Fx(msg) => fx_ui::update(state, msg),
        Message::MeshLinkPreviews(on) => {
            state.mesh.link_previews = on;
            persist(|c| c.link_previews = on);
            Task::none()
        }
        Message::MeshSendWith(chat, text, reply_to, embed) => {
            if let Some(node) = &state.mesh.node {
                let json = embed.map(|e| e.json());
                mesh_spaces::send_with(node, &state.mesh.spaces, &chat.id, &text, reply_to.as_deref(), json.as_deref());
            }
            Task::none()
        }
        Message::MeshHideIp(on) => {
            state.mesh.hide_ip = on;
            mesh_ui::HIDE_IP.store(on, std::sync::atomic::Ordering::Relaxed);
            persist(|c| c.hide_ip = on);
            if let Some(node) = &state.mesh.node {
                node.net_privacy(on);
            }
            Task::none()
        }
        Message::RestoreFinished(Err(err)) => {
            state.matrix_login.error = Some(format!("Your Matrix session expired; sign in again ({err})"));
            Task::none()
        }
        Message::HomeserverChanged(value) => {
            state.matrix_login.homeserver = value;
            Task::none()
        }
        Message::UsernameChanged(value) => {
            state.matrix_login.username = value;
            Task::none()
        }
        Message::PasswordChanged(value) => {
            state.matrix_login.password = value;
            Task::none()
        }
        Message::LoginSubmitted => {
            let form = &mut state.matrix_login;
            if form.busy {
                return Task::none();
            }
            let (homeserver, username, password) =
                (form.homeserver.clone(), form.username.clone(), form.password.clone());
            form.busy = true;
            form.error = None;
            Task::perform(
                async move {
                    match AflosClient::login_with_password(
                        &homeserver,
                        &username,
                        &password,
                        data_dir(),
                    )
                    .await
                    {
                        Ok(client) => Ok(start_session(client).await),
                        Err(err) => Err(err.to_string()),
                    }
                },
                Message::LoginFinished,
            )
        }
        Message::LoginFinished(Ok(client)) => {
            state.matrix_login = LoginForm::default();
            attach_matrix(state, client)
        }
        Message::LoginFinished(Err(err)) => {
            state.matrix_login.busy = false;
            state.matrix_login.error = Some(err);
            Task::none()
        }
        Message::RoomsLoaded(rooms) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                // An invite we just accepted: load it now that it's readable.
                let joined_now = session.selected_room.as_ref().filter(|id| {
                    is_invite(session, id) && rooms.iter().any(|r| &r.id == *id && !r.is_invite)
                });
                let reload = joined_now.map(|id| {
                    Task::batch([
                        load_timeline(session.client.clone(), id.clone()),
                        load_members(session.client.clone(), id.clone()),
                    ])
                });
                session.groups = group_by_space(&rooms);
                if !session.groups.iter().any(|g| g.id() == session.active_space.as_ref()) {
                    session.active_space = None;
                }
                session.rooms = rooms;
                let avatars: Vec<MediaRef> = session.rooms.iter().filter_map(|r| r.avatar.clone()).collect();
                let avatars = load_avatars(session, avatars);
                if let Some(reload) = reload {
                    return Task::batch([reload, avatars]);
                }
                return avatars;
            }
            Task::none()
        }
        Message::RoomSelected(room_id) => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            session.selected_room = Some(room_id.clone());
            if let Some(chat) = session.web_chat.take() {
                clients!(state).close(&chat);
            }
            session.focused = Pane::Chat;
            session.timeline.clear();
            session.members.clear();
            session.load_error = None;
            // Side panes belong to the chat that was open (none is a Matrix room's).
            (session.pins, session.search, session.threads) = (None, None, None);
            session.show_settings = false;
            // An invite can't be read until it's accepted (the server says 403).
            if is_invite(session, &room_id) {
                return Task::none();
            }
            Task::batch([
                load_timeline(session.client.clone(), room_id.clone()),
                load_members(session.client.clone(), room_id),
                focus_composer(),
            ])
        }
        Message::TimelineLoaded(room_id, result) => {
            let plain = state.extras.plain_text_mode;
            if let Screen::LoggedIn(session) = &mut state.screen
                && session.selected_room.as_ref() == Some(&room_id)
            {
                match result {
                    Ok(timeline) => {
                        session.timeline = timeline;
                        let avatars: Vec<MediaRef> =
                            session.timeline.iter().filter_map(|m| m.sender_avatar.clone()).collect();
                        let avatars = load_avatars(session, avatars);
                        // Opening a room marks it read up to its newest event.
                        let mut tasks = vec![avatars];
                        if !plain {
                            tasks.push(load_images(session));
                        }
                        if let Some(event_id) = session.timeline.iter().rev().find_map(|m| m.event_id.clone())
                            && let Some(client) = session.client.clone()
                        {
                            tasks.push(Task::perform(
                                async move { client.mark_read(&room_id, &event_id).await },
                                |()| Message::Noop,
                            ));
                        }
                        return Task::batch(tasks);
                    }
                    Err(err) => session.load_error = Some(err.to_string()),
                }
            }
            Task::none()
        }
        Message::AvatarLoaded(key, result) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                match result {
                    Ok(bytes) => {
                        cache::put(cache::Kind::Avatar, &key, &bytes);
                        session
                            .avatars
                            .insert(key, Some(iced::widget::image::Handle::from_bytes(bytes)));
                    }
                    // Keep the `None` so it isn't retried every refresh; initials show instead.
                    Err(err) => tracing::debug!("avatar download failed: {err}"),
                }
            }
            Task::none()
        }
        Message::ImageLoaded(key, result) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                match result {
                    Ok(bytes) => {
                        cache::put(cache::Kind::Media, &key, &bytes);
                        show_image(&mut session.images, &mut session.animations, &key, bytes);
                        if state.motion.fade.on {
                            let now = std::time::Instant::now();
                            session.image_at.retain(|_, at| now.duration_since(*at) < IMAGE_FADE_KEEP);
                            session.image_at.insert(key, now);
                            let spec = state.motion.fade;
                            animate(state, spec);
                        }
                    }
                    Err(err) => {
                        // Leave it out of the cache so the next timeline load retries.
                        tracing::warn!("image download failed: {err}");
                        session.images.remove(&key);
                    }
                }
            }
            Task::none()
        }
        Message::ToggleReaction { event_id, key, mine } => {
            let Screen::LoggedIn(session) = &state.screen else {
                return Task::none();
            };
            let Some(room_id) = session.selected_room.clone() else {
                return Task::none();
            };
            let Some(client) = session.client.clone() else { return Task::none() };
            Task::perform(
                async move {
                    match mine {
                        Some(ours) => client.redact(&room_id, &ours).await,
                        None => client.react(&room_id, &event_id, &key).await,
                    }
                    .map_err(|e| e.to_string())
                },
                Message::ReactionDone,
            )
        }
        Message::ReactionDone(result) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Err(err) = result
            {
                session.toast(ToastKind::Error, format!("Reaction failed: {err}"));
            }
            Task::none()
        }
        Message::Update(update) => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            match update {
                AflosUpdate::RoomsChanged(ids) => {
                    let Some(client) = session.client.clone() else { return Task::none() };
                    let mut tasks = vec![Task::perform(
                        async move { client.rooms().await },
                        Message::RoomsLoaded,
                    )];
                    if let Some(selected) = &session.selected_room
                        && ids.contains(selected)
                        && !is_invite(session, selected)
                    {
                        tasks.push(load_timeline(session.client.clone(), selected.clone()));
                        tasks.push(load_members(session.client.clone(), selected.clone()));
                    }
                    Task::batch(tasks)
                }
                AflosUpdate::VerificationRequested { user_id, flow_id } => {
                    session.verification = Some(VerificationPrompt {
                        user_id,
                        flow_id,
                        stage: VerifyStage::Requested,
                    });
                    Task::none()
                }
                AflosUpdate::VerificationEmojis { flow_id, emojis } => {
                    if let Some(prompt) = &mut session.verification
                        && prompt.flow_id == flow_id
                    {
                        prompt.stage = VerifyStage::Emojis(emojis);
                    }
                    Task::none()
                }
                AflosUpdate::VerificationDone { flow_id } => {
                    if session
                        .verification
                        .as_ref()
                        .is_some_and(|p| p.flow_id == flow_id)
                    {
                        session.verification = None;
                        session.toast(ToastKind::Ok, "Device verified successfully.");
                    }
                    Task::none()
                }
                AflosUpdate::VerificationCancelled { flow_id, reason } => {
                    if session
                        .verification
                        .as_ref()
                        .is_some_and(|p| p.flow_id == flow_id)
                    {
                        session.verification = None;
                        session.toast(ToastKind::Warn, format!("Verification cancelled: {reason}"));
                    }
                    Task::none()
                }
                AflosUpdate::IncomingCall {
                    call_id,
                    room_id: _,
                    caller,
                } => {
                    // Don't clobber a call we're already in.
                    if session.call.is_none() {
                        session.call = Some(CallUi {
                            call_id,
                            peer: caller.localpart().to_owned(),
                            state: CallUiState::IncomingRinging,
                        });
                    }
                    Task::none()
                }
                AflosUpdate::CallConnecting { call_id } => {
                    if let Some(call) = &mut session.call
                        && (call.call_id == call_id || call.call_id.is_empty())
                    {
                        // An outgoing call learns its id here.
                        call.call_id = call_id;
                        call.state = CallUiState::Connecting;
                    }
                    // Carry the user's mic/deafen state into the new call.
                    let Some(client) = session.client.clone() else { return Task::none() };
                    let (muted, deafened) = (session.self_muted, session.self_deafened);
                    Task::perform(
                        async move {
                            client.set_call_deafened(deafened).await;
                            client.set_call_muted(muted || deafened).await;
                            Ok(())
                        },
                        Message::CallActionFinished,
                    )
                }
                AflosUpdate::CallConnected { call_id } => {
                    if let Some(call) = &mut session.call
                        && call.call_id == call_id
                    {
                        call.state = CallUiState::Connected;
                    }
                    Task::none()
                }
                AflosUpdate::CallEnded { call_id, reason } => {
                    if session.call.as_ref().is_some_and(|c| c.call_id == call_id) {
                        session.call = None;
                        session.toast(ToastKind::Warn, format!("Call ended: {reason}"));
                    }
                    Task::none()
                }
                AflosUpdate::Typing { room_id, names } => {
                    session.typing.insert(room_id, names);
                    Task::none()
                }
                AflosUpdate::Notify { room_id, title, body } => {
                    if !(state.window_focused && session.selected_room.as_ref() == Some(&room_id)) {
                        sounds::play(sounds::Sound::Message(Network::Matrix), &state.sounds, speaker_of(session));
                        notify(title, body);
                    }
                    Task::none()
                }
            }
        }
        Message::WindowMoved => {
            state.moving = true;
            Task::none()
        }
        Message::MoveSettle => {
            if now_ms().saturating_sub(WINDOW_MOVED_MS.load(std::sync::atomic::Ordering::Relaxed)) >= MOVE_SETTLE_MS {
                state.moving = false;
            }
            Task::none()
        }
        Message::WindowResized(size) => {
            state.minimized = size.width < 1.0 || size.height < 1.0;
            Task::none()
        }
        Message::EnterKey => match mesh_ui::on_enter(state) {
            Some(submit) => update(state, submit),
            None => Task::none(),
        },
        Message::FocusMove(forward) => {
            if forward {
                iced::widget::operation::focus_next()
            } else {
                iced::widget::operation::focus_previous()
            }
        }
        Message::FileHovered => {
            state.drop_hover = true;
            Task::none()
        }
        Message::FilesLeft => {
            state.drop_hover = false;
            Task::none()
        }
        Message::FileDropped(path) => {
            state.drop_hover = false;
            let Screen::LoggedIn(session) = &mut state.screen else { return Task::none() };
            match drop_target(session) {
                DropTarget::Chat(_) => Task::perform(async move { read_attachment(&path) }, Message::AttachmentRead),
                DropTarget::NoFiles(network) => {
                    session.toast(ToastKind::Warn, format!("{network} chats can't take files in Aflos yet, so nothing was sent."));
                    Task::none()
                }
                DropTarget::Nowhere => {
                    session.toast(ToastKind::Warn, "Open a chat first, then drop files on it.");
                    Task::none()
                }
            }
        }
        Message::WindowFocused(focused) => {
            state.window_focused = focused;
            // Away from Aflos, integrations show us offline and new messages stay
            // unread (read marks only once you look), but the open chat still shows them.
            for live in state.integrations.live.values_mut().filter(|l| l.network.is_some()) {
                integrations::send_away(live, !focused);
            }
            // Push-to-talk only while Aflos is focused: leaving lets go.
            if !focused {
                return mesh_calls::update(state, mesh_calls::Msg::Ptt(false));
            }
            Task::none()
        }
        Message::Noop => Task::none(),
        Message::ComposerEdit(action) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                // Aflos tells the chat we're typing (mesh-node keeps it to one every 2 s).
                if action.is_edit()
                    && let (Some(chat), Some(node)) = (session.web_chat.as_ref().filter(|c| c.network == Network::Mesh), &state.mesh.node)
                {
                    mesh_spaces::typing(node, &chat.id);
                }
                // An integration that takes it, at most every 5 s.
                if action.is_edit()
                    && let Some(chat) = session.web_chat.as_ref().filter(|c| {
                        session
                            .int_actions
                            .get(&c.network)
                            .is_some_and(|a| a.contains(&aflos_integration::Action::Typing))
                    })
                    && !state
                        .typed
                        .as_ref()
                        .is_some_and(|(id, at)| *id == chat.id && at.elapsed().as_secs() < 5)
                {
                    let typing = aflos_integration::Cmd::Typing {
                        chat: chat.id.clone(),
                        on: true,
                    };
                    state.integrations.send(chat.network, typing);
                    state.typed = Some((chat.id.clone(), std::time::Instant::now()));
                }
                let edit = action.is_edit();
                session.message_draft.perform(action);
                // A `/` starting the draft: the chat's commands, asked for once.
                if edit
                    && session.message_draft.text().starts_with('/')
                    && let Some(chat) = session.web_chat.as_ref().filter(|c| session.int_actions.get(&c.network).is_some_and(|a| a.contains(&aflos_integration::Action::Interactions)))
                    && !session.commands.as_ref().is_some_and(|(n, c, _)| *n == chat.network && *c == chat.id)
                {
                    session.commands = Some((chat.network, chat.id.clone(), Vec::new()));
                    state.integrations.send(chat.network, aflos_integration::Cmd::Commands { chat: chat.id.clone() });
                }
                // An `@name` or `#channel` being typed at the end: ask what it could be.
                if edit {
                    let draft = session.message_draft.text();
                    let last = draft.rsplit(char::is_whitespace).next().unwrap_or("");
                    let query = if last.starts_with(['@', '#']) && !draft.ends_with(char::is_whitespace) { last.to_string() } else { String::new() };
                    if query != session.suggest_query {
                        session.suggest_query = query.clone();
                        session.suggestions.clear();
                        if !query.is_empty()
                            && let Some(chat) = session.web_chat.as_ref().filter(|c| session.int_actions.get(&c.network).is_some_and(|a| a.contains(&aflos_integration::Action::Suggest)))
                        {
                            state.integrations.send(chat.network, aflos_integration::Cmd::Suggest { chat: chat.id.clone(), query });
                        } else if let Some(chat) = session.web_chat.as_ref().filter(|c| c.network == Network::Mesh) {
                            // An Aflos chat's members, from what's here: nothing is asked.
                            session.suggestions = mesh_spaces::suggest(&state.mesh, &chat.id, &query);
                        }
                    }
                }
            }
            Task::none()
        }
        Message::ThreadsOpen => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(chat) = session.web_chat.clone()
            {
                if chat.network == Network::Mesh {
                    if let (Some(node), Some((s, c))) = (&state.mesh.node, mesh_spaces::split(&chat.id)) {
                        node.space_threads(s, c);
                    }
                } else {
                    state.integrations.send(chat.network, aflos_integration::Cmd::Threads { chat: chat.id.clone() });
                }
                (session.search, session.pins) = (None, None);
                session.threads = Some(integrations::panes::Threads { network: chat.network, chat: chat.id, parent: chat.name, ..Default::default() });
            }
            Task::none()
        }
        Message::IntFriendsOpen(network) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                state.integrations.send(network, aflos_integration::Cmd::Friends);
                session.int_friends = Some(integrations::panes::Friends { network, ..Default::default() });
                session.web_chat = None;
                session.selected_room = None;
                session.threads = None;
            }
            Task::none()
        }
        Message::IntFriendsTab(tab) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(f) = &mut session.int_friends
            {
                f.tab = tab;
            }
            Task::none()
        }
        Message::IntFriendName(name) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(f) = &mut session.int_friends
            {
                f.add = name;
            }
            Task::none()
        }
        Message::IntFriendAct(who, act) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(f) = &mut session.int_friends
                && !who.trim().is_empty()
            {
                state.integrations.send(f.network, aflos_integration::Cmd::Friend { who: who.trim().to_string(), act });
                if act == aflos_integration::FriendAct::Add {
                    f.add.clear();
                }
            }
            Task::none()
        }
        Message::SearchOpen => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(chat) = session.web_chat.clone()
            {
                (session.threads, session.pins) = (None, None);
                session.search = Some(integrations::panes::Search { network: chat.network, chat: chat.id, ..Default::default() });
                return iced::widget::operation::focus(iced::widget::Id::new(integrations::panes::SEARCH_INPUT));
            }
            Task::none()
        }
        Message::PinsOpen => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(chat) = session.web_chat.clone()
            {
                (session.threads, session.search) = (None, None);
                if chat.network == Network::Mesh {
                    if let Some(node) = &state.mesh.node {
                        mesh_spaces::pins(node, &chat.id);
                    }
                } else {
                    state.integrations.send(chat.network, aflos_integration::Cmd::Pins { chat: chat.id.clone() });
                }
                session.pins = Some(integrations::panes::Pins { network: chat.network, chat: chat.id, ..Default::default() });
            }
            Task::none()
        }
        Message::VoiceNote => {
            let Screen::LoggedIn(session) = &mut state.screen else { return Task::none() };
            match session.recording.take() {
                None => {
                    let Some(chat) = session.web_chat.clone() else { return Task::none() };
                    let device = (session.selected_input != DEFAULT_DEVICE).then(|| session.selected_input.clone());
                    match aflos_core::Recorder::start(device) {
                        Ok(rec) => session.recording = Some((chat, rec)),
                        Err(err) => session.toast(ToastKind::Error, format!("Couldn't record: {err}")),
                    }
                }
                Some((chat, rec)) if chat.network == Network::Mesh => match (rec.finish(), &state.mesh.node) {
                    (Ok(note), Some(node)) => match mesh_dm::voice_file(&note) {
                        Ok(path) => mesh_spaces::send_file(node, &chat.id, &path.to_string_lossy(), None, Some(&mesh_dm::voice_kind(&note))),
                        Err(err) => session.toast(ToastKind::Error, format!("Couldn't send the voice note: {err}")),
                    },
                    (Ok(_), None) => session.toast(ToastKind::Warn, "Aflos isn't running, so this can't be sent."),
                    (Err(err), _) => session.toast(ToastKind::Error, format!("Voice note not sent: {err}")),
                },
                Some((chat, rec)) => {
                    let dir = state.integrations.by_network(chat.network).map(|(e, _)| integrations::dir(&e.id).join("files"));
                    let allowed = state.integrations.allows(chat.network, aflos_integration::Permission::Files);
                    match (rec.finish(), dir.filter(|_| allowed)) {
                        (Ok(note), Some(dir)) => {
                            let path = dir.join(format!("voice-{}-{}.ogg", std::process::id(), now_ms()));
                            match std::fs::write(&path, &note.ogg) {
                                Ok(()) => {
                                    let send = aflos_integration::Cmd::SendVoice { chat: chat.id, path, duration_ms: note.duration_ms, waveform: note.waveform };
                                    state.integrations.send(chat.network, send);
                                }
                                Err(err) => session.toast(ToastKind::Error, format!("Couldn't send the voice note: {err}")),
                            }
                        }
                        (Ok(_), None) => session.toast(ToastKind::Warn, format!("{} can't take files.", chat.network.spec().name)),
                        (Err(err), _) => session.toast(ToastKind::Error, format!("Voice note not sent: {err}")),
                    }
                }
            }
            Task::none()
        }
        Message::Press(message, component, values) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(chat) = session.web_chat.clone()
            {
                state.integrations.send(chat.network, aflos_integration::Cmd::Press { chat: chat.id, message, component, values });
            }
            Task::none()
        }
        Message::CommandPick(id) => {
            let Screen::LoggedIn(session) = &mut state.screen else { return Task::none() };
            let Some((network, chat, commands)) = &session.commands else { return Task::none() };
            let Some(command) = commands.iter().find(|c| c.id == id) else { return Task::none() };
            if command.options.is_empty() {
                state.integrations.send(*network, aflos_integration::Cmd::RunCommand { chat: chat.clone(), command: id, options: Vec::new() });
            } else {
                let form = FormState::for_command(*network, chat.clone(), command);
                session.overlay = Some(Overlay::Form(form));
            }
            session.message_draft = text_editor::Content::new();
            Task::none()
        }
        Message::FormValue(i, value) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(Overlay::Form(form)) = &mut session.overlay
                && let Some(v) = form.values.get_mut(i)
            {
                *v = value;
            }
            Task::none()
        }
        Message::FormSubmit => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(Overlay::Form(form)) = session.overlay.take_if(|o| matches!(o, Overlay::Form(..)))
            {
                let filled: Vec<(String, String)> = form.fields.iter().zip(&form.values).filter(|(_, v)| !v.trim().is_empty()).map(|(f, v)| (f.id.clone(), v.trim().to_string())).collect();
                let send = match form.target {
                    FormFor::Command(chat, command) => aflos_integration::Cmd::RunCommand { chat, command, options: filled },
                    FormFor::Modal(id) => aflos_integration::Cmd::SubmitForm { form: id, values: filled },
                    FormFor::MeshPoll(chat) => {
                        let value = |id: &str| filled.iter().find(|(f, _)| f == id).map(|(_, v)| v.clone()).unwrap_or_default();
                        let options: Vec<String> = value("options").lines().map(str::trim).filter(|o| !o.is_empty()).map(str::to_owned).collect();
                        match &state.mesh.node {
                            Some(node) if options.len() >= 2 => mesh_spaces::poll(node, &chat, &value("question"), value("multi") == "yes", &options),
                            Some(_) => session.toast(ToastKind::Warn, "A poll needs at least two options, one per line."),
                            None => session.toast(ToastKind::Warn, "Aflos isn't running, so this can't be sent."),
                        }
                        return Task::none();
                    }
                };
                state.integrations.send(form.network, send);
            }
            Task::none()
        }
        Message::FormClose => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.overlay.take_if(|o| matches!(o, Overlay::Form(..)));
            }
            Task::none()
        }
        Message::VoiceNoteCancel => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.recording = None;
            }
            Task::none()
        }
        Message::Vote(message, answers) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(chat) = session.web_chat.clone()
            {
                if chat.network == Network::Mesh {
                    let choices: Vec<u8> = answers.iter().filter_map(|a| a.parse().ok()).collect();
                    if let Some(node) = &state.mesh.node {
                        mesh_spaces::vote(node, &chat.id, &message, &choices);
                    }
                } else {
                    state.integrations.send(chat.network, aflos_integration::Cmd::Vote { chat: chat.id, message, answers });
                }
            }
            Task::none()
        }
        Message::MeshThread(message, words) => {
            let Screen::LoggedIn(session) = &state.screen else { return Task::none() };
            let Some(id) = session.web_chat.as_ref().and_then(|c| mesh_spaces::thread_chat(&c.id, &message)) else { return Task::none() };
            let name: String = words.chars().take(60).collect();
            let chat = WebChat { network: Network::Mesh, id, name: if name.trim().is_empty() { "Thread".into() } else { format!("Thread: {name}") }, dm: false };
            update(state, Message::WebChatSelected(chat))
        }
        Message::MeshPollNew => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(chat) = session.web_chat.clone().filter(|c| c.network == Network::Mesh)
            {
                let field = |id: &str, label: &str, kind: &str, required: bool| aflos_integration::FormField {
                    id: id.into(),
                    label: label.into(),
                    kind: kind.into(),
                    required,
                    ..Default::default()
                };
                let mut multi = field("multi", "Let people choose more than one", "choice", false);
                multi.choices = ["no", "yes"].map(|v| aflos_integration::Choice { value: v.into(), label: v.into(), description: String::new() }).to_vec();
                multi.value = "no".into();
                let fields = vec![field("question", "Question", "short", true), field("options", "Options, one per line (2 to 10)", "paragraph", true), multi];
                session.overlay = Some(Overlay::Form(FormState::new(Network::Mesh, FormFor::MeshPoll(chat.id), "New poll".into(), fields)));
            }
            Task::none()
        }
        Message::PinsClose => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.pins = None;
            }
            Task::none()
        }
        Message::Pin(message, on) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(chat) = session.web_chat.clone()
            {
                if chat.network == Network::Mesh {
                    if let Some(node) = &state.mesh.node {
                        mesh_spaces::pin(node, &chat.id, &message, on);
                    }
                } else {
                    state.integrations.send(chat.network, aflos_integration::Cmd::Pin { chat: chat.id, message, on });
                }
            }
            Task::none()
        }
        Message::SearchClose => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.search = None;
            }
            Task::none()
        }
        Message::SearchQuery(query) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(s) = &mut session.search
            {
                s.query = query;
            }
            Task::none()
        }
        Message::SearchEverywhere(on) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(s) = &mut session.search
            {
                s.everywhere = on;
            }
            Task::none()
        }
        Message::SearchRun => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(s) = &mut session.search
                && !s.query.trim().is_empty()
            {
                if s.network == Network::Mesh {
                    // This device's store only (SPEC-search SR1).
                    if let Some(node) = &state.mesh.node {
                        mesh_spaces::search(node, &s.chat, s.query.trim());
                    }
                } else {
                    let run = aflos_integration::Cmd::FindMessages { chat: s.chat.clone(), query: s.query.trim().to_string(), everywhere: s.everywhere };
                    state.integrations.send(s.network, run);
                }
                (s.busy, s.asked) = (true, s.query.trim().to_string());
            }
            Task::none()
        }
        Message::ThreadsClose => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.threads = None;
            }
            Task::none()
        }
        Message::ThreadName(name) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(t) = &mut session.threads
            {
                t.name = name;
            }
            Task::none()
        }
        Message::ThreadText(text) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(t) = &mut session.threads
            {
                t.text = text;
            }
            Task::none()
        }
        Message::ThreadCreate => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(t) = &mut session.threads
                && !t.name.trim().is_empty()
                && !(t.forum && t.text.trim().is_empty())
            {
                let create = aflos_integration::Cmd::CreateThread { chat: t.chat.clone(), name: t.name.trim().to_string(), text: t.text.trim().to_string() };
                state.integrations.send(t.network, create);
                (t.name, t.text) = Default::default();
            }
            Task::none()
        }
        Message::Suggested(insert) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                let draft = session.message_draft.text();
                let keep = draft.trim_end_matches(|c: char| !c.is_whitespace());
                session.message_draft = text_editor::Content::with_text(&format!("{keep}{insert} "));
                session.message_draft.perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
                session.suggest_query.clear();
                session.suggestions.clear();
            }
            focus_composer()
        }
        Message::ToggleEmoji => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.emoji_open = !session.emoji_open;
                // An Aflos chat's stickers: the collection on this device.
                if session.emoji_open && session.web_chat.as_ref().is_some_and(|c| c.network == Network::Mesh) {
                    session.mesh_stickers = mesh_dm::stickers();
                }
                // An integration chat's own emoji and stickers, asked for each time it opens.
                if session.emoji_open
                    && let Some((network, chat)) = session.int_history.chat.clone()
                {
                    let can = state.integrations.by_network(network).and_then(|(_, l)| l.hello.as_ref()).is_some_and(|x| x.supports.actions.contains(&aflos_integration::Action::Emojis));
                    if session.picks.as_ref().is_some_and(|x| x.network != network || x.chat != chat) {
                        session.picks = None;
                    }
                    if can {
                        state.integrations.send(network, aflos_integration::Cmd::Emojis { chat });
                    }
                } else if session.int_history.chat.is_none() {
                    session.picks = None;
                }
            }
            Task::none()
        }
        Message::InsertText(token) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.message_draft.perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
                session.message_draft.perform(text_editor::Action::Edit(text_editor::Edit::Paste(Arc::new(token))));
            }
            iced::widget::operation::focus(iced::widget::Id::new(COMPOSER_INPUT))
        }
        Message::PickQuery(query) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.pick_query = query;
                if let Some(picks) = &session.picks {
                    let clients = Clients { mesh: state.mesh.node.as_ref(), spaces: &state.mesh.spaces, integrations: &state.integrations };
                    picks.fetch(&session.pick_query, &mut session.images, &clients);
                }
            }
            Task::none()
        }
        Message::MeshSticker(path) => {
            let Screen::LoggedIn(session) = &mut state.screen else { return Task::none() };
            let Some(chat) = session.web_chat.clone().filter(|c| c.network == Network::Mesh) else { return Task::none() };
            match (&state.mesh.node, mesh_dm::sticker_staged(&path)) {
                (Some(node), Ok(preview)) => {
                    mesh_spaces::send_file(node, &chat.id, &path.to_string_lossy(), Some(&preview.to_string_lossy()), Some("sticker"));
                    session.emoji_open = false;
                }
                (None, _) => session.toast(ToastKind::Warn, "Aflos isn't running, so this can't be sent."),
                (_, Err(err)) => session.toast(ToastKind::Error, format!("Couldn't send that sticker: {err}")),
            }
            Task::none()
        }
        Message::MeshStickerAdd => Task::perform(
            async {
                rfd::AsyncFileDialog::new()
                    .add_filter("Pictures", &mesh_dm::STICKER_TYPES)
                    .pick_file()
                    .await
                    .map(|f| f.path().to_path_buf())
            },
            |path| path.map_or(Message::Noop, Message::MeshStickerAdded),
        ),
        Message::MeshStickerAdded(path) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                match mesh_dm::add_sticker(&path) {
                    Ok(()) => session.mesh_stickers = mesh_dm::stickers(),
                    Err(err) => session.toast(ToastKind::Error, format!("Couldn't add that sticker: {err}")),
                }
            }
            Task::none()
        }
        Message::SendSticker(sticker) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(picks) = &session.picks
            {
                state.integrations.send(picks.network, aflos_integration::Cmd::SendSticker { chat: picks.chat.clone(), sticker });
                session.emoji_open = false;
            }
            Task::none()
        }
        Message::PickAttachment => Task::perform(
            async {
                let file = rfd::AsyncFileDialog::new().pick_file().await?;
                Some(read_attachment(file.path()))
            },
            |read| read.map_or(Message::Noop, Message::AttachmentRead),
        ),
        Message::AttachmentRead(Ok(attachment)) => update(state, Message::AttachmentPicked(Some(attachment))),
        Message::AttachmentRead(Err(why)) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.toast(ToastKind::Error, why);
            }
            Task::none()
        }
        Message::PasteImage => match &state.screen {
            Screen::LoggedIn(session) if session.selected_room.is_some() || session.web_chat.is_some() => {
                Task::perform(async { pasted() }, Message::Pasted)
            }
            _ => Task::none(),
        },
        Message::Pasted(Pasted::Image(image)) => match image {
            Some(attachment) => update(state, Message::AttachmentPicked(Some(attachment))),
            None => Task::none(),
        },
        Message::Pasted(Pasted::Files(read, text)) => {
            let Screen::LoggedIn(session) = &mut state.screen else { return Task::none() };
            // The composer may have pasted the files' paths as text too.
            if let Some(text) = text.as_deref().map(str::trim_end).filter(|t| !t.is_empty()) {
                let draft = session.message_draft.text();
                if let Some(kept) = draft.trim_end().strip_suffix(text) {
                    session.message_draft = text_editor::Content::with_text(kept);
                    session.message_draft.perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
                }
            }
            if attach_files(session, read) > 0 {
                paste_tip_done(session);
            }
            focus_composer()
        }
        Message::PasteTipDone => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                paste_tip_done(session);
            }
            focus_composer()
        }
        Message::AttachmentPicked(attachment) => {
            if let (Screen::LoggedIn(session), Some(attachment)) = (&mut state.screen, attachment) {
                attach(session, attachment);
            }
            focus_composer()
        }
        Message::ClearAttachment => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.pending_attachment =
                    (!session.queued_attachments.is_empty()).then(|| session.queued_attachments.remove(0));
            }
            focus_composer()
        }
        Message::AttachmentSent(result) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.sending_attachment = false;
                match result {
                    Ok(()) => {
                        session.pending_attachment = None;
                        session.message_draft = text_editor::Content::new();
                        if !session.queued_attachments.is_empty() {
                            session.pending_attachment = Some(session.queued_attachments.remove(0));
                            return update(state, Message::SendMessage);
                        }
                    }
                    Err(err) => session.toast(ToastKind::Error, format!("Couldn't send the file: {err}")),
                }
            }
            focus_composer()
        }
        Message::InsertEmoji(emoji) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.message_draft.perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
                session.message_draft.perform(text_editor::Action::Edit(text_editor::Edit::Paste(Arc::new(emoji.to_string()))));
            }
            // Keep the picker open for several in a row; back to typing.
            iced::widget::operation::focus(iced::widget::Id::new(COMPOSER_INPUT))
        }
        Message::SendMessage => {
            // `/name` of one of the chat's commands: run it, not send it.
            if let Screen::LoggedIn(session) = &state.screen
                && let Some((_, _, commands)) = &session.commands
            {
                let draft = session.message_draft.text();
                let name = draft.trim().strip_prefix('/').unwrap_or("");
                if let Some(command) = commands.iter().find(|c| !name.is_empty() && c.name == name) {
                    return update(state, Message::CommandPick(command.id.clone()));
                }
            }
            Task::batch([send_message(state), focus_composer()])
        }
        Message::MessageSent(result) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Err(err) = result
            {
                session.toast(ToastKind::Error, format!("Failed to send: {err}"));
            }
            Task::none()
        }
        Message::AcceptVerification => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            let Some(prompt) = &mut session.verification else {
                return Task::none();
            };
            prompt.stage = VerifyStage::Accepted;
            let (Some(client), user_id, flow_id) = (
                session.client.clone(),
                prompt.user_id.clone(),
                prompt.flow_id.clone(),
            ) else {
                return Task::none();
            };
            Task::perform(
                async move {
                    client
                        .accept_verification(&user_id, &flow_id)
                        .await
                        .map_err(|e| e.to_string())
                },
                Message::VerificationActionFinished,
            )
        }
        Message::ConfirmVerification => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            let Some(prompt) = &mut session.verification else {
                return Task::none();
            };
            prompt.stage = VerifyStage::Confirmed;
            let (Some(client), user_id, flow_id) = (
                session.client.clone(),
                prompt.user_id.clone(),
                prompt.flow_id.clone(),
            ) else {
                return Task::none();
            };
            Task::perform(
                async move {
                    client
                        .confirm_verification(&user_id, &flow_id)
                        .await
                        .map_err(|e| e.to_string())
                },
                Message::VerificationActionFinished,
            )
        }
        Message::CancelVerification => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            let Some(prompt) = session.verification.take() else {
                return Task::none();
            };
            let Some(client) = session.client.clone() else { return Task::none() };
            Task::perform(
                async move {
                    client
                        .cancel_verification(&prompt.user_id, &prompt.flow_id)
                        .await
                        .map_err(|e| e.to_string())
                },
                Message::VerificationActionFinished,
            )
        }
        Message::VerificationActionFinished(result) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Err(err) = result
            {
                session.verification = None;
                session.toast(ToastKind::Error, format!("Verification failed: {err}"));
            }
            Task::none()
        }
        Message::PlaceCall => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            if session.call.is_some() {
                return Task::none();
            }
            let Some(room_id) = session.selected_room.clone() else {
                return Task::none();
            };
            let Some(client) = session.client.clone() else { return Task::none() };
            let peer = session
                .rooms
                .iter()
                .find(|r| r.id == room_id)
                .map(|r| r.name.clone())
                .unwrap_or_else(|| "call".to_string());
            session.call = Some(CallUi {
                call_id: String::new(),
                peer,
                state: CallUiState::OutgoingRinging,
            });
            Task::perform(
                async move { client.place_call(&room_id).await },
                Message::CallActionFinished,
            )
        }
        Message::AcceptCall => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            if !session
                .call
                .as_ref()
                .is_some_and(|c| c.state == CallUiState::IncomingRinging)
            {
                return Task::none();
            }
            let Some(client) = session.client.clone() else { return Task::none() };
            Task::perform(
                async move { client.accept_call().await },
                Message::CallActionFinished,
            )
        }
        Message::HangUp => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            session.call = None;
            let Some(client) = session.client.clone() else { return Task::none() };
            Task::perform(
                async move { client.hangup().await },
                Message::CallActionFinished,
            )
        }
        Message::VideoPrune => {
            state.video.retain(|id, tile| video_live(id, tile));
            if state.video.is_empty() {
                state.video_big = false;
            }
            Task::none()
        }
        Message::VideoBig(big) => {
            state.video_big = big;
            Task::none()
        }
        Message::Integration(id, update) => integrations::update(state, id, update),
        Message::Integrations(a) => integrations::act(state, a),
        Message::IntegrationCall(network, a) => {
            integrations::calls::act(state, network, a);
            Task::none()
        }
        Message::IntegrationSection(network, section) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.active_space = None;
                session.active_mesh_space = None;
                if session.show_members {
                    state.integrations.members(network, &section);
                }
                session.active_section = Some((network, section));
            }
            Task::none()
        }
        // In Discord voice, mute/deafen act on that call.
        Message::ToggleMute if integrations::calls::in_voice(state).is_some() => {
            if let Some((network, _)) = integrations::calls::in_voice(state) {
                integrations::calls::act(state, network, integrations::calls::CallAct::Mute);
            }
            Task::none()
        }
        Message::ToggleDeafen if integrations::calls::in_voice(state).is_some() => {
            if let Some((network, _)) = integrations::calls::in_voice(state) {
                integrations::calls::act(state, network, integrations::calls::CallAct::Deafen);
            }
            Task::none()
        }
        Message::CloseRequested => iced::exit(),
        Message::WindowReady(raw_id) => {
            titlebar::set_window(raw_id);
            titlebar::paint(&state.palette);
            Task::none()
        }
        Message::CheckUpdate(asked) => {
            if matches!(state.update, Updating::Checking | Updating::Installing(_)) {
                return Task::none();
            }
            state.update = Updating::Checking;
            Task::perform(update::check(), move |found| {
                Message::UpdateChecked(asked, found)
            })
        }
        Message::UpdateChecked(asked, found) => {
            state.update = match found {
                Ok(Some(release)) => {
                    if !asked {
                        notify(
                            format!("Aflos {} is out", release.version),
                            "Update from Settings (the bottom left).".into(),
                        );
                    }
                    Updating::Available(release)
                }
                Ok(None) if asked => Updating::UpToDate,
                // On its own at start-up, offline or rate-limited: say nothing.
                Err(err) if asked => Updating::Failed(err),
                _ => Updating::Idle,
            };
            Task::none()
        }
        Message::InstallUpdate => {
            let Updating::Available(release) = state.update.clone() else {
                return Task::none();
            };
            state.update = Updating::Installing(release.version.clone());
            Task::perform(update::install(release), Message::UpdateInstalled)
        }
        // The installer (or the relaunch) takes it from here.
        Message::UpdateInstalled(Ok(())) => iced::exit(),
        Message::UpdateInstalled(Err(err)) => {
            state.update = Updating::Failed(err);
            Task::none()
        }
        Message::People(msg) => people::update(state, msg),
        Message::Keys(msg) => hotkeys::update(state, msg),
        Message::OpenCreate => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.overlay = Some(Overlay::Create);
            }
            Task::none()
        }
        Message::Create(then) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.overlay.take_if(|o| matches!(o, Overlay::Create));
            }
            Task::batch(
                then.into_iter()
                    .map(|m| update(state, m))
                    .collect::<Vec<_>>(),
            )
        }
        Message::OpenJoinServer(network) => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            session.overlay = Some(Overlay::JoinServer(JoinServer {
                network,
                ..JoinServer::default()
            }));
            iced::widget::operation::focus(iced::widget::Id::new(INVITE_INPUT))
        }
        Message::JoinServerLink(link) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(Overlay::JoinServer(dialog)) = &mut session.overlay
            {
                dialog.link = link;
            }
            Task::none()
        }
        Message::JoinServerSubmit => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(Overlay::JoinServer(dialog)) = &mut session.overlay
                && !dialog.busy
                && !dialog.link.trim().is_empty()
            {
                let join = aflos_integration::Cmd::JoinByLink {
                    link: dialog.link.trim().to_owned(),
                };
                match state.integrations.send(dialog.network, join) {
                    Some(id) => {
                        dialog.waiting = Some(id);
                        dialog.busy = true;
                        dialog.note = None;
                    }
                    None => {
                        let name = dialog.network.spec().name;
                        dialog.note = Some((format!("✗ {name} isn't running."), true));
                    }
                }
            }
            Task::none()
        }
        Message::SoundsEnabled(on) => {
            state.sounds.enabled = on;
            persist(|c| c.sounds.enabled = on);
            Task::none()
        }
        Message::SoundVolume(volume) => {
            state.sounds.volume = volume;
            Task::none()
        }
        Message::SoundVolumeSaved => {
            let volume = state.sounds.volume;
            persist(|c| c.sounds.volume = volume);
            sounds::play(sounds::Sound::Message(Network::Matrix), &state.sounds, speaker(state));
            Task::none()
        }
        Message::SoundTest(sound) => {
            // Plays once (a ring too), even with sounds switched off.
            let once = sounds::Settings { enabled: true, ..state.sounds.clone() };
            sounds::play(sound, &once, speaker(state));
            Task::none()
        }
        Message::SoundPick(sound) => Task::perform(
            async {
                rfd::AsyncFileDialog::new()
                    .set_title("Pick a sound")
                    .add_filter("Sounds", &["wav", "mp3", "ogg", "oga", "flac"])
                    .pick_file()
                    .await
                    .map(|f| f.path().to_path_buf())
            },
            move |path| Message::SoundPicked(sound, path),
        ),
        Message::SoundPicked(sound, Some(path)) => {
            let path = path.to_string_lossy().into_owned();
            if let Err(err) = sounds::decode(&path) {
                if let Screen::LoggedIn(session) = &mut state.screen {
                    session.toast(ToastKind::Warn, format!("Can't use that sound: {err}"));
                }
                return Task::none();
            }
            state.sounds.files.insert(sound.key(), path.clone());
            persist(|c| {
                c.sounds.files.insert(sound.key(), path);
            });
            update(state, Message::SoundTest(sound))
        }
        Message::SoundPicked(_, None) => Task::none(),
        Message::SoundReset(sound) => {
            state.sounds.files.remove(&sound.key());
            persist(|c| {
                c.sounds.files.remove(&sound.key());
            });
            Task::none()
        }
        Message::ToggleMute => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            session.self_muted = !session.self_muted;
            let muted = session.self_muted;
            let Some(client) = session.client.clone() else { return Task::none() };
            Task::perform(
                async move {
                    client.set_call_muted(muted).await;
                    Ok(())
                },
                Message::CallActionFinished,
            )
        }
        Message::ToggleDeafen => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            session.self_deafened = !session.self_deafened;
            // Deafening also mutes the mic; undeafening unmutes it.
            session.self_muted = session.self_deafened;
            let (deafened, muted) = (session.self_deafened, session.self_muted);
            let Some(client) = session.client.clone() else { return Task::none() };
            Task::perform(
                async move {
                    client.set_call_deafened(deafened).await;
                    client.set_call_muted(muted).await;
                    Ok(())
                },
                Message::CallActionFinished,
            )
        }
        Message::MembersLoaded(room_id, members) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && session.selected_room.as_ref() == Some(&room_id)
            {
                let task = load_avatars(session, members.iter().filter_map(|m| m.avatar.clone()));
                session.members = members;
                return task;
            }
            Task::none()
        }
        Message::ProfileLoaded(profile) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                let task = load_avatars(session, profile.avatar.clone());
                session.my_profile = Some(profile);
                return task;
            }
            Task::none()
        }
        Message::Frame(now) => {
            tracing::trace!("motion frame");
            state.now = now;
            if !motion_running(state) {
                state.motion_until = None;
            }
            Task::none()
        }
        Message::Tick => {
            // Advance the background animation (ticks ~15 fps, however late they come).
            state.rain_time = state.rain_start.elapsed().as_secs_f32();
            Task::none()
        }
        Message::EnsureBackupFinished(result) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                match result {
                    Ok(Some(key)) => {
                        // Backup was just enabled; surface the key to save.
                        session.backup.status = Some(BackupStatus::Enabled);
                        session.backup.new_key = Some(key);
                        session.backup.message = Some(
                            "Secure Backup was enabled automatically. Open Settings to view and save your recovery key."
                                .to_string(),
                        );
                        session.toast(ToastKind::Ok, "Secure Backup enabled — open Settings to save your recovery key."
                                .to_string(),);
                    }
                    Ok(None) => {
                        session.backup.status = session.client.as_ref().map(|c| c.backup_status());
                    }
                    Err(err) => tracing::warn!("auto backup enable failed: {err}"),
                }
            }
            Task::none()
        }
        Message::InputDeviceSelected(value) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.selected_input = value;
                apply_audio_devices(session);
                state.integrations.set_devices(chosen(&session.selected_input), chosen(&session.selected_output));
            }
            Task::none()
        }
        Message::OutputDeviceSelected(value) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.selected_output = value;
                apply_audio_devices(session);
                state.integrations.set_devices(chosen(&session.selected_input), chosen(&session.selected_output));
            }
            Task::none()
        }
        Message::CallActionFinished(result) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Err(err) = result
            {
                session.call = None;
                session.toast(ToastKind::Error, format!("Call failed: {err}"));
            }
            Task::none()
        }
        Message::OpenDiscordVoice => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(voice) = &session.discord_voice
            {
                let (what, result) = match voice {
                    theme::DiscordVoice::Url(url) => (url, open_url(url)),
                    theme::DiscordVoice::Command(cmd) => (cmd, run_command(cmd)),
                };
                if let Err(err) = result {
                    session.toast(ToastKind::Error, format!("Could not open {what}: {err}"));
                }
            }
            Task::none()
        }
        Message::ToggleSettings => {
            match &mut state.screen {
                Screen::LoggedIn(session) if session.show_settings => {
                    session.show_settings = false;
                    Task::none()
                }
                Screen::LoggedIn(session) => {
                    let page = session.settings_page;
                    update(state, Message::OpenSettings(page))
                }
                _ => Task::none(),
            }
        }
        Message::OpenSettings(page) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.show_settings = true;
                session.settings_page = page;
                session.focused = Pane::Chat;
                {
                    session.backup.status = session.client.as_ref().map(|c| c.backup_status());
                    // Refresh the audio device lists (default sentinel first).
                    session.input_devices = std::iter::once(DEFAULT_DEVICE.to_string())
                        .chain(AflosClient::audio_input_devices())
                        .collect();
                    session.output_devices = std::iter::once(DEFAULT_DEVICE.to_string())
                        .chain(AflosClient::audio_output_devices())
                        .collect();
                }
            }
            Task::none()
        }
        Message::SetupBackup => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            let Some(client) = session.client.clone() else { return Task::none() };
            session.backup.busy = true;
            session.backup.message = Some("Setting up Secure Backup…".to_string());
            Task::perform(
                async move { client.enable_secure_backup().await },
                Message::BackupSetupFinished,
            )
        }
        Message::BackupSetupFinished(result) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.backup.busy = false;
                match result {
                    Ok(key) => {
                        session.backup.new_key = Some(key);
                        session.backup.message = Some(
                            "Secure Backup enabled. Save the recovery key below — it will not be shown again."
                                .to_string(),
                        );
                        session.backup.status = session.client.as_ref().map(|c| c.backup_status());
                    }
                    Err(err) => session.backup.message = Some(format!("Setup failed: {err}")),
                }
            }
            Task::none()
        }
        Message::RecoveryKeyInput(value) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.backup.key_input = value;
            }
            Task::none()
        }
        Message::RestoreBackup => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            let key = session.backup.key_input.trim().to_string();
            if key.is_empty() {
                return Task::none();
            }
            let Some(client) = session.client.clone() else { return Task::none() };
            session.backup.busy = true;
            session.backup.message = Some("Restoring from backup…".to_string());
            Task::perform(
                async move { client.restore_secure_backup(&key).await },
                Message::BackupRestoreFinished,
            )
        }
        Message::BackupRestoreFinished(result) => {
            let mut reload = Task::none();
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.backup.busy = false;
                match result {
                    Ok(()) => {
                        session.backup.key_input.clear();
                        session.backup.message = Some(
                            "Restored from backup. Previously unreadable messages should decrypt shortly."
                                .to_string(),
                        );
                        session.backup.status = session.client.as_ref().map(|c| c.backup_status());
                        // Reload the open room so newly-decryptable messages appear.
                        if let Some(room_id) = session.selected_room.clone() {
                            reload = load_timeline(session.client.clone(), room_id);
                        }
                    }
                    Err(err) => session.backup.message = Some(format!("Restore failed: {err}")),
                }
            }
            reload
        }
        Message::ThemeChosen(choice) => {
            if let Err(err) = theme::save_choice(&config_path(), &choice) {
                tracing::warn!("failed to persist theme choice: {err}");
            }
            // A first custom theme starts from the colors on screen, not the defaults.
            if choice == theme::CUSTOM && !theme_path().exists() {
                let current = theme::Palette {
                    background: theme::to_hex(state.palette.background()),
                    surface: theme::to_hex(state.palette.surface()),
                    surface_alt: theme::to_hex(state.palette.surface_alt()),
                    accent: theme::to_hex(state.palette.accent()),
                    text: theme::to_hex(state.palette.text()),
                    ..theme::Palette::default()
                };
                if let Err(err) = theme::save_palette(&theme_path(), &current) {
                    tracing::warn!("failed to write theme.toml: {err}");
                }
            }
            state.theme_choice = choice;
            state.color_edit = None;
            reload_theme(state);
            Task::none()
        }
        Message::EditColor(key) => {
            let open = state.color_edit.as_ref().map(|e| e.key);
            state.color_edit = key.filter(|k| open != Some(*k)).map(|key| {
                let color = state.palette.get(key);
                ColorEdit { key, hex: theme::to_hex(color), hsl: theme::to_hsl(color) }
            });
            Task::none()
        }
        Message::ColorHex(hex) => {
            let Some(edit) = &mut state.color_edit else { return Task::none() };
            let valid = theme::valid_hex(&hex);
            edit.hex = hex;
            if let Some(valid) = valid {
                edit.hsl = theme::to_hsl(theme::parse_hex(&valid));
                let key = edit.key;
                set_color(state, key, Some(valid));
            }
            Task::none()
        }
        Message::ColorHsl(channel, value) => {
            let Some(edit) = &mut state.color_edit else { return Task::none() };
            edit.hsl[channel] = value;
            edit.hex = theme::to_hex(theme::from_hsl(edit.hsl));
            let (key, hex) = (edit.key, edit.hex.clone());
            set_color(state, key, Some(hex));
            Task::none()
        }
        Message::ColorReset => {
            let Some(key) = state.color_edit.as_ref().map(|e| e.key) else { return Task::none() };
            set_color(state, key, None);
            let color = state.palette.get(key);
            state.color_edit = Some(ColorEdit { key, hex: theme::to_hex(color), hsl: theme::to_hsl(color) });
            Task::none()
        }
        Message::FocusPane(pane) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.focused = pane;
            }
            Task::none()
        }
        Message::ToggleMembers => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.show_members = !session.show_members;
                if session.show_members
                    && let Some((network, section)) = session.active_section.clone()
                {
                    state.integrations.members(network, &section);
                }
            }
            Task::none()
        }
        Message::Escape => {
            if let Some(back) = mesh_ui::on_escape(state) {
                return update(state, back);
            }
            if let Screen::LoggedIn(session) = &mut state.screen {
                // The dialog up over everything goes first.
                if session.overlay.take().is_some()
                    || mesh_spaces::close_form(&mut state.mesh)
                    || mesh_ui::close_dialog(&mut state.mesh)
                    || profile_ui::close_dialog(&mut state.mesh.profile)
                {
                } else if session.confirm_delete.is_some() {
                    session.confirm_delete = None;
                } else if session.reacting.is_some() {
                    session.reacting = None;
                } else if session.replying.is_some() {
                    session.replying = None;
                    return focus_composer();
                } else if session.editing.take().is_some() {
                    // As the edit bar's ✕: the draft was the message's text.
                    session.message_draft = text_editor::Content::new();
                    return focus_composer();
                } else if session.emoji_open {
                    session.emoji_open = false;
                } else {
                    session.show_settings = false;
                }
            }
            Task::none()
        }
        Message::SpaceSelected(space) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.active_space = space;
                session.active_mesh_space = None;
                session.active_section = None;
                session.focused = Pane::Channels;
            }
            Task::none()
        }
        Message::SpaceKey(n) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(group) = session.groups.get(n)
            {
                session.active_space = group.id().cloned();
                session.active_mesh_space = None;
                session.active_section = None;
                session.focused = Pane::Channels;
            }
            Task::none()
        }
        Message::MeshSpaceSelected(space) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.active_space = None;
                session.active_section = None;
                session.active_mesh_space = Some(space);
                session.focused = Pane::Channels;
            }
            Task::none()
        }
        Message::MeshSpaceMute(space, on) => {
            let muted = &mut state.mesh.muted_spaces;
            muted.retain(|s| *s != space);
            if on {
                muted.push(space);
            }
            let list = muted.clone();
            persist(|c| c.muted_spaces = list);
            Task::none()
        }
        Message::ToggleFolder(network) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                if let Network::Integration(_) = network {
                    let closed = &mut session.folders_closed;
                    match closed.iter().position(|n| *n == network) {
                        Some(at) => drop(closed.remove(at)),
                        None => closed.push(network),
                    }
                } else {
                    let open = &mut session.folders_open[folder_index(network)];
                    *open = !*open;
                }
            }
            Task::none()
        }
        Message::HomeFilter(filter) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.home_filter = filter;
            }
            Task::none()
        }
        Message::WebChatSelected(channel) => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            let clients = clients!(state);
            if let Some(previous) = session.web_chat.as_ref().filter(|c| c.network != channel.network) {
                clients.close(previous);
            }
            if !clients.open(&channel) {
                let name = channel.network.spec().name;
                session.toast(ToastKind::Warn, format!("{name} isn't running."));
            }
            session.selected_room = None;
            session.int_friends = None;
            session.recording = None;
            session.commands = None;
            // Side panes stay only for a chat they lead to: a search hit, one
            // of the threads listed; else they'd show the last chat's.
            let (net, id) = (channel.network, channel.id.as_str());
            session.pins = session.pins.take().filter(|x| x.network == net && x.chat == id);
            session.search = session.search.take().filter(|x| x.network == net && (x.everywhere || x.chat == id));
            session.threads = session
                .threads
                .take()
                .filter(|x| x.network == net && (x.chat == id || x.list.iter().any(|t| t.id == id)));
            session.web_chat = Some(channel);
            (session.hovered, session.reacting, session.replying, session.editing) = (None, None, None, None);
            (session.mesh_mine, session.mesh_editable, session.web_marks) = Default::default();
            session.confirm_delete = None;
            session.focused = Pane::Chat;
            session.timeline.clear();
            session.members.clear();
            session.show_settings = false;
            focus_composer()
        }
        Message::AccountsOpen(id) => {
            let task = update(state, Message::OpenSettings(SettingsPage::Accounts));
            Task::batch([task, update(state, Message::AccountsPick(id))])
        }
        Message::AccountsPick(id) => {
            state.accounts = accounts::Panel { selected: Some(id), ..accounts::Panel::default() };
            if let Some(network) = Network::from_id(id)
                && matches!(accounts::link(state, network), accounts::Link::Offline)
            {
                return update(state, Message::AccountsReconnect(id));
            }
            match accounts::first_field(state, id) {
                Some(field) => iced::widget::operation::focus(iced::widget::Id::new(field)),
                None => Task::none(),
            }
        }
        Message::AccountsReconnect(id) => {
            state.accounts = accounts::Panel { selected: Some(id), linking: true, ..accounts::Panel::default() };
            if let Some(network) = Network::from_id(id)
                && let Err(err) = accounts::start_link(state, network)
                && let Screen::LoggedIn(session) = &mut state.screen
            {
                session.toast(ToastKind::Error, format!("Couldn't open {}: {err}", network.spec().name));
            }
            Task::none()
        }
        Message::AccountsStep(step) => {
            state.accounts.step = step;
            Task::none()
        }
        Message::AccountsDone => {
            state.accounts.step = 0;
            state.accounts.linking = false;
            Task::none()
        }
        Message::SignOut(network) => {
            if !state.accounts.confirm_sign_out {
                state.accounts.confirm_sign_out = true;
                return Task::none();
            }
            state.accounts.confirm_sign_out = false;
            let id = network.spec().id;
            state.linked.retain(|l| l != id);
            let linked = state.linked.clone();
            persist(|c| c.linked = linked);
            match network {
                Network::Matrix => return update(state, Message::LogOut),
                // Bridged into Matrix: nothing of its own to sign out of.
                Network::Discord => {}
                Network::Integration(_) => {
                    state
                        .integrations
                        .send(network, aflos_integration::Cmd::SignOut);
                }
                // Not in the accounts panel: its identity has its own screens.
                Network::Mesh => {}
            }
            Task::none()
        }
        Message::ToggleSync(id, key) => {
            let entry = format!("{id}:{key}");
            if let Some(i) = state.sync_off.iter().position(|e| *e == entry) {
                state.sync_off.remove(i);
            } else {
                state.sync_off.push(entry);
            }
            let off = state.sync_off.clone();
            persist(|c| c.sync_off = off);
            Task::none()
        }
        Message::OpenJump => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.overlay = Some(Overlay::Jump(String::new()));
                return iced::widget::operation::focus(iced::widget::Id::new(JUMP_INPUT));
            }
            Task::none()
        }
        Message::JumpInput(query) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.overlay = Some(Overlay::Jump(query));
            }
            Task::none()
        }
        Message::JumpSubmit => {
            let Screen::LoggedIn(session) = &state.screen else {
                return Task::none();
            };
            match jump_matches(session, state).into_iter().next() {
                Some(hit) => update(state, Message::JumpPick(Box::new(hit.go))),
                None => Task::none(),
            }
        }
        Message::JumpPick(go) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.overlay.take_if(|o| matches!(o, Overlay::Jump(..)));
            }
            update(state, *go)
        }
        Message::JumpTo(room_id) => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            session.overlay.take_if(|o| matches!(o, Overlay::Jump(..)));
            session.active_mesh_space = None;
            session.active_section = None;
            if session.groups.iter().any(|g| g.id() == Some(&room_id)) {
                session.active_space = Some(room_id);
                session.focused = Pane::Channels;
                return Task::none();
            }
            // Stay in the current space if the room is in it; otherwise the first one listing it.
            let in_group = |g: &SpaceGroup| g.rooms.iter().any(|r| r.id == room_id);
            if !session
                .groups
                .iter()
                .any(|g| g.id() == session.active_space.as_ref() && in_group(g))
                && let Some(group) = session.groups.iter().find(|g| in_group(g))
            {
                session.active_space = group.id().cloned();
            }
            update(state, Message::RoomSelected(room_id))
        }
        Message::DensityChosen(density) => {
            state.density = density;
            persist(|c| c.density = Some(density));
            Task::none()
        }
        Message::ToggleExtra(extra) => {
            let x = &mut state.extras;
            let flag = match extra {
                Extra::Translucent => &mut x.translucent_panes,
                Extra::Tags => &mut x.show_network_tags,
                Extra::PlainText => &mut x.plain_text_mode,
                Extra::Bubbles => &mut x.bubbles,
                Extra::Motion => &mut x.motion,
                Extra::MotionFollow => &mut x.motion_from_hyprland,
                Extra::MotionWindows => &mut x.motion_windows,
                Extra::MotionWorkspaces => &mut x.motion_workspaces,
                Extra::MotionBorder => &mut x.motion_border,
                Extra::MotionFade => &mut x.motion_fade,
            };
            *flag = !*flag;
            let extras = *x;
            persist(|c| c.extras = extras);
            refresh_motion(state);
            // Turning plain-text off: fetch the images it skipped.
            match &mut state.screen {
                Screen::LoggedIn(session) if !extras.plain_text_mode => load_images(session),
                _ => Task::none(),
            }
        }
        Message::BubbleColorChosen(mine, color) => {
            let x = &mut state.extras;
            *(if mine {
                &mut x.bubble_mine
            } else {
                &mut x.bubble_theirs
            }) = color;
            let extras = *x;
            persist(|c| c.extras = extras);
            Task::none()
        }
        Message::BubbleOpacity(percent) => {
            state.extras.bubble_opacity = percent;
            Task::none()
        }
        Message::MotionSpeed(percent) => {
            state.extras.motion_speed = percent;
            refresh_motion(state);
            Task::none()
        }
        Message::ExtrasSaved => {
            let extras = state.extras;
            persist(|c| c.extras = extras);
            Task::none()
        }
        Message::AnimationChosen(animation) => {
            state.extras.digital_rain = animation.is_some();
            if let Some(animation) = animation {
                state.extras.animation = animation;
            }
            let extras = state.extras;
            persist(|c| c.extras = extras);
            Task::none()
        }
        Message::PickBackground => Task::perform(
            async {
                rfd::AsyncFileDialog::new()
                    .set_title("Background image")
                    .add_filter("Images", &["png", "jpg", "jpeg"])
                    .pick_file()
                    .await
                    .map(|f| f.path().to_path_buf())
            },
            Message::BackgroundPicked,
        ),
        Message::BackgroundPicked(Some(path)) => {
            let saved = path.to_string_lossy().into_owned();
            persist(|c| c.background_image = Some(saved));
            state.background = Some((path.clone(), iced::widget::image::Handle::from_path(path)));
            Task::none()
        }
        Message::BackgroundPicked(None) => Task::none(),
        Message::ClearBackground => {
            persist(|c| c.background_image = None);
            state.background = None;
            Task::none()
        }
        Message::ExportTheme => {
            let toml = theme::export_toml(
                &state.theme_choice,
                &state.palette,
                &state.layout,
                state.layout_from_hyprland,
                state.density,
                &state.extras,
            );
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.toast(ToastKind::Ok, "theme.toml copied to the clipboard.");
            }
            iced::clipboard::write(toml)
        }
        Message::CopyText(body) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.toast(ToastKind::Ok, "Copied.");
            }
            iced::clipboard::write(body)
        }
        Message::OpenUrl(url) => {
            if let Err(err) = open_url(&url) {
                tracing::warn!("open url {url}: {err}");
            }
            Task::none()
        }
        Message::HoverMessage(id) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.hovered = Some(id);
            }
            Task::none()
        }
        Message::TimelineScrolled(top) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.hovered = None;
            }
            if top {
                integrations::chats::older(state);
                mesh_dm::older(state);
            }
            Task::none()
        }
        Message::UnhoverMessage(id) => {
            // Only if it's still this one: entering the next can come first.
            if let Screen::LoggedIn(session) = &mut state.screen
                && session.hovered.as_ref() == Some(&id)
            {
                session.hovered = None;
            }
            Task::none()
        }
        Message::ToggleReactPicker(id) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.reacting = if session.reacting.as_ref() == Some(&id) { None } else { Some(id) };
            }
            Task::none()
        }
        Message::React { id, emoji } => {
            let Screen::LoggedIn(session) = &mut state.screen else { return Task::none() };
            session.reacting = None;
            if session.web_chat.as_ref().is_some_and(|c| c.network == Network::Mesh) {
                // "" takes ours back: Aflos needs to know which one.
                let ours = || {
                    let row = session.timeline.iter().find(|m| m.web_id.as_deref() == Some(id.as_str()));
                    row.and_then(|m| m.reactions.iter().find(|r| r.by_me)).map(|r| r.key.clone())
                };
                let (emoji, on) = if emoji.is_empty() {
                    (ours().unwrap_or_default(), false)
                } else {
                    (emoji, true)
                };
                if let Some(node) = state.mesh.node.as_ref().filter(|_| !emoji.is_empty()) {
                    mesh_spaces::react(
                        node,
                        session.web_chat.as_ref().map(|c| c.id.as_str()),
                        &id,
                        &emoji,
                        on,
                    );
                }
            } else if let Some(network) = session
                .web_chat
                .as_ref()
                .map(|c| c.network)
                .filter(|n| matches!(n, Network::Integration(_)))
            {
                state.integrations.send(
                    network,
                    aflos_integration::Cmd::React { message: id, emoji },
                );
            }
            Task::none()
        }
        Message::Unreact { id, emoji } => {
            let Screen::LoggedIn(session) = &mut state.screen else { return Task::none() };
            let Some(chat) = session.web_chat.clone() else { return Task::none() };
            if chat.network == Network::Mesh {
                if let Some(node) = state.mesh.node.as_ref() {
                    mesh_spaces::react(node, Some(chat.id.as_str()), &id, &emoji, false);
                }
            } else if matches!(chat.network, Network::Integration(_)) {
                let named = session.int_actions.get(&chat.network).is_some_and(|a| a.contains(&aflos_integration::Action::Unreact));
                let cmd = if named {
                    aflos_integration::Cmd::Unreact { message: id, emoji }
                } else {
                    aflos_integration::Cmd::React { message: id, emoji: String::new() }
                };
                state.integrations.send(chat.network, cmd);
            }
            Task::none()
        }
        Message::ReplyTo(id, quote) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.replying = Some((id, quote));
            }
            focus_composer()
        }
        Message::CancelReply => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                if session.editing.take().is_some() {
                    session.message_draft = text_editor::Content::new();
                }
                session.replying = None;
            }
            focus_composer()
        }
        Message::MeshEdit(id, text) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.replying = None;
                session.editing = Some(id);
                session.message_draft = text_editor::Content::with_text(&text);
                session.message_draft.perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
            }
            focus_composer()
        }
        Message::MeshDelete(id, everyone) => {
            let chat = match &state.screen {
                Screen::LoggedIn(session) => session.web_chat.as_ref().map(|c| c.id.clone()),
                _ => None,
            };
            if let Some(network) = web_integration(state) {
                state.integrations.send(
                    network,
                    aflos_integration::Cmd::Delete {
                        message: id,
                        everyone,
                    },
                );
                return Task::none();
            }
            if let Some(node) = &state.mesh.node {
                mesh_spaces::delete(node, chat.as_deref(), &id, everyone);
            }
            Task::none()
        }
        Message::VoiceToggle(key) => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            let total = session.voice_pcm.get(&key).map_or(0, |pcm| pcm.len());
            if let Some(player) = session.player.as_mut().filter(|pl| pl.key == key) {
                if player.loading {
                    return Task::none();
                }
                if player.out.is_some() {
                    // Pause: stop the stream, remember where.
                    player.position = player.position();
                    player.out = None;
                    return Task::none();
                }
                let from = if player.position >= total { 0 } else { player.position };
                return play_voice(session, key, from);
            }
            session.player = None;
            if total > 0 {
                return play_voice(session, key, 0);
            } else if key.starts_with("int:") {
                integrations::chats::want_voice(state, key);
            } else if key.starts_with("mesh-file:") {
                // Fetched (or found kept) by mesh-node; `mesh_dm` decodes it.
                clients!(state).fetch_media(&key);
                if let Screen::LoggedIn(session) = &mut state.screen {
                    session.player = Some(Player { key, position: 0, out: None, loading: true });
                }
            }
            Task::none()
        }
        Message::VoiceSeek(key, at) => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            match session.voice_pcm.get(&key).map(|pcm| pcm.len()) {
                Some(total) => play_voice(session, key, (total as f32 * at.clamp(0.0, 1.0)) as usize),
                // Not decoded yet: start it from the top.
                None => update(state, Message::VoiceToggle(key)),
            }
        }
        Message::VoiceSpeed => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            session.voice_speed = match session.voice_speed {
                s if s < 1.25 => 1.5,
                s if s < 1.75 => 2.0,
                _ => 1.0,
            };
            // Carry on from the same spot at the new speed.
            match &session.player {
                Some(pl) if pl.out.is_some() => {
                    let (key, at) = (pl.key.clone(), pl.position());
                    play_voice(session, key, at)
                }
                _ => Task::none(),
            }
        }
        Message::VoiceStretched { key, speed, samples, from } => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            session.voice_pcm.insert(stretched_key(&key, speed), samples);
            let waiting = session.player.as_ref().is_some_and(|pl| pl.key == key && pl.loading);
            if waiting && session.voice_speed == speed {
                return play_voice(session, key, from);
            }
            Task::none()
        }
        Message::StatusTick => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.toasts.retain(|t| t.at.elapsed() < t.kind.lasts());
            }
            Task::none()
        }
        Message::DismissToast(id) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.toasts.retain(|t| t.id != id);
            }
            Task::none()
        }
        Message::MediaTick => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.anim_ms += MEDIA_TICK_MS;
                // A finished voice note stops and rewinds.
                if let Some(player) = &mut session.player
                    && let Some(playing) = &player.out
                    && playing.left.lock().map(|l| l.is_empty()).unwrap_or(true)
                {
                    player.out = None;
                    player.position = 0;
                }
            }
            Task::none()
        }
        Message::OpenImage(key, full) => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            if let Some(full) = &full
                && wants(&mut session.images, cache::Kind::Media, full)
            {
                clients!(state).fetch_media(full);
            }
            session.overlay = Some(Overlay::Lightbox(key, full));
            Task::none()
        }
        Message::CloseLightbox => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.overlay.take_if(|o| matches!(o, Overlay::Lightbox(..)));
            }
            Task::none()
        }
        Message::NewChatStartWith(network, who) => {
            state
                .integrations
                .send(network, aflos_integration::Cmd::StartChat { who });
            Task::none()
        }
        Message::NewChatOpen(network) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.overlay = Some(Overlay::NewChat(NewChat {
                    network,
                    ..NewChat::default()
                }));
            }
            iced::widget::operation::focus(iced::widget::Id::new(NEW_CHAT_INPUT))
        }
        Message::NewChatQuery(query) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(Overlay::NewChat(picker)) = &mut session.overlay
            {
                let search = aflos_integration::Cmd::Search {
                    query: query.clone(),
                };
                state.integrations.send(picker.network, search);
                picker.query = query;
                picker.error = None;
            }
            Task::none()
        }
        Message::NewChatStart(who) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(Overlay::NewChat(picker)) = &mut session.overlay
            {
                let start = aflos_integration::Cmd::StartChat { who };
                match state.integrations.send(picker.network, start) {
                    Some(_) => picker.busy = true,
                    None => {
                        picker.error =
                            Some(format!("{} isn't running.", picker.network.spec().name))
                    }
                }
            }
            Task::none()
        }
        Message::ToggleArchived => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.show_archived = !session.show_archived;
            }
            Task::none()
        }
        Message::ChatArchive(network, chat_id, archive) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                let cmd = aflos_integration::Cmd::Archive {
                    chat: chat_id,
                    archived: archive,
                };
                state.integrations.send(network, cmd);
                session.toast(ToastKind::Info, if archive { "Archiving…" } else { "Unarchiving…" }.to_string());
            }
            Task::none()
        }
        Message::ChatDeleteAsk(chat_id) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.confirm_delete = Some(chat_id);
            }
            Task::none()
        }
        Message::ChatDeleteCancel => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.confirm_delete = None;
            }
            Task::none()
        }
        Message::ChatDeleteConfirm => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(chat_id) = session.confirm_delete.take()
                && let Some(network) = session.web_chat.as_ref().map(|c| c.network)
            {
                state.integrations.send(
                    network,
                    aflos_integration::Cmd::DeleteChat {
                        chat: chat_id.clone(),
                    },
                );
                // It leaves the list once it's gone; the chat closes now.
                if session.web_chat.as_ref().is_some_and(|c| c.id == chat_id) {
                    session.web_chat = None;
                    session.timeline.clear();
                }
            }
            Task::none()
        }
        Message::ForwardStart(id) => {
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.overlay = Some(Overlay::Forward(id, String::new()));
            }
            iced::widget::operation::focus(iced::widget::Id::new(FORWARD_INPUT))
        }
        Message::ForwardQuery(query) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(Overlay::Forward(_, filter)) = &mut session.overlay
            {
                *filter = query;
            }
            Task::none()
        }
        Message::ForwardTo(chat_id) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(Overlay::Forward(id, _)) = session.overlay.take_if(|o| matches!(o, Overlay::Forward(..)))
            {
                if let Some(network) = session
                    .web_chat
                    .as_ref()
                    .map(|c| c.network)
                    .filter(|n| matches!(n, Network::Integration(_)))
                {
                    state.integrations.send(
                        network,
                        aflos_integration::Cmd::Forward {
                            message: id,
                            to: chat_id,
                        },
                    );
                    session.toast(ToastKind::Info, "Forwarding…");
                    return Task::none();
                }
                let _ = (id, chat_id);
                session.toast(ToastKind::Warn, "That chat can't forward messages.");
            }
            Task::none()
        }
        Message::OpenMedia(url) if url.starts_with("int:") && cache::file(&url).is_none() => {
            integrations::chats::open(state, url);
            Task::none()
        }
        Message::OpenMedia(url) if url.starts_with("mesh-file:") => {
            // Fetched (or found kept) by mesh-node, then opened or shown in
            // its folder by `mesh_dm` (never run).
            clients!(state).fetch_media(&url);
            if let Screen::LoggedIn(session) = &mut state.screen {
                session.toast(ToastKind::Info, "Opening…");
            }
            Task::none()
        }
        Message::OpenMedia(url) => {
            // WhatsApp attachments ("wa-file:<id>") are encrypted: its hidden
            // client decrypts them, then `Event::File` opens the file. Anything
            // else (a Discord CDN URL) opens straight in the browser.
            if let Some(path) = cache::file(&url) {
                if let Err(err) = open_url(&path.to_string_lossy()) {
                    tracing::warn!("open {}: {err}", path.display());
                }
            } else if let Err(err) = open_url(&url) {
                tracing::warn!("open media {url}: {err}");
            }
            Task::none()
        }
        Message::OpenAddFriend => {
            if state.mesh_node.is_some() && mesh_ui::open(state) {
                update(state, Message::ShowFriends(mesh_ui::Tab::Add))
            } else {
                update(state, Message::OpenAddFriendDialog)
            }
        }
        Message::ShowFriends(tab) => {
            state.mesh.tab = tab;
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            if let Some(previous) = session.web_chat.take() {
                clients!(state).close(&previous);
            }
            session.selected_room = None;
            session.show_settings = false;
            session.overlay.take_if(|o| matches!(o, Overlay::AddFriend(..)));
            (session.active_space, session.active_mesh_space) = (None, None);
            session.active_section = None;
            session.focused = Pane::Chat;
            if tab == mesh_ui::Tab::Add {
                return iced::widget::operation::focus(iced::widget::Id::new(mesh_ui::CHECK_FIELD));
            }
            Task::none()
        }
        Message::OpenAddFriendDialog => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            session.overlay = Some(Overlay::AddFriend(AddFriend::default()));
            Task::batch([
                load_pending(session.client.clone()),
                iced::widget::operation::focus(iced::widget::Id::new(FRIEND_INPUT)),
            ])
        }
        Message::FriendMode(mode) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(Overlay::AddFriend(dialog)) = &mut session.overlay
            {
                dialog.mode = mode;
            }
            Task::none()
        }
        Message::FriendQuery(query) => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            let server = my_server(session);
            let Some(Overlay::AddFriend(dialog)) = &mut session.overlay else {
                return Task::none();
            };
            dialog.query = query;
            dialog.note = None;
            // Look up the profile once the input is a complete Matrix ID.
            let Detected::Matrix { id, .. } = detect_friend(&dialog.query, dialog.mode, &server) else {
                return Task::none();
            };
            if dialog.profile.as_ref().is_some_and(|(looked_up, _)| *looked_up == id) {
                return Task::none();
            }
            let Ok(user_id) = OwnedUserId::try_from(id.as_str()) else {
                return Task::none();
            };
            let Some(client) = session.client.clone() else { return Task::none() };
            Task::perform(
                async move { (id, client.display_name_of(&user_id).await) },
                |(id, name)| Message::FriendProfile(id, name),
            )
        }
        Message::FriendProfile(id, name) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(Overlay::AddFriend(dialog)) = &mut session.overlay
            {
                dialog.profile = Some((id, name));
            }
            Task::none()
        }
        Message::FriendSend => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            let server = my_server(session);
            let Some(Overlay::AddFriend(dialog)) = &mut session.overlay else {
                return Task::none();
            };
            // Only Matrix can be sent; Discord requests aren't possible through the bridge.
            let Detected::Matrix { id, .. } = detect_friend(&dialog.query, dialog.mode, &server) else {
                return Task::none();
            };
            let Ok(user_id) = OwnedUserId::try_from(id.as_str()) else {
                return Task::none();
            };
            if dialog.busy {
                return Task::none();
            }
            let Some(client) = session.client.clone() else { return Task::none() };
            dialog.busy = true;
            Task::perform(
                async move { client.start_dm(&user_id).await.map_err(|e| e.to_string()) },
                Message::FriendSent,
            )
        }
        Message::FriendSent(result) => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            let Some(Overlay::AddFriend(dialog)) = &mut session.overlay else {
                return Task::none();
            };
            dialog.busy = false;
            match result {
                // Straight into the new (or existing) DM.
                Ok(room_id) => {
                    session.overlay.take_if(|o| matches!(o, Overlay::AddFriend(..)));
                    session.active_space = None;
                    session.active_mesh_space = None;
                    session.active_section = None;
                    let Some(client) = session.client.clone() else { return Task::none() };
                    Task::batch([
                        Task::perform(async move { client.rooms().await }, Message::RoomsLoaded),
                        update(state, Message::RoomSelected(room_id)),
                    ])
                }
                Err(err) => {
                    dialog.note = Some((format!("Couldn't send: {err}"), true));
                    Task::none()
                }
            }
        }
        Message::PendingLoaded(pending) => {
            if let Screen::LoggedIn(session) = &mut state.screen
                && let Some(Overlay::AddFriend(dialog)) = &mut session.overlay
            {
                dialog.pending = pending;
            }
            Task::none()
        }
        Message::PendingAccept(room_id) => pending_action(state, move |client| async move {
            client.accept_invite(&room_id).await
        }),
        Message::PendingIgnore(room_id) => pending_action(state, move |client| async move {
            client.leave_room(&room_id).await
        }),
        Message::PendingCancel(room_id, user_id) => pending_action(state, move |client| async move {
            client.cancel_invite(&room_id, &user_id).await
        }),
        Message::PendingDone(result) => {
            let Screen::LoggedIn(session) = &mut state.screen else {
                return Task::none();
            };
            match &mut session.overlay {
                Some(Overlay::AddFriend(dialog)) => {
                    dialog.note = result.err().map(|err| (format!("That didn't work: {err}"), true));
                }
                _ => {
                    if let Err(err) = result {
                        session.toast(ToastKind::Error, format!("That didn't work: {err}"));
                    }
                }
            }
            let Some(client) = session.client.clone() else { return Task::none() };
            Task::batch([
                load_pending(session.client.clone()),
                Task::perform(async move { client.rooms().await }, Message::RoomsLoaded),
            ])
        }
        Message::ThemeCheck => {
            if theme::stamps(&state.theme_files) != state.theme_stamps {
                reload_theme(state);
            }
            Task::none()
        }
        Message::LogOut => {
            // Signs Matrix out and drops what came from it; the rest stays.
            let Screen::LoggedIn(session) = &mut state.screen else { return Task::none() };
            let Some(client) = session.client.take() else { return Task::none() };
            session.rooms.clear();
            session.groups = group_by_space(&[]);
            session.active_space = None;
            session.selected_room = None;
            session.timeline.clear();
            session.members.clear();
            session.my_profile = None;
            session.call = None;
            Task::future(async move {
                if let Err(err) = client.logout().await {
                    tracing::warn!("logout: {err}");
                }
            })
            .discard()
        }
    }
}

/// Runs an accept / ignore / cancel on a pending contact, then reloads the list.
fn pending_action<F, Fut>(state: &App, action: F) -> Task<Message>
where
    F: FnOnce(Arc<AflosClient>) -> Fut,
    Fut: std::future::Future<Output = Result<(), aflos_core::AflosError>> + Send + 'static,
{
    let Screen::LoggedIn(session) = &state.screen else {
        return Task::none();
    };
    let Some(client) = session.client.clone() else { return Task::none() };
    let job = action(client);
    Task::perform(async move { job.await.map_err(|e| e.to_string()) }, Message::PendingDone)
}

/// Saves a config change, logging (not surfacing) a failure: the setting
/// still applies for this run.
fn persist(change: impl FnOnce(&mut theme::Config)) {
    let saved = theme::update_config(&config_path(), change);
    if let Err(err) = &saved {
        tracing::warn!("failed to save config: {err}");
    }
    self::saved(saved.is_ok());
}

/// Notes a settings save for `step`'s "Saved." toast.
pub(crate) fn saved(ok: bool) {
    SAVED.store(if ok { 1 } else { 2 }, std::sync::atomic::Ordering::Relaxed);
}

/// What the last `persist` did, for `step`'s toast: 0 nothing, 1 saved, 2 failed.
static SAVED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Changes one theme.toml color and restyles from the saved file.
fn set_color(state: &mut App, key: &str, hex: Option<String>) {
    state.palette.set(key, hex);
    if let Err(err) = theme::save_palette(&theme_path(), &state.palette) {
        tracing::warn!("failed to write theme.toml: {err}");
    }
    reload_theme(state);
}

/// Re-reads the palette and layout from the current theme choice's files.
fn reload_theme(state: &mut App) {
    state.palette = theme::palette_for_choice(&state.theme_choice, &theme_path());
    state.iced_theme = state.palette.to_iced_theme();
    titlebar::paint(&state.palette);
    state.layout = theme::layout_for_config(&config_path());
    state.motion_conf = theme::hyprland_motion();
    refresh_motion(state);
    state.layout_from_hyprland = theme::load_config(&config_path())
        .layout_from_hyprland
        .unwrap_or(true);
    state.theme_reloaded = Local::now().format("%H:%M").to_string();
    state.theme_files = theme::watched_files(&state.theme_choice, &theme_path());
    state.theme_stamps = theme::stamps(&state.theme_files);
}

fn theme(state: &App, _: iced::window::Id) -> IcedTheme {
    state.iced_theme.clone()
}

fn subscription(state: &App) -> Subscription<Message> {
    Subscription::batch([
        iced::window::close_requests().map(|_| Message::CloseRequested),
        match &state.mesh_node {
            Some(exe) => Subscription::run_with(exe.clone(), mesh_events),
            None => Subscription::none(),
        },
        // Integrations start once Aflos is open.
        if mesh_ui::started(state) {
            integrations::subscription(state)
        } else {
            Subscription::none()
        },
        // Drive the animated background at ~15 fps, on every screen alike:
        // only while it's on and the window is shown and not
        // being dragged (`rain_running`). Well under any display's rate.
        if rain_running(state) {
            iced::time::every(std::time::Duration::from_millis(66)).map(|_| Message::Tick)
        } else {
            Subscription::none()
        },
        // Frames only while something animates (never with motion off).
        if motion_running(state) {
            iced::window::frames().map(Message::Frame)
        } else {
            Subscription::none()
        },
        // While the window is being dragged, look for it to stop.
        if state.moving {
            iced::time::every(std::time::Duration::from_millis(200)).map(|_| Message::MoveSettle)
        } else {
            Subscription::none()
        },
        // Toasts' timeouts, only while one is up.
        if matches!(&state.screen, Screen::LoggedIn(s) if !s.toasts.is_empty()) {
            iced::time::every(std::time::Duration::from_secs(1)).map(|_| Message::StatusTick)
        } else {
            Subscription::none()
        },
        // GIF frames and the voice player's progress, only while one is showing.
        if media_moving(state) {
            iced::time::every(std::time::Duration::from_millis(MEDIA_TICK_MS)).map(|_| Message::MediaTick)
        } else {
            Subscription::none()
        },
        // Cameras that stop sending (no "ended" from a remote that just turns
        // its camera off) go away within a couple of seconds.
        // (and "big" resets once there's none).
        if state.video.is_empty() && !state.video_big {
            Subscription::none()
        } else {
            iced::time::every(std::time::Duration::from_millis(500)).map(|_| Message::VideoPrune)
        },
        // Hot-reload the rice: an mtime poll is cheap and works everywhere.
        iced::time::every(std::time::Duration::from_secs(1)).map(|_| Message::ThemeCheck),
        // The mute and push-to-talk keys while Aflos is in the background.
        if mesh_ui::started(state) {
            hotkeys::subscription(&state.mesh.keys)
        } else {
            Subscription::none()
        },
        // Global shortcuts work even while an input has focus.
        iced::event::listen_with(|event, status, _window| match event {
            iced::Event::Keyboard(keyboard::Event::KeyReleased { key, location, modifiers, .. }) => {
                let name = hotkeys::name(&key, location, modifiers)?;
                Some(Message::Keys(hotkeys::Msg::Key { name, down: false, global: false }))
            }
            // Tab and Shift+Tab move between fields, unless something
            // (a multi-line editor) took the key itself.
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Tab),
                modifiers,
                ..
            }) if status == iced::event::Status::Ignored => Some(Message::FocusMove(!modifiers.shift())),
            // Enter that no field took (a field's own Enter submits it).
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Enter),
                ..
            }) if status == iced::event::Status::Ignored => Some(Message::EnterKey),
            // A shortcut, else maybe the mute or push-to-talk key (or the
            // one being picked in settings).
            iced::Event::Keyboard(keyboard::Event::KeyPressed { key, location, modifiers, repeat, .. }) => {
                shortcut(key.clone(), modifiers).or_else(|| {
                    let name = hotkeys::name(&key, location, modifiers).filter(|_| !repeat)?;
                    Some(Message::Keys(hotkeys::Msg::Key { name, down: true, global: false }))
                })
            }
            iced::Event::Window(iced::window::Event::Focused) => Some(Message::WindowFocused(true)),
            iced::Event::Window(iced::window::Event::Unfocused) => Some(Message::WindowFocused(false)),
            // Only a drag's first move becomes a message; the rest just note
            // the time, so dragging doesn't redraw the window on every move.
            iced::Event::Window(iced::window::Event::Moved(_)) => {
                let last = WINDOW_MOVED_MS.swap(now_ms(), std::sync::atomic::Ordering::Relaxed);
                (now_ms().saturating_sub(last) >= MOVE_SETTLE_MS).then_some(Message::WindowMoved)
            }
            iced::Event::Window(iced::window::Event::Resized(size)) => Some(Message::WindowResized(size)),
            iced::Event::Window(iced::window::Event::FileHovered(_)) => Some(Message::FileHovered),
            iced::Event::Window(iced::window::Event::FileDropped(path)) => Some(Message::FileDropped(path)),
            iced::Event::Window(iced::window::Event::FilesHoveredLeft) => Some(Message::FilesLeft),
            _ => None,
        }),
    ])
}

/// Sends the composer's draft or file to the open chat. The composer keeps
/// focus afterwards (`SendMessage`), so the next message needs no click.
fn send_message(state: &mut App) -> Task<Message> {
        let Screen::LoggedIn(session) = &mut state.screen else {
            return Task::none();
        };
        // A chosen file sends with the draft as its caption (caption may
        // be empty). Routed to the chat's own backend.
        if let Some(attachment) = session.pending_attachment.clone() {
            if session.sending_attachment {
                return Task::none();
            }
            let caption = draft(session);
            // A clone: the arms put up toasts on the session.
            match session.web_chat.clone() {
                Some(chat) if chat.network == Network::Discord => {
                    session.toast(ToastKind::Warn, "Sending files to Discord isn't ready yet — only WhatsApp and Matrix.");
                    let _ = chat;
                }
                Some(chat) if matches!(chat.network, Network::Integration(_)) => {
                    let chat = chat.clone();
                    integrations::chats::send_files(session, &state.integrations, &chat, attachment, caption);
                }
                Some(chat) if chat.network == Network::Mesh => match (&state.mesh.node, mesh_dm::staged(&attachment)) {
                    (Some(node), Ok((path, preview))) => {
                        mesh_spaces::send_file(node, &chat.id, &path.to_string_lossy(), preview.as_deref().map(|p| p.to_string_lossy()).as_deref(), None);
                        if !caption.is_empty() {
                            mesh_spaces::send(node, &state.mesh.spaces, &chat.id, &caption, None);
                        }
                        for more in std::mem::take(&mut session.queued_attachments) {
                            match mesh_dm::staged(&more) {
                                Ok((path, preview)) => mesh_spaces::send_file(
                                    node,
                                    &chat.id,
                                    &path.to_string_lossy(),
                                    preview.as_deref().map(|p| p.to_string_lossy()).as_deref(),
                                    None,
                                ),
                                Err(err) => session.toast(ToastKind::Error, format!("Couldn't send {}: {err}", more.filename)),
                            }
                        }
                        session.pending_attachment = None;
                        session.message_draft = text_editor::Content::new();
                    }
                    (None, _) => session.toast(ToastKind::Warn, "Aflos isn't running, so this can't be sent."),
                    (_, Err(err)) => session.toast(ToastKind::Error, format!("Couldn't send the file: {err}")),
                },
                _ => {
                    let Some(room_id) = session.selected_room.clone() else {
                        session.toast(ToastKind::Warn, "Pick a chat first.");
                        return Task::none();
                    };
                    let Some(client) = session.client.clone() else { return Task::none() };
                    session.sending_attachment = true;
                    return Task::perform(
                        async move {
                            client
                                .send_attachment(
                                    &room_id,
                                    &attachment.filename,
                                    &attachment.mime,
                                    attachment.data,
                                    Some(&caption),
                                )
                                .await
                                .map_err(|e| e.to_string())
                        },
                        Message::AttachmentSent,
                    );
                }
            }
            return Task::none();
        }
        let body = draft(session);
        if body.trim().is_empty() {
            return Task::none();
        }
        // A web chat sends through its hidden client; the echo comes back
        // with its messages.
        if integrations::chats::edit(session, &state.integrations, &body) {
            return Task::none();
        }
        if let (Some(id), Some(node)) = (&session.editing, &state.mesh.node) {
            mesh_spaces::edit(
                node,
                session.web_chat.as_ref().map(|c| c.id.as_str()),
                id,
                &body,
            );
            session.message_draft = text_editor::Content::new();
            session.editing = None;
            return Task::none();
        }
        // A link in an Aflos chat, with previews on: this device fetches it
        // first (5 s at most), then sends both (SPEC-link-previews LP2).
        if let Some(chat) = session.web_chat.clone().filter(|c| c.network == Network::Mesh && state.mesh.link_previews && state.mesh.node.is_some())
            && let Some(url) = link_preview::first_url(&body)
        {
            let reply_to = session.replying.take().map(|(id, _)| id);
            session.message_draft = text_editor::Content::new();
            session.toast(ToastKind::Info, "Getting the link's preview…");
            return Task::perform(link_preview::fetch(url), move |embed| Message::MeshSendWith(chat.clone(), body.clone(), reply_to.clone(), embed));
        }
        if let Some(chat) = &session.web_chat {
            let reply_to = session.replying.as_ref().map(|(id, _)| id.as_str());
            if clients!(state).send(chat, &body, reply_to) {
                session.message_draft = text_editor::Content::new();
                session.replying = None;
            } else {
                session.toast(ToastKind::Warn, "That chat's client isn't running, so this can't be sent.");
            }
            return Task::none();
        }
        let Some(room_id) = session.selected_room.clone() else {
            return Task::none();
        };
        let Some(client) = session.client.clone() else { return Task::none() };
        session.message_draft = text_editor::Content::new();
        Task::perform(
            async move { client.send_message(&room_id, &body).await.map_err(|e| e.to_string()) },
            Message::MessageSent,
        )
}


/// Whether something on screen animates: a loaded GIF in the chat or the
/// full-screen view, or a voice note playing.
fn media_moving(state: &App) -> bool {
    let Screen::LoggedIn(session) = &state.screen else {
        return false;
    };
    let gif = |key: &str| session.animations.contains_key(key);
    session.player.as_ref().is_some_and(|pl| pl.out.is_some())
        || matches!(&session.overlay, Some(Overlay::Lightbox(key, _)) if gif(key))
        || session.timeline.iter().any(|m| matches!(&m.kind, MessageKind::Image(info) if gif(&info.media.key())))
}

/// A chat a message can be forwarded to.
struct ForwardTarget<'a> {
    id: &'a str,
    name: &'a str,
    group: bool,
}

/// Where the open chat's messages can go: its own network's chats.
fn forward_targets<'a>(session: &Session, state: &'a App) -> Vec<ForwardTarget<'a>> {
    match session.web_chat.as_ref().map(|c| c.network) {
        Some(network @ Network::Integration(_)) => state
            .integrations
            .by_network(network)
            .map(|(_, live)| {
                live.chats
                    .sections
                    .iter()
                    .flat_map(|s| &s.chats)
                    .filter(|c| !c.locked)
                    .map(|c| ForwardTarget {
                        id: &c.id,
                        name: &c.name,
                        group: c.kind != aflos_integration::ChatKind::Direct,
                    })
                    .collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// An integration's person's online state and last seen (ms), for a DM's header.
fn presence(state: &App, chat: &WebChat) -> Option<(bool, Option<u64>)> {
    let (_, live) = state.integrations.by_network(chat.network)?;
    live.presence.get(&chat.id).copied()
}

/// The integration behind the open chat, if it's one of theirs.
fn web_integration(state: &App) -> Option<Network> {
    let Screen::LoggedIn(session) = &state.screen else {
        return None;
    };
    session
        .web_chat
        .as_ref()
        .map(|c| c.network)
        .filter(|n| matches!(n, Network::Integration(_)))
}

/// A desktop notification, shown off the UI thread (the D-Bus / WinRT call
/// can block for a moment). On Windows it goes out as `Aflos.Aflos`, which the
/// installer registers with Aflos's name and icon (else it'd show as PowerShell).
fn notify(title: String, body: String) {
    // The tests drive the app with real messages; none reach the desktop.
    if cfg!(test) {
        return;
    }
    std::thread::spawn(move || {
        let mut n = notify_rust::Notification::new();
        n.appname("Aflos").summary(&title).body(&body);
        #[cfg(windows)]
        n.app_id("Aflos.Aflos");
        if let Err(err) = n.show() {
            tracing::warn!("notification failed: {err}");
        }
    });
}



/// `mesh-node` next to Aflos's own binary, if it was installed with it.
fn mesh_node() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.with_file_name(if cfg!(windows) { "mesh-node.exe" } else { "mesh-node" });
    exe.is_file().then_some(exe)
}

/// Streams `mesh-node`'s events (restarting it by itself).
fn mesh_events(exe: &PathBuf) -> impl iced::futures::Stream<Item = Message> + use<> {
    let exe = exe.clone();
    iced::stream::channel(64, async move |mut output: iced::futures::channel::mpsc::Sender<Message>| {
        use iced::futures::SinkExt;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(mesh::run(exe, mesh_ui::node_args, data_dir().join("node"), tx));
        while let Some(event) = rx.recv().await {
            if output.send(Message::Mesh(event)).await.is_err() {
                break;
            }
        }
    })
}


fn shortcut(key: keyboard::Key, modifiers: keyboard::Modifiers) -> Option<Message> {
    match key.as_ref() {
        keyboard::Key::Named(keyboard::key::Named::Escape) => Some(Message::Escape),
        keyboard::Key::Character("k") if modifiers.control() => Some(Message::OpenJump),
        keyboard::Key::Character("v") if modifiers.control() => Some(Message::PasteImage),
        keyboard::Key::Character(c) if modifiers.alt() => match c.parse::<usize>() {
            Ok(n @ 1..=9) => Some(Message::SpaceKey(n)),
            _ => None,
        },
        _ => None,
    }
}

/// Rooms and spaces whose name contains the jump query, most recent first.
/// One Ctrl+K result: how it shows and what picking it does.
struct JumpHit {
    icon: ui::Icon,
    label: String,
    tag: &'static str,
    go: Message,
}

/// Rooms, spaces, WhatsApp chats and groups, Discord DMs and servers whose
/// name has the query in it; names starting with it first.
fn jump_matches(session: &Session, state: &App) -> Vec<JumpHit> {
    let query = match &session.overlay {
        Some(Overlay::Jump(query)) => query.to_lowercase(),
        _ => String::new(),
    };
    let mut hits: Vec<JumpHit> = session
        .rooms
        .iter()
        .map(|room| JumpHit {
            icon: if room.is_space { ui::Icon::Users } else if room.is_direct { ui::Icon::At } else { ui::Icon::Hash },
            label: room.name.clone(),
            tag: room.network.tag(),
            go: Message::JumpTo(room.id.clone()),
        })
        .collect();
    for (_, live, network) in state.integrations.ready() {
        hits.extend(
            live.chats
                .sections
                .iter()
                .flat_map(|s| &s.chats)
                .filter(|c| !c.locked)
                .map(|c| {
                    let dm = c.kind == aflos_integration::ChatKind::Direct;
                    JumpHit {
                        icon: if dm { ui::Icon::At } else { ui::Icon::Hash },
                        label: c.name.clone(),
                        tag: network.tag(),
                        go: Message::WebChatSelected(WebChat {
                            network,
                            id: c.id.clone(),
                            name: c.name.clone(),
                            dm,
                        }),
                    }
                }),
        );
    }
    // Integrations' sections (a server, its groups), to open their pane.
    for (_, live, network) in state.integrations.ready() {
        hits.extend(
            live.chats
                .sections
                .iter()
                .filter(|s| !s.home)
                .map(|s| JumpHit {
                    icon: ui::Icon::Users,
                    label: s.name.clone(),
                    tag: network.tag(),
                    go: Message::IntegrationSection(network, s.id.clone()),
                }),
        );
    }
    hits.retain(|h| h.label.to_lowercase().contains(&query));
    hits.sort_by_key(|h| !h.label.to_lowercase().starts_with(&query));
    hits.truncate(JUMP_RESULTS);
    hits
}

fn view(state: &App, _: iced::window::Id) -> Element<'_, Message> {
    motion::set_clock(state.motion, state.now);
    let content = match &state.screen {
        _ if !mesh_ui::open(state) => mesh_ui::view(state),
        Screen::Booting => center_text("Starting…"),
        Screen::LoggedIn(session) => session_view(session, state),
    };

    // The background image, then the animation, sit behind every screen.
    let mut layers = stack![];
    if let Some((_, image)) = &state.background {
        // Dimmed into the window background, so text over translucent panes stays readable.
        layers = layers.push(iced::widget::image(image.clone()).content_fit(iced::ContentFit::Cover).opacity(0.55_f32).width(Length::Fill).height(Length::Fill));
    }
    if state.extras.digital_rain {
        layers = layers.push(rain::background(&state.palette, state.rain_time, state.extras.animation));
    }
    layers = layers.push(content);
    // An integration's trouble (spec T8 to T10): asked before it runs, and
    // reachable from the sign-in screen.
    if !mesh_ui::open(state) {
        layers = layers.push(integrations::page::rescue(state));
    } else if let Some(id) = &state.integrations.crashed {
        // These replace any session dialog: one scrim at a time.
        layers = layers.push(integrations::page::crash_dialog(state, id));
    } else if state.integrations.safe {
        layers = layers.push(integrations::page::safe_notice(state));
    } else if state.integrations.moved {
        layers = layers.push(integrations::page::moved_notice(state));
    }
    if state.drop_hover {
        layers = layers.push(drop_overlay(state));
    }
    // Over everything, so they're seen in Settings, on Home, in a call and over dialogs.
    if let Screen::LoggedIn(session) = &state.screen
        && !session.toasts.is_empty()
    {
        layers = layers.push(toasts_view(&session.toasts, &state.palette, &state.layout));
    }
    layers.into()
}

/// Whether an integration's crash, safe-mode or moved notice is up: it
/// takes the place of any session dialog.
fn root_dialog(state: &App) -> bool {
    let i = &state.integrations;
    mesh_ui::open(state) && (i.crashed.is_some() || i.safe || i.moved)
}

/// What files dragged over the window would do: "Drop to send to <chat>",
/// or why they can't go.
fn drop_overlay(state: &App) -> Element<'_, Message> {
    let l = &state.layout;
    let p = &state.palette;
    let (line, ok) = match &state.screen {
        Screen::LoggedIn(session) => match drop_target(session) {
            DropTarget::Chat(name) => (format!("Drop to send to {name}"), true),
            DropTarget::NoFiles(network) => (format!("{network} chats can't take files in Aflos yet"), false),
            DropTarget::Nowhere => ("Open a chat to send files to it".to_string(), false),
        },
        Screen::Booting => ("Open Aflos first".to_string(), false),
    };
    let (dim, edge) = (theme::alpha(p.background(), ui::SCRIM), if ok { p.accent() } else { p.warning() });
    container(
        container(ui::sans(line, 20.0, Weight::Semibold, if ok { p.text_bright() } else { p.warning() }))
            .padding([24, 32])
            .style({
                let radius = l.control_radius();
                move |_| container::Style {
                    border: iced::border::rounded(radius).color(edge).width(2),
                    ..container::Style::default()
                }
            }),
    )
    .center(Length::Fill)
    .style(move |_| container::Style { background: Some(dim.into()), ..container::Style::default() })
    .into()
}

fn center_text(label: &str) -> Element<'_, Message> {
    container(text(label.to_string()))
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
}

fn session_view<'a>(session: &'a Session, state: &'a App) -> Element<'a, Message> {
    let (p, l, x) = (&state.palette, &state.layout, &state.extras);
    // `responsive` gives us the window size, so side panes can drop out on
    // narrow windows and leave the chat usable.
    responsive(move |size| {
        let wide = size.width > theme::WIDE;
        let swap = motion::progress(&session.settings_anim, &state.motion.windows_in, state.now);
        let panes: Element<'_, Message> = if session.show_settings {
            // Swaps in rising 12 px out of the background.
            motion::shift(settings_shell(session, state, size.width), 1.0, iced::Vector::new(0.0, (1.0 - swap) * SWAP_RISE), swap, p.background(), 0.0)
        } else {
            let rail = rail_view(session, state, p, l, x.show_network_tags);
            // After a space switch the channel and chat contents slide in from the side travelled to.
            let t = motion::progress(&session.space_anim, &state.motion.workspaces, state.now);
            let slide = |content: Element<'a, Message>| {
                motion::shift(content, 1.0, iced::Vector::new(session.space_dir * (1.0 - t) * SPACE_SLIDE, 0.0), t, p.surface(), 0.0)
            };
            let mut panes = row![
                tile(session, state, Pane::Rail, rail, theme::RAIL_W + 2.0 * l.border_size),
                tile(session, state, Pane::Channels, slide(channel_pane(session, state, p, l)), theme::CHANNELS_W),
                tile(session, state, Pane::Chat, slide(chat_pane(session, state)), 0.0),
            ]
            .spacing(l.gaps_out)
            .height(Length::Fill);
            // A side pane grows to its width as it opens (the pane clips).
            let grow = motion::progress(&session.side_anim, &state.motion.windows_in, state.now);
            if let Some(pins) = session.pins.as_ref().filter(|_| wide) {
                panes = panes.push(tile(session, state, Pane::Members, integrations::panes::pins(pins, p, l), theme::SIDE_W * grow));
            } else if let Some(search) = session.search.as_ref().filter(|_| wide) {
                panes = panes.push(tile(session, state, Pane::Members, integrations::panes::search(search, p, l), theme::SIDE_W * grow));
            } else if let Some(threads) = session.threads.as_ref().filter(|_| wide) {
                panes = panes.push(tile(session, state, Pane::Members, integrations::panes::threads(threads, session, p, l), theme::SIDE_W * grow));
            } else if session.show_members && session.selected_room.is_some() && wide {
                let members = member_pane(session, p, x.show_network_tags);
                panes = panes.push(tile(session, state, Pane::Members, members, theme::MEMBERS_W * grow));
            } else if let Some(members) = session
                .active_section
                .as_ref()
                .filter(|_| session.show_members && wide)
                .and_then(|(n, s)| integrations::panes::members(session, state, *n, s, p, l))
            {
                panes = panes.push(tile(session, state, Pane::Members, members, theme::MEMBERS_W * grow));
            }
            panes.into()
        };
        let mesh_space = (state.mesh.spaces.iter())
            .find(|s| Some(s.id.as_str()) == session.active_mesh_space.as_deref());
        let section = session.active_section.as_ref().and_then(|(n, id)| {
            let (_, live) = state.integrations.by_network(*n)?;
            live.chats
                .sections
                .iter()
                .find(|s| s.id == *id)
                .map(|s| s.name.as_str())
        });
        let guild = if let Some(name) = section {
            Some(name)
        } else {
            mesh_space.map(|space| space.name.as_str())
        };
        let shell = column![top_bar(session, guild, integrations::links(state), p, l, x.translucent_panes), panes]
            .spacing(l.gaps_out)
            .padding(l.gaps_out);
        let pop = &state.motion.windows_in;
        let t = motion::progress(&session.overlay_anim, pop, state.now);
        let overlay: Option<Element<'a, Message>> = ui::popping(t, pop.popin, || session.overlay.as_ref().filter(|_| !root_dialog(state)).map(|overlay| match overlay {
            Overlay::Card(network, who) => people::card(state, session, *network, who, p, l),
            Overlay::PersonMenu(who) => people::view(state, who, p, l),
            Overlay::Lightbox(shown, full) => lightbox_view(session, shown, full.as_deref(), p, l),
            Overlay::AddFriend(dialog) => add_friend_view(session, dialog, p, l),
            Overlay::JoinServer(dialog) => join_server_view(dialog, true, p, l),
            Overlay::Create => create_view(session, state, p, l),
            Overlay::Form(form) => form_view(form, p, l),
            Overlay::Jump(_) => jump_palette(session, state, p, l),
            Overlay::NewChat(picker) => new_chat_picker(picker, p, l),
            Overlay::Forward(_, query) => forward_picker(query, forward_targets(session, state), p, l),
        }));
        let mut layers = stack![shell];
        if let Some(o) = overlay {
            layers = layers.push(o);
        }
        layers.into()
    })
    .into()
}

/// The toasts, stacked in the window's bottom-right corner. Not opaque:
/// only a toast itself takes a click, which takes it down.
fn toasts_view<'a>(toasts: &std::collections::VecDeque<Toast>, p: &theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let mut list = column![].spacing(l.gap()).align_x(iced::Alignment::End);
    for toast in toasts {
        let (kind, icon) = match toast.kind {
            ToastKind::Info => (p.accent(), ui::Icon::Info),
            ToastKind::Ok => (p.success(), ui::Icon::Check),
            ToastKind::Warn => (p.warning(), ui::Icon::Alert),
            ToastKind::Error => (p.danger(), ui::Icon::Close),
        };
        let (fill, edge, radius) = (p.panel_dim(), p.border_ctrl(), l.control_radius());
        let chip = container(
            row![
                ui::swatch(kind, 3.0, 18.0, 1.5),
                ui::icon(icon, ui::ICON_SM, kind),
                ui::sans(toast.text.clone(), ui::T_MD, Weight::Normal, p.text_bright()),
            ]
            .spacing(l.gap())
            .align_y(iced::Alignment::Center),
        )
        .padding([8, 12])
        .max_width(ui::TIP_W * 1.5)
        .style(move |_| container::Style {
            background: Some(fill.into()),
            border: iced::border::rounded(radius).color(edge).width(ui::HAIRLINE),
            ..container::Style::default()
        });
        // Rises 8 px and fades in.
        let (m, now) = motion::clock();
        let t = motion::since(toast.at, &m.fade, now);
        let chip = motion::shift(chip, 1.0, iced::Vector::new(0.0, (1.0 - t) * ENTER_RISE), t, p.background(), l.control_radius());
        list = list.push(mouse_area(chip).on_press(Message::DismissToast(toast.id)));
    }
    container(list)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_right(Length::Fill)
        .align_bottom(Length::Fill)
        .padding(l.gaps_out)
        .into()
}

/// The Ctrl+K palette: type to filter rooms and spaces, Enter or click to jump.
fn jump_palette<'a>(session: &'a Session, state: &'a App, p: &theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let query = match &session.overlay {
        Some(Overlay::Jump(query)) => query.as_str(),
        _ => "",
    };
    let mut list = column![
        text_input("search people, chats, groups, servers…", query).style(ui::input_style(p, l))
            .id(iced::widget::Id::new(JUMP_INPUT))
            .on_input(Message::JumpInput)
            .on_submit(Message::JumpSubmit)
            .padding(10)
            .size(14),
    ]
    .spacing(2);
    let matches = jump_matches(session, state);
    let empty = matches.is_empty();
    for (i, hit) in matches.into_iter().enumerate() {
        let mut line = row![
            ui::icon(hit.icon, ui::ICON_SM, p.text_muted()),
            ui::sans(hit.label, 14.0, Weight::Normal, p.text_bright()).width(Length::Fill),
            ui::mono(hit.tag, 10.0, p.text_muted()),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        if i == 0 {
            line = line.push(ui::mono("Enter", 11.0, p.text_muted()));
        }
        list = list.push(ui::row_button(line, Message::JumpPick(Box::new(hit.go)), i == 0, p, l));
    }
    if empty {
        list = list.push(container(ui::mono("no match", 12.0, p.text_muted())).padding(8));
    }
    ui::modal(list, theme::MODAL_MD, ui::Place::Top, Some(Message::Escape), true, p, l)
}

/// An image full screen: the bigger copy once it's in, the chat's meanwhile.
/// Click anywhere or press Esc to close.
fn lightbox_view<'a>(session: &'a Session, shown: &str, full: Option<&str>, p: &theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let big = full.and_then(|key| drawn_image(session, key));
    let still_loading = full.is_some() && big.is_none();
    let avatar = || session.avatars.get(shown)?.as_ref().map(|h| iced::widget::image(h.clone()));
    let picture: Element<'a, Message> = match big.or_else(|| drawn_image(session, shown)).or_else(avatar) {
        Some(image) => image
            .width(Length::Fill)
            .height(Length::Fill)
            .content_fit(iced::ContentFit::Contain)
            .into(),
        None => ui::mono("loading…", 12.0, p.text_muted()).into(),
    };
    let hint = if still_loading { "loading full size… · esc to close" } else { "esc to close" };
    let content = column![picture, ui::mono(hint, 11.0, p.text_muted())].spacing(8).align_x(iced::Alignment::Center);
    ui::modal(content, f32::INFINITY, ui::Place::Full, Some(Message::CloseLightbox), true, p, l)
}

/// Whether the new-chat input is a phone number rather than a name.
fn looks_like_number(query: &str) -> bool {
    let digits = query.chars().filter(char::is_ascii_digit).count();
    digits >= 7 && query.trim().chars().all(|c| c.is_ascii_digit() || " +-()".contains(c))
}

/// Start a WhatsApp chat: search your contacts by name or number, or type a
/// phone number to message someone who isn't one.
fn new_chat_picker<'a>(picker: &'a NewChat, p: &theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let number = looks_like_number(&picker.query).then(|| picker.query.trim().to_string());
    let first = number.clone().or_else(|| picker.contacts.first().map(|c| c.id.clone()));
    let mut list = column![
        text_input(
            &format!(
                "new {} chat: a name or a number…",
                picker.network.spec().name
            ),
            &picker.query,
        ).style(ui::input_style(p, l))
            .id(iced::widget::Id::new(NEW_CHAT_INPUT))
            .on_input(Message::NewChatQuery)
            .on_submit_maybe(first.filter(|_| !picker.busy).map(Message::NewChatStart))
            .padding(10)
            .size(14),
    ]
    .spacing(2);
    if picker.busy {
        list = list.push(container(ui::mono("opening…", 12.0, p.text_muted())).padding(8));
    }
    if let Some(error) = &picker.error {
        list = list.push(container(ui::mono(error, 12.0, p.danger())).padding(8));
    }
    let mut first_row = true;
    if let Some(number) = number {
        let line = row![
            ui::icon(ui::Icon::Plus, ui::ICON_SM, p.text_muted()),
            ui::sans(
                format!("Message {number} on {}", picker.network.spec().name),
                14.0,
                Weight::Normal,
                p.text_bright()
            )
            .width(Length::Fill),
            ui::mono("Enter", 11.0, p.text_muted()),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        list = list.push(ui::row_button(line, Message::NewChatStart(number), true, p, l));
        first_row = false;
    }
    for contact in &picker.contacts {
        let mut line = row![
            ui::icon(ui::Icon::At, ui::ICON_SM, p.text_muted()),
            ui::sans(&contact.name, 14.0, Weight::Normal, p.text_bright()).width(Length::Fill),
            ui::mono(&contact.detail, 11.0, p.text_muted()),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        if first_row {
            line = line.push(ui::mono("Enter", 11.0, p.text_muted()));
        }
        list = list.push(ui::row_button(line, Message::NewChatStart(contact.id.clone()), first_row, p, l));
        first_row = false;
    }
    if picker.query.trim().is_empty() {
        list = list.push(container(ui::mono("type a contact's name, or a number like 082 123 4567", 12.0, p.text_muted())).padding(8));
    } else if first_row && !picker.busy && picker.error.is_none() {
        list = list.push(container(ui::mono("no contact by that name", 12.0, p.text_muted())).padding(8));
    }
    ui::modal(list, theme::MODAL_MD, ui::Place::Top, Some(Message::Escape), true, p, l)
}

/// Pick a WhatsApp chat to forward a message to; type to filter.
fn forward_picker<'a>(
    query: &'a str,
    targets: Vec<ForwardTarget<'a>>,
    p: &theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let needle = query.to_lowercase();
    let matches: Vec<ForwardTarget<'a>> = targets
        .into_iter()
        .filter(|c| c.name.to_lowercase().contains(&needle))
        .take(12)
        .collect();
    let mut list = column![
        text_input("forward to…", query).style(ui::input_style(p, l))
            .id(iced::widget::Id::new(FORWARD_INPUT))
            .on_input(Message::ForwardQuery)
            .on_submit_maybe(matches.first().map(|c| Message::ForwardTo(c.id.to_owned())))
            .padding(10)
            .size(14),
    ]
    .spacing(2);
    for (i, chat) in matches.iter().enumerate() {
        let mut line = row![
            ui::icon(if chat.group { ui::Icon::Hash } else { ui::Icon::At }, ui::ICON_SM, p.text_muted()),
            ui::sans(chat.name, 14.0, Weight::Normal, p.text_bright()).width(Length::Fill),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        if i == 0 {
            line = line.push(ui::mono("Enter", 11.0, p.text_muted()));
        }
        list = list.push(ui::row_button(line, Message::ForwardTo(chat.id.to_owned()), i == 0, p, l));
    }
    if matches.is_empty() {
        list = list.push(container(ui::mono("no match", 12.0, p.text_muted())).padding(8));
    }
    ui::modal(list, theme::MODAL_MD, ui::Place::Top, Some(Message::Escape), true, p, l)
}

fn net_color(network: Network, p: &theme::Palette) -> iced::Color {
    p.network(network.spec())
}

/// Your homeserver's name, e.g. `strange.lab`.
fn my_server(session: &Session) -> String {
    session
        .my_profile
        .as_ref()
        .map(|me| me.user_id.server_name().to_string())
        .unwrap_or_default()
}

fn is_invite(session: &Session, room_id: &OwnedRoomId) -> bool {
    session.rooms.iter().any(|r| &r.id == room_id && r.is_invite)
}

/// "You're invited": accept or decline, in place of a room's content.
fn invite_card<'a>(room: &RoomSummary, p: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let (fill, edge) = (p.panel_dim(), p.accent());
    let what = if room.is_space { "space" } else if room.is_direct { "DM" } else { "room" };
    container(
        column![
            ui::sans(format!("You're invited to {}", room.name), ui::T_LG, Weight::Semibold, p.text_bright()),
            text(format!("Accept to join this {what} and read it, or decline to drop the invite."))
                .size(ui::T_UI)
                .color(p.text_muted()),
            row![
                ui::primary_button(
                    ui::sans("Accept", ui::T_UI, Weight::Semibold, p.accent_text()),
                    Some(Message::PendingAccept(room.id.clone())),
                    p,
                    l,
                ),
                button(text("Decline").size(ui::T_UI))
                    .on_press(Message::PendingIgnore(room.id.clone()))
                    .padding([6, 12])
                    .style(flat_button_style(p, l)),
            ]
            .spacing(8),
        ]
        .spacing(8),
    )
    .padding([12, 14])
    .width(Length::Fill)
    .style({
        let radius = l.rounding;
        move |_| container::Style {
            border: iced::border::rounded(radius).color(edge).width(1),
            background: Some(fill.into()),
            ..container::Style::default()
        }
    })
    .into()
}

fn active_group(session: &Session) -> Option<&SpaceGroup> {
    session
        .groups
        .iter()
        .find(|g| g.id() == session.active_space.as_ref())
}

/// Two-letter tile label: initials of the first two words, or the first two letters.
fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let letters: String = if words.len() >= 2 {
        words.iter().filter_map(|w| w.chars().find(|c| c.is_alphanumeric())).take(2).collect()
    } else {
        name.chars().filter(|c| c.is_alphanumeric()).take(2).collect()
    };
    letters.to_uppercase()
}

/// How far a live message and a toast rise as they come in.
/// A pause this long splits one author's messages into two groups.
const GROUP_GAP_MS: u64 = 5 * 60 * 1000;
const ENTER_RISE: f32 = 8.0;

/// How far the chat panes slide on a space switch, and settings rise as they swap in.
const SPACE_SLIDE: f32 = 24.0;
const SWAP_RISE: f32 = 12.0;

/// One focusable pane of the tiled shell; `width` 0 fills the rest.
fn tile<'a>(session: &Session, state: &App, pane: Pane, content: Element<'a, Message>, width: f32) -> Element<'a, Message> {
    let (p, l) = (&state.palette, &state.layout);
    let width = if width > 0.0 { Length::Fixed(width) } else { Length::Fill };
    let focused = session.focused == pane;
    let focus = motion::progress(&session.focus_anim[pane as usize], &state.motion.border, state.now);
    // Any press inside focuses it, on a button or list too.
    ui::on_any_press(
        ui::pane(content, focus, p, l, state.extras.translucent_panes)
            .width(width)
            .height(Length::Fill),
        (!focused).then_some(Message::FocusPane(pane)),
    )
}

fn selected_room(session: &Session) -> Option<&RoomSummary> {
    session
        .selected_room
        .as_ref()
        .and_then(|id| session.rooms.iter().find(|r| &r.id == id))
}

/// How a room is named in headers: `#name` for rooms, plain for DMs.
fn room_label(room: &RoomSummary) -> String {
    if room.is_direct {
        room.name.clone()
    } else {
        format!("#{}", room.name)
    }
}

fn top_bar<'a>(
    session: &'a Session,
    guild: Option<&str>,
    integrations: Vec<(Network, accounts::Link)>,
    p: &theme::Palette,
    l: &theme::Layout,
    translucent: bool,
) -> Element<'a, Message> {
    let wordmark = row![
        ui::logo(false, 18.0),
        ui::mono_bold("aflos", 14.0, p.text_bright()),
    ]
    .spacing(6)
    .align_y(iced::Alignment::Center);

    let mut crumb = row![].spacing(6).align_y(iced::Alignment::Center);
    if let Some(index) = session.groups.iter().position(|g| g.id() == session.active_space.as_ref())
        && index > 0
    {
        crumb = crumb.push(ui::chip(index.to_string(), p, l));
    }
    crumb = crumb.push(ui::mono(
        guild.unwrap_or_else(|| active_group(session).map_or("Home", |g| g.name())).to_lowercase(),
        12.0,
        p.text_muted(),
    ));
    if let Some(room) = selected_room(session) {
        crumb = crumb
            .push(ui::mono("/", 12.0, p.text_muted()))
            .push(ui::mono(room_label(room), 12.0, p.text_bright()));
    } else if let Some(chat) = &session.web_chat {
        crumb = crumb
            .push(ui::mono("/", 12.0, p.text_muted()))
            .push(ui::mono(chat.name.as_str(), 12.0, p.text_bright()));
    }

    // Compact per-platform status dots: green = fully connected, yellow =
    // partly (or waiting to be linked), red = off. Clicking opens that
    // network on the Accounts page, which starts linking it if it's down.
    let mut chips = row![].spacing(6).align_y(iced::Alignment::Center);
    // Matrix: logged in or not.
    let mx = if session.my_profile.is_some() { Health::On } else { Health::Off };
    chips = chips.push(connection_chip(Network::Matrix, mx, p));
    let health = |link: &accounts::Link| match link {
        accounts::Link::Linked { .. } => Health::On,
        accounts::Link::SignedOut | accounts::Link::Connecting => Health::Partial,
        accounts::Link::Offline => Health::Off,
    };
    for (network, link) in &integrations {
        chips = chips.push(connection_chip(*network, health(link), p));
    }

    let (fill, edge, hover, radius) = (p.background(), p.border_ctrl(), p.hover(), l.control_radius());
    let search = button(
        row![
            ui::icon(ui::Icon::Search, 14.0, p.text_muted()),
            ui::mono("search people, chats, groups, servers", 12.0, p.text_muted()).width(Length::Fill),
            ui::outline_chip(ui::mono("Ctrl K", 11.0, p.text_muted()), p, l),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center),
    )
    .on_press(Message::OpenJump)
    .padding([4, 10])
    .width(Length::Fill)
    .style(move |_, status| button::Style {
        background: Some(if status == button::Status::Hovered { hover } else { fill }.into()),
        border: iced::border::rounded(radius).color(edge).width(1),
        ..button::Style::default()
    });

    ui::pane(
        row![
            wordmark,
            crumb,
            container(container(search).max_width(460)).width(Length::Fill).center_x(Length::Fill),
            chips,
            ui::primary_button(
                row![
                    ui::icon(ui::Icon::UserPlus, 15.0, p.accent_text()),
                    ui::sans("add friend", ui::T_UI, Weight::Semibold, p.accent_text()),
                ]
                .spacing(6)
                .align_y(iced::Alignment::Center),
                Some(Message::OpenAddFriend),
                p,
                l,
            ),
        ]
            .spacing(12)
            .align_y(iced::Alignment::Center)
            .padding([6, 10]),
        0.0,
        p,
        l,
        translucent,
    )
    .width(Length::Fill)
    .into()
}

/// `● mx strange.lab`: a status dot, the network tag and a name.
/// A platform's connection health, shown as a dot colour.
#[derive(Clone, Copy)]
enum Health {
    On,
    Partial,
    Off,
}

/// A network's logo.
fn net_icon(network: Network) -> ui::Icon {
    match network {
        Network::Discord => ui::Icon::Discord,
        Network::Matrix => ui::Icon::Matrix,
        Network::Mesh => ui::Icon::At,
        // Its own logo is an SVG it sent (`integrations::logo`); this is the stand-in.
        Network::Integration(_) => ui::Icon::Hash,
    }
}

/// A compact, clickable platform status: a dot (green/yellow/red) and its tag.
fn connection_chip<'a>(
    network: Network,
    health: Health,
    p: &theme::Palette,
) -> Element<'a, Message> {
    let dot = match health {
        Health::On => p.success(),
        Health::Partial => p.warning(),
        Health::Off => p.danger(),
    };
    let (fill, edge, hover) = (p.panel_dim(), p.border_ctrl(), p.surface_alt());
    let radius = ui::PILL;
    button(
        row![
            ui::swatch(dot, 7.0, 7.0, 3.5),
            ui::icon(net_icon(network), 14.0, net_color(network, p)),
            ui::mono_bold(network.tag(), 12.0, net_color(network, p))
        ]
            .spacing(6)
            .align_y(iced::Alignment::Center),
    )
    .on_press(Message::AccountsOpen(network.spec().id))
    .padding([5, 10])
    .style(move |_, status| button::Style {
        background: Some(if matches!(status, button::Status::Hovered | button::Status::Pressed) { hover } else { fill }.into()),
        border: iced::border::rounded(radius).color(edge).width(1),
        ..button::Style::default()
    })
    .into()
}

/// The space rail: Home, then (later) one tile per space, then "+".
/// The rail: Home, then a Discord folder (the hidden client's servers) and a
/// Matrix folder (spaces), each expanding in place like Discord's folders.
fn rail_view<'a>(
    session: &'a Session,
    state: &'a App,
    p: &theme::Palette,
    l: &theme::Layout,
    tags: bool,
) -> Element<'a, Message> {
    // Home holds the DMs, so its badge counts their unread messages (muted chats left out).
    let home_unread: u64 = session.rooms.iter().filter(|r| r.is_direct).map(|r| r.unread_notifications).sum::<u64>()
        + integrations::home_unread(state);
    let home = rail_badge(
        rail_tile(
            ui::icon(ui::Icon::Home, 20.0, p.text_bright()),
            session.active_space.is_none()
                && session.active_mesh_space.is_none()
                && session.active_section.is_none(),
            Some(Message::SpaceSelected(None)),
            p,
            l,
        ),
        home_unread,
        p,
    );
    // Discord spaces bridged into Matrix (never the bridge's own empty ones).
    let (mut dc, mut mx, mut dc_count, mut mx_count) = (Vec::new(), Vec::new(), 0, 0);
    for (index, group) in session.groups.iter().enumerate().skip(1) {
        if group.network() == Network::Discord {
            if !group.rooms.is_empty() {
                dc.push(space_tile(session, index, group, p, l, tags));
                dc_count += group.mentions();
            }
        } else {
            mx.push(space_tile(session, index, group, p, l, tags));
            mx_count += group.mentions();
        }
    }
    let mut folders = column![].spacing(8).align_x(iced::Alignment::Center);
    let ms = mesh_spaces::rail_tiles(session, &state.mesh, p, l);
    let ms_count = state.mesh.spaces.iter().map(|s| s.mentions()).sum();
    // A closed folder still shows its count (its tiles' badges summed), so a
    // mention is never hidden.
    for (network, tiles, count) in [
        (Network::Mesh, ms, ms_count),
        (Network::Discord, dc, dc_count),
        (Network::Matrix, mx, mx_count),
    ] {
        if !tiles.is_empty() {
            let open = session.folders_open[folder_index(network)];
            let icon = ui::icon(net_icon(network), 22.0, net_color(network, p));
            let folder = rail_folder(network, icon, open, tiles, p, l);
            folders = folders.push(if open {
                folder
            } else {
                rail_badge(folder, count, p)
            });
        }
    }
    // Each integration's folder: its logo in its colour, a dot for how it's
    // doing, and its sections' tiles.
    for (_, live, network) in state.integrations.ready() {
        let active = session
            .active_section
            .as_ref()
            .map(|(n, s)| (*n, s.as_str()));
        let tiles = integrations::rail_tiles(session, active, live, network, p, l);
        let open = !session.folders_closed.contains(&network);
        let icon = integrations::logo(live, 22.0, net_color(network, p));
        let folder = rail_folder(network, icon, open, tiles, p, l);
        folders = folders.push(if open {
            folder
        } else {
            rail_badge(folder, integrations::unread(live), p)
        });
    }
    let add = ui::tip(
        rail_tile(
            ui::icon(ui::Icon::Plus, 18.0, p.text_muted()),
            false,
            Some(Message::OpenCreate),
            p,
            l,
        ),
        "Create or join: a Space, a chat, a server",
        iced::widget::tooltip::Position::Right,
        p,
        l,
    );
    scrollable(
        column![home, ui::swatch(p.border(), 28.0, 2.0, 1.0), folders, add]
            .spacing(8)
            .padding([10, 0])
            .width(Length::Fill)
            .align_x(iced::Alignment::Center),
    )
    .height(Length::Fill)
    .into()
}

/// Overlays a `danger` count badge on a rail tile's bottom-right (nothing if 0).
fn rail_badge<'a>(tile: Element<'a, Message>, count: u64, p: &theme::Palette) -> Element<'a, Message> {
    if count == 0 {
        return tile;
    }
    let (fill, ring) = (p.danger(), p.surface());
    let badge = container(ui::mono_bold(count.to_string(), 10.0, p.background()))
        .padding([1, 5])
        .style(move |_| container::Style {
            background: Some(fill.into()),
            border: iced::border::rounded(9).color(ring).width(2),
            ..container::Style::default()
        });
    stack![
        tile,
        container(badge).width(Length::Fill).height(Length::Fill).align_x(iced::Alignment::End).align_y(iced::Alignment::End),
    ]
    .into()
}

/// Each built-in rail folder's place in `folders_open` (integrations'
/// are in `folders_closed`).
fn folder_index(network: Network) -> usize {
    match network {
        Network::Discord | Network::Integration(_) => 0,
        Network::Matrix => 1,
        Network::Mesh => 3,
    }
}

/// A network's folder: its logo and ▾/▸ toggle it; open, its tiles follow on
/// a tinted strip.
fn rail_folder<'a>(
    network: Network,
    icon: Element<'a, Message>,
    open: bool,
    tiles: Vec<Element<'a, Message>>,
    p: &theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let head = column![
        rail_tile(icon, false, Some(Message::ToggleFolder(network)), p, l),
        row![ui::mono(network.tag(), ui::T_XS, p.text_muted()), ui::icon(ui::chevron(open), ui::T_XS, p.text_muted())].align_y(iced::Alignment::Center),
    ]
    .spacing(2)
    .align_x(iced::Alignment::Center);
    if !open {
        return head.into();
    }
    let strip = theme::mix(p.surface(), p.surface_alt(), 0.5);
    let radius = l.rounding + 4.0;
    container(column![head].extend(tiles).spacing(8).align_x(iced::Alignment::Center))
        .padding([6, 4])
        .style(move |_| container::Style {
            background: Some(strip.into()),
            border: iced::border::rounded(radius),
            ..container::Style::default()
        })
        .into()
}

/// A space's rail tile: its picture (or network logo), mention badge, and
/// `Alt+n` key.
fn space_tile<'a>(
    session: &'a Session,
    index: usize,
    group: &'a SpaceGroup,
    p: &theme::Palette,
    l: &theme::Layout,
    tags: bool,
) -> Element<'a, Message> {
    let active = group.id() == session.active_space.as_ref();
    let fg = if active { p.text_bright() } else { p.text() };
    // The space's own picture (a Discord server icon, say), else its network's logo.
    let face: Element<'_, Message> =
        match picture(session, group.space.as_ref().and_then(|s| s.avatar.as_ref())) {
            Some(handle) => iced::widget::image(handle.clone())
                .width(40)
                .height(40)
                .border_radius((l.rounding - 2.0).max(0.0))
                .content_fit(iced::ContentFit::Cover)
                .into(),
            None => match group.network() {
                Network::Discord => ui::icon(ui::Icon::Discord, 22.0, if active { net_color(Network::Discord, p) } else { fg }),
                _ => ui::icon(ui::Icon::Matrix, 22.0, if active { net_color(Network::Matrix, p) } else { fg }),
            },
        };
    let tile: Element<'_, Message> = rail_tile(
        face,
        active,
        Some(Message::SpaceSelected(group.id().cloned())),
        p,
        l,
    );
    let tile = rail_badge(tile, group.mentions(), p);
    let tag = group.network().tag();
    let key = match (index <= 9, tags) {
        (true, true) => format!("{index}·{tag}"),
        (true, false) => index.to_string(),
        (false, true) => tag.to_string(),
        (false, false) => String::new(),
    };
    ui::tip_key(
        column![
            tile,
            ui::mono(key, 10.0, if active { p.text_bright() } else { p.text_muted() }),
        ]
        .spacing(2)
        .align_x(iced::Alignment::Center),
        group.name().to_string(),
        if index <= 9 { format!("Alt+{index}") } else { String::new() },
        iced::widget::tooltip::Position::Right,
        p,
        l,
    )
}

/// A 44×44 rail tile; the active one gets a `surface_alt` fill and an accent ring.
fn rail_tile<'a>(
    content: Element<'a, Message>,
    active: bool,
    msg: Option<Message>,
    p: &theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let fill = if active {
        p.surface_alt()
    } else {
        theme::mix(p.surface(), p.surface_alt(), 0.4)
    };
    let (ring, hover_ring, pressed) = (if active { p.accent() } else { p.border_ctrl() }, p.text_muted(), p.surface_alt());
    let radius = l.rounding;
    button(
        container(content)
            .center_x(Length::Fill)
            .center_y(Length::Fill),
    )
    .on_press_maybe(msg)
    .width(44)
    .height(44)
    .padding(0)
    .style(move |_, status| button::Style {
        background: Some(if status == button::Status::Pressed { pressed } else { fill }.into()),
        border: iced::border::rounded(radius)
            .color(if !active && status == button::Status::Hovered { hover_ring } else { ring })
            .width(if active { 2 } else { 1 }),
        ..button::Style::default()
    })
    .into()
}

fn channel_pane<'a>(
    session: &'a Session,
    state: &'a App,
    p: &'a theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    if let Some((network, section)) = &session.active_section {
        return integrations::panes::section_pane(session, state, *network, section, p, l);
    }
    if session.active_mesh_space.is_some() {
        return mesh_spaces::pane(
            session,
            &state.mesh,
            user_panel(session, integrations::calls::in_voice(state), None, p, l),
            state.extras.show_network_tags,
            p,
            l,
        );
    }
    let group = active_group(session);
    let mut title = row![
        ui::sans(group.map_or("Home", |g| g.name()), ui::T_LG, Weight::Semibold, p.text_bright())
            .width(Length::Fill),
    ]
    .align_y(iced::Alignment::Center);
    if !group.is_some_and(|g| g.space.is_some()) {
        title = title.push(ui::tip(ui::icon_button(ui::Icon::Plus, Some(Message::OpenCreate), false, p, l), "New chat, Space or friend", iced::widget::tooltip::Position::Bottom, p, l));
    }
    if session.discord_voice.is_some() {
        title = title.push(
            ui::tip(ui::icon_button(ui::Icon::Headphones, Some(Message::OpenDiscordVoice), false, p, l), "Open Discord voice", iced::widget::tooltip::Position::Bottom, p, l),
        );
    }
    let subtitle = match group.filter(|g| g.space.is_some()) {
        Some(g) => format!("{} channels", g.rooms.len()),
        None => "friends & direct messages".to_string(),
    };
    let mut header = column![title, ui::mono(subtitle, 11.0, p.text_muted())].spacing(4);
    if group.is_some_and(|g| g.network() == Network::Discord) {
        header = header.push(
            row![
                ui::mono(Network::Discord.tag(), 11.0, net_color(Network::Discord, p)),
                ui::mono(format!("bridged via {}", my_server(session)), 11.0, p.text_muted()),
            ]
            .spacing(6),
        );
    }
    let home = !group.is_some_and(|g| g.space.is_some());
    if home {
        // Compact icon toggles (with tooltips) so they don't overflow.
        let mut chips = row![filter_chip(None, ui::Icon::Home, "All", p.text_bright(), session.home_filter, p, l)].spacing(4);
        for (icon, label, color, filter) in [
            (ui::Icon::At, "Aflos", net_color(Network::Mesh, p), Network::Mesh),
            (ui::Icon::Matrix, "Matrix", net_color(Network::Matrix, p), Network::Matrix),
            (ui::Icon::Discord, "Discord", net_color(Network::Discord, p), Network::Discord),
        ] {
            chips = chips.push(filter_chip(Some(filter), icon, label, color, session.home_filter, p, l));
        }
        header = header.push(chips);
    }
    let header = header
        .padding(iced::Padding { top: 14.0, right: 14.0, bottom: 10.0, left: 14.0 });

    let mut list = column![].spacing(2).padding([10, 8]);
    // Aflos's friends, as Discord's Home has them: the page shows with nothing open.
    if home && state.mesh_node.is_some() && mesh_ui::open(state) {
        let open = session.selected_room.is_none() && session.web_chat.is_none();
        let asks = state.mesh.profile.top8.asks.len() as u64;
        let line = row![
            ui::icon(ui::Icon::Users, 16.0, p.text_bright()),
            ui::sans("Friends", 14.0, Weight::Normal, p.text_bright()).width(Length::Fill),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center);
        list = list.push(rail_badge(
            ui::row_button(line, Message::ShowFriends(state.mesh.tab), open, p, l).into(),
            asks,
            p,
        ));
        let line = row![
            ui::icon(ui::Icon::UserPlus, 16.0, p.text()),
            ui::sans("Add friend", 14.0, Weight::Normal, p.text())
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center);
        list = list.push(ui::row_button(
            line,
            Message::ShowFriends(mesh_ui::Tab::Add),
            false,
            p,
            l,
        ));
    }
    let rooms = group.map(|g| g.rooms.as_slice()).unwrap_or_default();
    let sections: [(&str, Vec<&RoomSummary>); 2] = if !home {
        [("Text", rooms.iter().collect()), ("", Vec::new())]
    } else {
        let (directs, others) = rooms
            .iter()
            .filter(|r| session.home_filter.is_none_or(|n| r.network == n))
            .partition(|r| r.is_direct);
        [("Direct messages", directs), ("Rooms", others)]
    };
    let shows = |network| home && session.home_filter.is_none_or(|n| n == network);
    // Archived chats: one row at the top that opens them, like WhatsApp's.
    for row in integrations::panes::archived(session, state, shows, p, l) {
        list = list.push(row);
    }
    for row in integrations::panes::friends_rows(session, state, shows, p, l) {
        list = list.push(row);
    }
    for (label, rooms) in sections {
        let dm_section = home && label == "Direct messages";
        let mut rows: Vec<(u64, Element<'a, Message>)> = rooms
            .into_iter()
            .map(|room| {
                let selected = session.selected_room.as_ref() == Some(&room.id);
                (room.last_activity_ms.unwrap_or(0), channel_row(room, &session.avatars, selected, p, l))
            })
            .collect();
        if dm_section {
            // Aflos's own chats, 1:1 and groups (SPEC-dm).
            if shows(Network::Mesh) {
                for chat in &state.mesh.chats {
                    let open = mesh_dm::web_chat(chat);
                    rows.push((chat.last, web_chat_row(session, open, None, (chat.unread > 0, chat.unread), state.extras.show_network_tags, p, l)));
                }
            }
            rows.extend(integrations::panes::home_rows(session, state, shows, p, l));
            rows.sort_by_key(|(last, _)| std::cmp::Reverse(*last));
        }
        if rows.is_empty() {
            continue;
        }
        list = list.push(ui::section(label, p));
        for (_, row) in rows {
            list = list.push(row);
        }
    }

    if let Some(space) = group.and_then(|g| g.space.as_ref()).filter(|s| s.is_invite) {
        list = column![invite_card(space, p, l)].padding([10, 8]).push(list);
    }
    column![
        header,
        ui::hline(p),
        scrollable(list).height(Length::Fill),
        ui::hline(p),
        user_panel(session, integrations::calls::in_voice(state), None, p, l),
    ]
    .into()
}


/// A Discord text channel or DM row (from the hidden client), drawn like
/// `channel_row`; click to read it in the chat pane.
fn web_chat_row<'a>(
    session: &Session,
    channel: WebChat,
    picture: Option<&str>,
    // Bold, and the count to show.
    (unread, count): (bool, u64),
    tags: bool,
    p: &theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let selected = session.web_chat.as_ref().is_some_and(|c| c.id == channel.id);
    let color = if selected || unread { p.text_bright() } else { p.text() };
    let bar = if selected { p.accent() } else { iced::Color::TRANSPARENT };
    let face = match web_picture(session, picture) {
        Some(handle) => ui::avatar(&channel.name, Some(handle), 20.0, p.surface_alt(), p, None),
        None => ui::icon(if channel.dm { ui::Icon::At } else { ui::Icon::Hash }, 14.0, p.text_muted()),
    };
    let mut label = row![
        ui::swatch(bar, 2.0, 18.0, 1.0),
        face,
        ui::sans(channel.name.clone(), 14.0, if unread { Weight::Semibold } else { Weight::Normal }, color)
            .width(Length::Fill),
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center);
    if count > 0 && channel.network == Network::Discord {
        // Discord's counts are mentions of us: red, as Discord draws them.
        let fill = p.danger();
        let badge =
            container(ui::mono_bold(format!("@{count}"), 11.0, p.background())).padding([1, 6]);
        label = label.push(badge.style({
            let radius = l.rounding;
            move |_| container::Style {
                background: Some(fill.into()),
                border: iced::border::rounded(radius),
                ..container::Style::default()
            }
        }));
    } else if count > 0 {
        label = label.push(ui::chip(count.to_string(), p, l));
    }
    // Server channels need no tag; DMs and chats say where they're from
    // (unless Show platform tags is off).
    if tags && (channel.dm || channel.network != Network::Discord) {
        label = label.push(ui::mono(channel.network.tag(), 10.0, net_color(channel.network, p)));
    }
    ui::row_button(label, Message::WebChatSelected(channel), selected, p, l)
        .padding(iced::Padding { top: 6.0, right: 8.0, bottom: 6.0, left: 0.0 })
        .into()
}

/// A channel row. Active: `surface_alt` fill and an accent bar; unread:
/// bright, semibold, with a count chip.
fn channel_row<'a>(
    room: &'a RoomSummary,
    avatars: &'a HashMap<String, Option<iced::widget::image::Handle>>,
    selected: bool,
    p: &theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let unread = room.unread_notifications > 0;
    let color = if selected || unread { p.text_bright() } else { p.text() };
    let bar = if selected { p.accent() } else { iced::Color::TRANSPARENT };
    let mut label = row![
        ui::swatch(bar, 2.0, 18.0, 1.0),
        match room.avatar.as_ref().and_then(|a| avatars.get(&a.key())).and_then(Option::as_ref) {
            Some(handle) => ui::avatar(&room.name, Some(handle), 20.0, p.surface_alt(), p, None),
            None => ui::icon(if room.is_direct { ui::Icon::At } else { ui::Icon::Hash }, 14.0, p.text_muted()),
        },
        ui::sans(&room.name, 14.0, if unread { Weight::Semibold } else { Weight::Normal }, color)
            .width(Length::Fill),
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center);
    if room.is_invite {
        label = label.push(ui::mono("invite", 10.0, p.accent()));
    } else if unread {
        label = label.push(ui::chip(room.unread_notifications.to_string(), p, l));
    }
    ui::row_button(label, Message::RoomSelected(room.id.clone()), selected, p, l)
        .padding(iced::Padding { top: 6.0, right: 8.0, bottom: 6.0, left: 0.0 })
        .into()
}

/// The user panel pinned under the channel list: you, mic, deafen, settings
/// (and hang up while in a call). `own`: under an integration's chats, you
/// there (its network, your name and picture), not your Aflos or Matrix self.
fn user_panel<'a>(
    session: &'a Session,
    voice: Option<(Network, &aflos_integration::Voice)>,
    own: Option<(Network, &'a str, Option<&'a iced::widget::image::Handle>)>,
    p: &theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let (name, mxid) = match own {
        Some((network, name, _)) => (name.to_owned(), network.tag().to_owned()),
        None => session
            .my_profile
            .as_ref()
            .map(|me| (me.display_name.clone(), me.user_id.to_string()))
            .unwrap_or_else(|| match session.mesh_name.clone() {
                Some(name) => (name, String::new()),
                None => ("Set up".to_string(), "your profile".to_string()),
            }),
    };
    // In an integration's voice room, the buttons drive that; otherwise Matrix calls.
    let (muted, deafened) = match voice {
        Some((_, v)) => (v.muted, v.deafened),
        None => (session.self_muted, session.self_deafened),
    };
    let sub = match (voice, &session.call) {
        (Some((n, v)), _) => ui::mono(format!("{} voice · {}", n.tag(), v.room_name), 10.0, p.success()),
        (None, Some(call)) => ui::mono(call.state.label(), 10.0, p.accent()),
        (None, None) => ui::mono(mxid, 10.0, p.text_muted()),
    };

    let mut controls = row![
        ui::icon_button_tip(
            if muted { ui::Icon::MicOff } else { ui::Icon::Mic },
            Some(Message::ToggleMute),
            muted,
            if muted { "Unmute" } else { "Mute" },
            iced::widget::tooltip::Position::Top,
            p,
            l,
        ),
        ui::icon_button_tip(
            if deafened { ui::Icon::HeadphoneOff } else { ui::Icon::Headphones },
            Some(Message::ToggleDeafen),
            deafened,
            if deafened { "Undeafen" } else { "Deafen" },
            iced::widget::tooltip::Position::Top,
            p,
            l,
        ),
    ]
    .spacing(2);
    if let Some((network, _)) = voice {
        let leave = Message::IntegrationCall(network, integrations::calls::CallAct::Leave);
        controls = controls.push(ui::icon_button_tip(ui::Icon::PhoneOff, Some(leave), true, "Leave the call", iced::widget::tooltip::Position::Top, p, l));
    } else if session.call.is_some() {
        controls = controls.push(ui::icon_button_tip(ui::Icon::PhoneOff, Some(Message::HangUp), true, "Hang up", iced::widget::tooltip::Position::Top, p, l));
    }
    controls = controls.push(ui::icon_button_tip(
        ui::Icon::Settings,
        Some(Message::ToggleSettings),
        session.show_settings,
        "Settings",
        iced::widget::tooltip::Position::Top,
        p,
        l,
    ));

    let fill = p.panel_dim();
    let radius = (l.rounding - l.border_size).max(0.0);
    let me = row![
        ui::avatar(
            &name,
            // Yours there, else the picture you published in Aflos, else your Matrix one.
            match own {
                Some((_, _, picture)) => picture,
                None => session
                    .mesh_id
                    .as_ref()
                    .and_then(|id| web_picture(session, Some(&profile_ui::avatar_key(id))))
                    .or_else(|| picture(session, session.my_profile.as_ref().and_then(|me| me.avatar.as_ref()))),
            },
            34.0,
            p.accent(),
            p,
            Some((p.success(), fill)),
        ),
        // Clipped so a long MXID can't run under the buttons.
        container(
            column![ui::sans(name, ui::T_UI, Weight::Semibold, p.text_bright()).wrapping(text::Wrapping::None), sub.wrapping(text::Wrapping::None)]
                .spacing(1),
        )
        .width(Length::Fill)
        .clip(true),
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center);
    // Your picture and name open your profile's editor.
    let me = ui::tip(
        button(me)
            .on_press(Message::Profile(crate::profile_ui::Msg::Edit))
            .padding([2, 4])
            .style(flat_button_style(p, l)),
        "Edit your profile",
        iced::widget::tooltip::Position::Top,
        p,
        l,
    );
    container(
        row![container(me).width(Length::Fill), controls]
            .spacing(8)
            .align_y(iced::Alignment::Center),
    )
    .padding(10)
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(fill.into()),
        border: iced::border::rounded(iced::border::bottom(radius)),
        ..container::Style::default()
    })
    .into()
}

/// A 1:1 chat's "online" / "last seen 14:02" line (and whether they're online).
fn web_presence(state: &App, chat: &WebChat) -> Option<(String, bool)> {
    if !chat.dm {
        return None;
    }
    let status = match chat.network {
        Network::Integration(_) if presence(state, chat).is_some() => {
            let (online, seen) = presence(state, chat)?;
            if !online {
                let seen = seen.and_then(|ms| Local.timestamp_millis_opt(ms as i64).single())?;
                let when = if seen.date_naive() == Local::now().date_naive() {
                    seen.format("today at %H:%M").to_string()
                } else {
                    seen.format("%-d %b at %H:%M").to_string()
                };
                return Some((format!("last seen {when}"), false));
            }
            "online".to_string()
        }
        Network::Integration(_) => integrations::chat(state, chat.network, &chat.id)?.status.clone()?,
        Network::Mesh => {
            let members = &state.mesh.chats.iter().find(|c| c.id == chat.id)?.members;
            state
                .mesh
                .social
                .friends
                .iter()
                .find(|f| members.contains(&f.id))?
                .presence
                .clone()
        }
        Network::Matrix | Network::Discord => return None,
    };
    Some((
        mesh_ui::presence_label(&status).to_lowercase(),
        status == "online",
    ))
}

fn chat_pane<'a>(session: &'a Session, state: &'a App) -> Element<'a, Message> {
    // Drawing an integration's chat: a crash here is named on the next start.
    let _handling = session
        .web_chat
        .as_ref()
        .and_then(|c| state.integrations.id_of(c.network))
        .map(integrations::rescue::handling);
    if let Some(settings) = mesh_spaces::settings(session, state) {
        return settings;
    }
    if let Some(profile) = profile_ui::page(session, state) {
        return profile;
    }
    if let Some(friends) = &session.int_friends {
        return integrations::panes::friends(friends, session, state, &state.palette, &state.layout);
    }
    let (p, l) = (&state.palette, &state.layout);
    let room = selected_room(session);
    let mut col = column![];
    if let Some(channel) = &session.web_chat {
        let face_url = match channel.network {
            Network::Mesh => channel.dm.then(|| profile_ui::avatar_key(&channel.id)),
            Network::Integration(_) => integrations::chat(state, channel.network, &channel.id)
                .and_then(|c| c.avatar.as_deref())
                .map(|k| {
                    integrations::chats::url(
                        channel.network,
                        aflos_integration::FetchForm::Original,
                        k,
                    )
                }),
            _ => None,
        };
        let face = match web_picture(session, face_url.as_deref()) {
            Some(handle) => zoomable(
                ui::avatar(&channel.name, Some(handle), 28.0, p.surface_alt(), p, None),
                face_url,
            ),
            None => ui::icon(
                if channel.dm {
                    ui::Icon::At
                } else {
                    ui::Icon::Hash
                },
                18.0,
                p.text_muted(),
            ),
        };
        let mut title = column![ui::sans(
            &channel.name,
            15.0,
            Weight::Semibold,
            p.text_bright()
        )];
        if let Some((line, online)) = web_presence(state, channel) {
            title = title.push(ui::mono(
                line,
                11.0,
                if online { p.success() } else { p.text_muted() },
            ));
        }
        let mut header = row![
            face,
            title.width(Length::Fill),
            ui::mono(channel.network.tag(), 11.0, net_color(channel.network, p)),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        for action in integrations::panes::chat_actions(session, state, channel, p) {
            header = header.push(action);
        }
        // An Aflos DM: how we're connected with them now (P8).
        if channel.dm
            && channel.network == Network::Mesh
            && let Some(path) = state.mesh.path_to(&channel.id)
        {
            header = header.push(ui::mono(path, 11.0, p.text_muted()));
        }
        // An Aflos DM with a friend (not a group): the call button.
        if channel.dm && channel.network == Network::Mesh && state.mesh.call.is_none() {
            let call = Message::MeshCall(mesh_calls::Msg::Start(channel.id.clone()));
            header = header.push(ui::icon_button_tip(ui::Icon::Phone, Some(call), false, "Call", iced::widget::tooltip::Position::Bottom, p, l));
        }
        if channel.dm
            && let Some(calls) = integrations::calls::can_call(state, channel.network)
        {
            let start = |video| {
                let a = integrations::calls::CallAct::Start {
                    chat: channel.id.clone(),
                    video,
                };
                Message::IntegrationCall(channel.network, a)
            };
            header = header.push(ui::icon_button_tip(
                ui::Icon::Phone,
                Some(start(false)),
                false,
                "Call",
                iced::widget::tooltip::Position::Bottom,
                p,
                l,
            ));
            if calls.video {
                header = header.push(ui::icon_button_tip(
                    ui::Icon::Video,
                    Some(start(true)),
                    false,
                    "Video call",
                    iced::widget::tooltip::Position::Bottom,
                    p,
                    l,
                ));
            }
        }
        col = col.push(container(header).padding([10, 16])).push(ui::hline(p));
    } else if let Some(room) = room {
        let topic = room
            .topic
            .as_deref()
            .and_then(|t| t.lines().next())
            .unwrap_or_default();
        let mut header = row![
            ui::icon(if room.is_direct { ui::Icon::At } else { ui::Icon::Hash }, 18.0, p.text_muted()),
            ui::sans(&room.name, ui::T_LG, Weight::Semibold, p.text_bright()),
            text(topic).size(ui::T_UI).color(p.text_muted()).width(Length::Fill),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        // Matrix rooms use Aflos's own calls; bridged rooms have none here.
        match room.bridged.as_ref() {
            Some(_) => {}
            None if session.call.is_none() => {
                header = header.push(ui::icon_button_tip(ui::Icon::Phone, Some(Message::PlaceCall), false, "Call", iced::widget::tooltip::Position::Bottom, p, l));
            }
            None => {}
        }
        let members_color = if session.show_members { p.text_bright() } else { p.text_muted() };
        header = header.push(
            button(ui::icon(ui::Icon::Users, 17.0, members_color))
                .on_press(Message::ToggleMembers)
                .padding(6)
                .style(flat_button_style(p, l)),
        );
        col = col.push(container(header).padding([10, 16])).push(ui::hline(p));
    }

    if let Some(call) = &session.call {
        col = col.push(container(call_bar(call, p, l)).padding([8, 16]));
    }
    // Big: a call takes the chat pane, its video filling it.
    let mut big = false;
    if let Some(bar) = mesh_calls::bar(state) {
        let fill = mesh_calls::big(state);
        big |= fill;
        col = col.push(container(bar).padding([8, 16]).height(fill_if(fill)));
    }
    for (bar, fill) in integrations::calls::bars(state, p, l) {
        big |= fill;
        col = col.push(container(bar).padding([8, 16]).height(fill_if(fill)));
    }
    if big {
        return col.into();
    }
    if let Some(prompt) = &session.verification {
        col = col.push(container(verification_banner(prompt, p, l)).padding([8, 16]));
    }

    // Timeline, status line and composer: the same for a room or a Discord channel.
    let me = session.my_profile.as_ref().map(|me| &me.user_id);
    let body = |mut col: iced::widget::Column<'a, Message>, placeholder: String, typing: &'a [String]| {
        let timeline = scrollable(
            container(timeline_view(session, me, state.density, &state.extras, p, l))
                .padding(iced::Padding { top: 16.0, right: 16.0, bottom: 8.0, left: 16.0 }),
        )
        .height(Length::Fill)
        .anchor_bottom();
        // Near the top (anchored at the bottom, so reversed): older messages.
        col = col.push(timeline.on_scroll(|v| Message::TimelineScrolled(v.absolute_offset_reversed().y < 300.0)));
        col.push(composer(session, placeholder, typing, p, l))
    };

    if let Some(channel) = &session.web_chat {
        let (hash, account) = (
            if channel.dm { "" } else { "#" },
            channel.network.spec().name,
        );
        let placeholder = format!(
            "message {hash}{}  —  sends with your {account} account",
            channel.name
        );
        let typing = match channel.network {
            Network::Mesh => mesh_dm::typing(state, &channel.id),
            Network::Integration(_) => integrations::typing(state, channel.network, &channel.id),
            Network::Matrix | Network::Discord => &[],
        };
        return body(col, placeholder, typing).into();
    }

    let Some(room) = room else {
        // Home with nothing open: your Aflos friends, as Discord does.
        let home = !active_group(session).is_some_and(|g| g.space.is_some());
        if home && let Some(friends) = mesh_ui::home(state) {
            return col
                .push(scrollable(container(friends).padding([24, 28]).max_width(760)).height(Length::Fill))
                .into();
        }
        return col
            .push(
                container(
                    text("Pick a room from the sidebar to start chatting.")
                        .size(14)
                        .color(p.text_muted()),
                )
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill),
            )
            .into();
    };

    if room.is_invite {
        return col
            .push(container(invite_card(room, p, l)).padding(16).height(Length::Fill))
            .into();
    }

    let placeholder = match room.network {
        Network::Discord => format!("message {}  —  sends to discord via bridge", room_label(room)),
        Network::Matrix | Network::Mesh | Network::Integration(_) => {
            format!("message {}", room_label(room))
        }
    };
    body(col, placeholder, session.typing.get(&room.id).map(Vec::as_slice).unwrap_or_default()).into()
}

/// The message box; `typing` is who shows as typing under it.
fn composer<'a>(
    session: &'a Session,
    placeholder: String,
    typing: &'a [String],
    p: &'a theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    // Grows upward with the text (the timeline above gives way), then scrolls.
    let input = text_editor(&session.message_draft)
        .placeholder(placeholder)
        .id(iced::widget::Id::new(COMPOSER_INPUT))
        .on_action(Message::ComposerEdit)
        .key_binding(|key| match key.key.as_ref() {
            keyboard::Key::Named(keyboard::key::Named::Enter)
                if !key.modifiers.shift() && matches!(key.status, text_editor::Status::Focused { .. }) =>
            {
                Some(text_editor::Binding::Custom(Message::SendMessage))
            }
            _ => text_editor::Binding::from_key_press(key),
        })
        .height(Length::Shrink)
        .max_height(220.0)
        .padding(l.gap())
        .size(14)
        .style(ui::bare_editor_style(p, l));
    // The emoji button is itself an emoji, so it also shows whether this
    // platform renders them.
    let emoji_fill = if session.emoji_open { p.surface_alt() } else { iced::Color::TRANSPARENT };
    let toggle_radius = l.control_radius();
    let emoji_toggle = button(ui::icon(ui::Icon::Smile, ui::ICON_MD, p.text()))
        .on_press(Message::ToggleEmoji)
        .padding(6)
        .style(move |_, _| button::Style {
            background: Some(emoji_fill.into()),
            border: iced::border::rounded(toggle_radius),
            ..button::Style::default()
        });
    let mut field = row![
        ui::icon_button_tip(ui::Icon::Paperclip, Some(Message::PickAttachment), false, "Attach a file", iced::widget::tooltip::Position::Top, p, l),
        emoji_toggle,
        input,
    ]
    .spacing(10)
    .align_y(iced::Alignment::Center);
    // An integration chat that takes voice notes: the mic records one; a
    // second click sends it.
    let voice = session.web_chat.as_ref().is_some_and(|c| {
        c.network == Network::Mesh || session.int_actions.get(&c.network).is_some_and(|a| a.contains(&aflos_integration::Action::VoiceNotes))
    });
    if session.recording.is_some() {
        field = field
            .push(ui::mono("● recording", 12.0, p.danger()))
            .push(ui::icon_button_tip(ui::Icon::Close, Some(Message::VoiceNoteCancel), false, "Cancel recording", iced::widget::tooltip::Position::Top, p, l))
            .push(ui::icon_button_tip(ui::Icon::Send, Some(Message::VoiceNote), true, "Send the voice note", iced::widget::tooltip::Position::Top, p, l));
    } else {
        if voice {
            field = field.push(ui::icon_button_tip(ui::Icon::Mic, Some(Message::VoiceNote), false, "Record a voice note", iced::widget::tooltip::Position::Top, p, l));
        }
        field = field.push(ui::primary_button(ui::icon(ui::Icon::Send, 16.0, p.accent_text()), Some(Message::SendMessage), p, l));
    }

    let (fill, edge, radius) = (p.background(), p.border_ctrl(), l.control_radius() + 2.0);
    // Everything shown above the input goes in this one column, so the
    // input's place in the tree never changes when a bar comes or goes:
    // iced would make it a new input, and the focus would be lost.
    let mut outer = column![].spacing(6);
    if session.emoji_open {
        outer = outer.push(emoji_picker(session, p, l));
    }
    // The chat's `/` commands that start with what's typed.
    let draft = session.message_draft.text();
    if let (Some(typed), Some((_, _, commands))) = (draft.strip_prefix('/').filter(|t| !t.contains(char::is_whitespace)), &session.commands) {
        let mut list = column![].spacing(0);
        for c in commands.iter().filter(|c| c.name.starts_with(typed.trim())).take(8) {
            list = list.push(
                button(row![ui::sans(format!("/{}", c.name), ui::T_UI, Weight::Semibold, p.text_bright()), ui::mono(format!("{} · {}", c.app, c.description), 11.0, p.text_muted())].spacing(8).align_y(iced::Alignment::Center))
                    .on_press(Message::CommandPick(c.id.clone()))
                    .width(Length::Fill)
                    .padding([4, 8])
                    .style(flat_button_style(p, l)),
            );
        }
        let (fill, edge) = (p.background(), p.border_ctrl());
        outer = outer.push(container(list).padding(4).max_width(520).style({
            let radius = l.control_radius();
            move |_| container::Style {
                background: Some(fill.into()),
                border: iced::border::rounded(radius).color(edge).width(1),
                ..container::Style::default()
            }
        }));
    }
    if !session.suggestions.is_empty() {
        let mut list = column![].spacing(0);
        for s in session.suggestions.iter().take(8) {
            list = list.push(
                button(row![ui::sans(&s.label, ui::T_UI, Weight::Semibold, p.text_bright()), ui::mono(&s.detail, 11.0, p.text_muted())].spacing(8).align_y(iced::Alignment::Center))
                    .on_press(Message::Suggested(s.insert.clone()))
                    .width(Length::Fill)
                    .padding([4, 8])
                    .style(flat_button_style(p, l)),
            );
        }
        let (fill, edge) = (p.background(), p.border_ctrl());
        outer = outer.push(container(list).padding(4).max_width(420).style({
            let radius = l.control_radius();
            move |_| container::Style {
                background: Some(fill.into()),
                border: iced::border::rounded(radius).color(edge).width(1),
                ..container::Style::default()
            }
        }));
    }
    if session.paste_tip && session.pending_attachment.is_none() {
        outer = outer.push(
            row![
                ui::mono("Tip: copy files in your file manager and press Ctrl+V here.", 11.0, p.text_muted()).width(Length::Fill),
                ui::icon_button_tip(ui::Icon::Close, Some(Message::PasteTipDone), false, "Dismiss", iced::widget::tooltip::Position::Top, p, l),
            ]
            .align_y(iced::Alignment::Center),
        );
    }
    if let Some(att) = &session.pending_attachment {
        let more = match session.queued_attachments.len() {
            0 => String::new(),
            n => format!(" · and {n} more"),
        };
        let label = if session.sending_attachment {
            format!("sending {} …{more}", att.filename)
        } else {
            format!("📎 {} · {}{more}", att.filename, human_size(att.data.len() as u64))
        };
        let mut chip = row![].spacing(8).align_y(iced::Alignment::Center);
        if let Some(preview) = &att.preview {
            chip = chip.push(
                iced::widget::image(preview.clone()).width(64).height(64).content_fit(iced::ContentFit::Cover),
            );
        }
        chip = chip.push(ui::mono(label, 12.0, p.text_bright()));
        if !session.sending_attachment {
            chip = chip.push(ui::icon_button_tip(ui::Icon::Close, Some(Message::ClearAttachment), false, "Remove the attachment", iced::widget::tooltip::Position::Top, p, l));
        }
        outer = outer.push(
            container(chip).padding([6, 10]).style(move |_| container::Style {
                background: Some(fill.into()),
                border: iced::border::rounded(radius).color(edge).width(1),
                ..container::Style::default()
            }),
        );
    }
    if session.editing.is_some() {
        outer = outer.push(
            container(
                row![
                    ui::mono("editing your message · Enter saves", 11.0, p.accent()).width(Length::Fill),
                    ui::icon_button_tip(ui::Icon::Close, Some(Message::CancelReply), false, "Cancel", iced::widget::tooltip::Position::Top, p, l),
                ]
                .align_y(iced::Alignment::Center),
            )
            .padding([6, 10])
            .style(move |_| container::Style {
                background: Some(fill.into()),
                border: iced::border::rounded(radius).color(edge).width(1),
                ..container::Style::default()
            }),
        );
    }
    if let Some((_, quote)) = &session.replying {
        outer = outer.push(
            container(
                row![
                    column![
                        ui::mono(format!("replying to {}", quote.author), 11.0, p.accent()),
                        ui::mono(quote.text.lines().next().unwrap_or_default(), 11.0, p.text_muted()),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    ui::icon_button_tip(ui::Icon::Close, Some(Message::CancelReply), false, "Cancel", iced::widget::tooltip::Position::Top, p, l),
                ]
                .align_y(iced::Alignment::Center),
            )
            .padding([6, 10])
            .style(move |_| container::Style {
                background: Some(fill.into()),
                border: iced::border::rounded(radius).color(edge).width(1),
                ..container::Style::default()
            }),
        );
    }
    column![outer].push(
        container(field)
            .padding([6, 8])
            .style(move |_| container::Style {
                background: Some(fill.into()),
                border: iced::border::rounded(radius).color(edge).width(1),
                ..container::Style::default()
            }),
    )
    .push(
        row![
            typing_line(typing, session.web_chat.as_ref().map_or(Network::Matrix, |c| c.network), p),
            Space::new().width(Length::Fill),
            ui::mono("Enter send · Shift+Enter new line", 11.0, p.text_muted()),
        ],
    )
    .spacing(6)
    .padding(iced::Padding { top: 8.0, right: 16.0, bottom: 14.0, left: 16.0 })
    .into()
}

/// The emoji picker shown under the composer: a grid of [`EMOJI`]; clicking
/// one appends it to the draft and keeps the picker open. In an integration
/// chat, its own emoji and stickers under them (a sticker sends at once).
fn emoji_picker<'a>(session: &'a Session, p: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    const PER_ROW: usize = 8;
    let (fill, edge, radius) = (p.background(), p.border_ctrl(), l.control_radius() + 2.0);
    let mut grid = column![].spacing(2);
    if let Some(picks) = &session.picks {
        grid = grid.push(
            text_input("Search emoji and stickers", &session.pick_query).style(ui::input_style(p, l))
                .on_input(Message::PickQuery)
                .size(ui::T_UI)
                .padding([4, 8])
                .width(Length::Fixed(300.0)),
        );
        let (emoji, stickers) = picks.shown(&session.pick_query);
        let picture = |x: &'a aflos_integration::Pickable, side: f32| -> Element<'a, Message> {
            let url = integrations::chats::url(picks.network, aflos_integration::FetchForm::Original, &x.key);
            let face: Element<'a, Message> = match drawn_image(session, &url) {
                Some(image) => image.width(side).height(side).content_fit(iced::ContentFit::Contain).opacity(if x.usable { 1.0_f32 } else { 0.35 }).into(),
                None => container(ui::mono(&x.name, ui::T_XS, p.text_muted())).width(side).height(side).into(),
            };
            ui::tip(face, &x.name, iced::widget::tooltip::Position::Top, p, l)
        };
        let mut section = None;
        let mut line = row![].spacing(2);
        let mut count = 0;
        for x in emoji {
            if section != Some(&x.section) || count == PER_ROW {
                if count > 0 {
                    grid = grid.push(std::mem::replace(&mut line, row![].spacing(2)));
                }
                if section != Some(&x.section) && !x.section.is_empty() {
                    grid = grid.push(ui::mono(&x.section, 10.0, p.text_muted()));
                }
                section = Some(&x.section);
                count = 0;
            }
            line = line.push(button(picture(x, 24.0)).on_press_maybe(x.usable.then(|| Message::InsertText(format!("{} ", x.id)))).padding(4).style(flat_button_style(p, l)));
            count += 1;
        }
        if count > 0 {
            grid = grid.push(line);
        }
        if !stickers.is_empty() {
            grid = grid.push(ui::mono("Stickers", 10.0, p.text_muted()));
            let mut line = row![].spacing(4);
            for x in stickers {
                line = line.push(button(picture(x, 64.0)).on_press_maybe(x.usable.then(|| Message::SendSticker(x.id.clone()))).padding(2).style(flat_button_style(p, l)));
            }
            grid = grid.push(line.wrap());
        }
        grid = grid.push(ui::mono("Everyday", 10.0, p.text_muted()));
    }
    // An Aflos chat: the sticker collection on this device, and Add.
    if session.web_chat.as_ref().is_some_and(|c| c.network == Network::Mesh) {
        grid = grid.push(ui::mono("Stickers", 10.0, p.text_muted()));
        let mut line = row![].spacing(4);
        for path in &session.mesh_stickers {
            let face = iced::widget::image(iced::widget::image::Handle::from_path(path)).width(64).height(64).content_fit(iced::ContentFit::Contain);
            line = line.push(button(face).on_press(Message::MeshSticker(path.clone())).padding(2).style(flat_button_style(p, l)));
        }
        line = line.push(button(text("Add sticker…").size(12)).on_press(Message::MeshStickerAdd).padding([4, 10]).style(flat_button_style(p, l)));
        grid = grid.push(line.wrap());
        grid = grid.push(ui::mono("Everyday", 10.0, p.text_muted()));
    }
    for chunk in EMOJI.chunks(PER_ROW) {
        let mut line = row![].spacing(2);
        for emoji in chunk {
            line = line.push(
                button(text(*emoji).size(20))
                    .on_press(Message::InsertEmoji(emoji))
                    .padding(4)
                    .style(flat_button_style(p, l)),
            );
        }
        grid = grid.push(line);
    }
    container(scrollable(grid).height(Length::Shrink))
        .max_height(320.0)
        .padding(6)
        .style(move |_| container::Style {
            background: Some(fill.into()),
            border: iced::border::rounded(radius).color(edge).width(1),
            ..container::Style::default()
        })
        .into()
}

fn member_pane<'a>(session: &'a Session, p: &theme::Palette, tags: bool) -> Element<'a, Message> {
    let mut list = column![ui::section(&format!("members — {}", session.members.len()), p)].spacing(2);
    for member in &session.members {
        let net = net_color(member.network, p);
        let fill = if member.is_me { p.accent() } else { net };
        list = list.push(
            container(
                row![
                    ui::avatar(&member.display_name, picture(session, member.avatar.as_ref()), 32.0, fill, p, None),
                    ui::sans(&member.display_name, ui::T_UI, Weight::Medium, p.text_bright())
                        .width(Length::Fill),
                ]
                .push(tags.then(|| ui::mono(member.network.tag(), 10.0, net)))
                .spacing(10)
                .align_y(iced::Alignment::Center),
            )
            .padding(6),
        );
    }
    scrollable(container(list).padding([12, 10]))
        .height(Length::Fill)
        .width(Length::Fill)
        .into()
}

/// A screen or window to share, with its thumbnail ready to draw.
#[derive(Debug, Clone)]
struct ShareChoice {
    id: String,
    name: String,
    screen: bool,
    thumbnail: Option<iced::widget::image::Handle>,
}

/// The share picker: screens, then windows, as thumbnails.
fn share_picker<'a>(
    choices: &'a [ShareChoice],
    pick: impl Fn(String) -> Message + 'a,
    cancel: Message,
    p: &'a theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let head = row![
        ui::sans("Share your screen", ui::T_UI, Weight::Semibold, p.text_bright()).width(Length::Fill),
        button(text("Cancel").size(12)).on_press(cancel).padding([4, 10]).style(flat_button_style(p, l)),
    ]
    .align_y(iced::Alignment::Center);
    if choices.is_empty() {
        return column![head, text("Looking for screens and windows…").size(12).color(p.text_muted())].spacing(8).into();
    }
    let (hover, edge) = (p.surface(), p.border());
    let radius = l.control_radius();
    let tile = |c: &'a ShareChoice| {
        let picture: Element<'a, Message> = match &c.thumbnail {
            Some(h) => iced::widget::image(h.clone()).width(160).height(90).content_fit(iced::ContentFit::Contain).into(),
            None => Space::new().width(160).height(90).into(),
        };
        button(column![picture, text(&c.name).size(11).color(p.text()).width(160).wrapping(iced::widget::text::Wrapping::None)].spacing(4))
            .on_press(pick(c.id.clone()))
            .padding(6)
            .style(move |_, status| button::Style {
                background: matches!(status, button::Status::Hovered).then_some(hover.into()),
                border: iced::border::rounded(radius).color(edge).width(1),
                ..button::Style::default()
            })
    };
    let mut body = column![head].spacing(8);
    for (label, screens) in [("SCREENS", true), ("WINDOWS", false)] {
        let picks: Vec<Element<'a, Message>> = choices.iter().filter(|c| c.screen == screens).map(|c| tile(c).into()).collect();
        if !picks.is_empty() {
            body = body.push(ui::mono(label, 11.0, p.text_muted())).push(iced::widget::Row::with_children(picks).spacing(8).wrap());
        }
    }
    iced::widget::scrollable(body).height(Length::Shrink).into()
}


/// `video` is what's live (`video_live`). `big`: everyone else's fill the
/// space the call has, else they're 320 px tall.
fn video_tiles<'a>(
    video: impl Iterator<Item = &'a VideoTile>,
    big: bool,
    p: &'a theme::Palette,
    l: &theme::Layout,
) -> Option<Element<'a, Message>> {
    let live: Vec<&VideoTile> = video.collect();
    if live.is_empty() {
        return None;
    }
    let edge = p.border();
    let (shade, ink) = (
        theme::mix(p.background(), iced::Color::TRANSPARENT, 0.35),
        p.text_bright(),
    );
    let tile = |t: &'a VideoTile, height: Length| {
        let picture = iced::widget::image(t.frame.clone())
            .width(fill_if(height == Length::Fill))
            .height(height)
            .content_fit(iced::ContentFit::Contain);
        let mut layers = stack![picture];
        if let Some(name) = &t.label {
            let tag = container(text(name.clone()).size(12).color(ink))
                .padding([2, 6])
                .style({
                    let radius = l.chip_radius();
                    move |_| container::Style {
                        background: Some(shade.into()),
                        border: iced::border::rounded(radius),
                        ..container::Style::default()
                    }
                });
            layers = layers.push(
                container(tag)
                    .padding(6)
                    .align_bottom(height)
                    .align_left(Length::Fill),
            );
        }
        container(layers)
            .clip(true)
            .style({
                let radius = l.rounding;
                move |_| container::Style {
                    border: iced::border::rounded(radius).color(edge).width(1),
                    ..container::Style::default()
                }
            })
    };
    let mut tiles = row![].spacing(8).align_y(iced::Alignment::End);
    let theirs = if big {
        Length::Fill
    } else {
        Length::Fixed(320.0)
    };
    for t in live.iter().filter(|t| !t.local) {
        tiles = tiles.push(tile(t, theirs));
    }
    for t in live.iter().filter(|t| t.local) {
        tiles = tiles.push(tile(t, Length::Fixed(110.0)));
    }
    let label = if big { "Smaller video" } else { "Bigger video" };
    let toggle = button(text(label).size(12).color(p.text()))
        .on_press(Message::VideoBig(!big))
        .padding([4, 10])
        .style(flat_button_style(p, l));
    let tiles = container(tiles).center_x(Length::Fill).height(fill_if(big));
    Some(
        column![container(toggle).align_right(Length::Fill), tiles]
            .spacing(4)
            .into(),
    )
}

fn call_bar<'a>(call: &'a CallUi, palette: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let mut controls = row![].spacing(8).align_y(iced::Alignment::Center);
    match call.state {
        CallUiState::IncomingRinging => {
            controls = controls
                .push(ui::primary_button(text("Accept").size(ui::T_UI), None, palette, l).on_press(Message::AcceptCall).padding(8));
            controls = controls
                .push(ui::danger_button(text("Decline").size(ui::T_UI), None, palette, l).on_press(Message::HangUp).padding(8));
        }
        _ => {
            controls = controls
                .push(ui::danger_button(text("Hang up").size(ui::T_UI), None, palette, l).on_press(Message::HangUp).padding(8));
        }
    }

    let title = format!("{}  —  {}", call.peer, call.state.label());
    let surface = palette.surface_alt();
    let border_color = palette.border();
    container(
        row![
            ui::icon(ui::Icon::Phone, 17.0, palette.accent()),
            ui::mono_bold(Network::Matrix.tag(), 12.0, net_color(Network::Matrix, palette)),
            text(title).size(ui::T_LG).color(palette.text_bright()).width(Length::Fill),
            controls,
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center),
    )
    .padding(12)
    .width(Length::Fill)
    .style({
        let radius = l.rounding;
        move |_theme| container::Style {
            background: Some(surface.into()),
            border: iced::border::rounded(radius).color(border_color).width(1),
            ..container::Style::default()
        }
    })
    .into()
}

/// Runs a shell command in the background, without waiting for it.
fn run_command(cmd: &str) -> std::io::Result<()> {
    // cmd doesn't understand Rust's \" quoting, so pass the line as is; and
    // don't flash a console window while it runs.
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut c = std::process::Command::new("cmd");
        c.arg("/C").raw_arg(cmd).creation_flags(CREATE_NO_WINDOW);
        c
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut c = std::process::Command::new("sh");
        c.arg("-c").arg(cmd);
        c
    };
    command.spawn().map(|_| ())
}

/// Opens `url` in the default browser.
fn open_url(url: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    let mut cmd = {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = std::process::Command::new("xdg-open");
    cmd.arg(url).spawn().map(|_| ())
}

/// A borderless button that just shows text in the palette's text color.
fn flat_button_style(
    palette: &theme::Palette,
    layout: &theme::Layout,
) -> impl Fn(&IcedTheme, button::Status) -> button::Style + use<> {
    let (text_color, hover, pressed) = (palette.text(), palette.hover(), palette.pressed());
    let radius = layout.control_radius();
    move |_theme, status| button::Style {
        background: match status {
            button::Status::Hovered => Some(hover.into()),
            button::Status::Pressed => Some(pressed.into()),
            _ => None,
        },
        text_color: if status == button::Status::Disabled { theme::alpha(text_color, 0.5) } else { text_color },
        border: iced::border::rounded(radius),
        ..button::Style::default()
    }
}

fn timeline_view<'a>(
    session: &'a Session,
    me: Option<&OwnedUserId>,
    density: theme::Density,
    x: &theme::Extras,
    p: &'a theme::Palette, l: &theme::Layout,
) -> Element<'a, Message> {
    if let (Some(err), Some(room), true) = (&session.load_error, &session.selected_room, session.timeline.is_empty()) {
        let retry = ui::primary_button(ui::sans("Retry", ui::T_UI, Weight::Medium, p.accent_text()), Some(Message::RoomSelected(room.clone())), p, l);
        return container(
            column![ui::sans(format!("Couldn't load messages: {err}"), ui::T_UI, Weight::Normal, p.text_muted()), retry]
                .spacing(l.gap())
                .align_x(iced::Alignment::Center),
        )
        .center(Length::Fill)
        .into();
    }
    let tags = x.show_network_tags;
    let mut list = column![].spacing(if density == theme::Density::Cozy { 4 } else { 2 });
    let mut previous_day: Option<chrono::NaiveDate> = None;
    let mut previous_sender: Option<&OwnedUserId> = None;
    let mut previous_ms = 0u64;

    // A message that just arrived rises 8 px and fades in.
    let (m, now) = motion::clock();
    let rise = |message: &TimelineMessage, row: Element<'a, Message>| match &session.entering {
        Some((id, at)) if hover_id(message).as_ref() == Some(id) => {
            let t = motion::since(*at, &m.layers, now);
            motion::shift(row, 1.0, iced::Vector::new(0.0, (1.0 - t) * ENTER_RISE), t, p.surface(), 0.0)
        }
        _ => row,
    };
    for message in &session.timeline {
        let local: Option<DateTime<Local>> =
            Local.timestamp_millis_opt(message.timestamp_ms as i64).single();

        // A pause of 5 minutes starts a new group, as a new author does.
        if message.timestamp_ms.saturating_sub(previous_ms) > GROUP_GAP_MS {
            previous_sender = None;
        }
        previous_ms = message.timestamp_ms;
        let mut day_changed = false;
        if let Some(local) = local {
            let day = local.date_naive();
            if previous_day != Some(day) {
                previous_day = Some(day);
                previous_sender = None;
                day_changed = true;
                list = list.push(
                    row![
                        ui::hline(p),
                        ui::mono(day_label(day).to_lowercase(), 11.0, p.text_muted()),
                        ui::hline(p),
                    ]
                    .spacing(10)
                    .padding([8, 0])
                    .align_y(iced::Alignment::Center),
                );
            }
        }
        let time_label = local
            .map(|t| t.format("%H:%M").to_string())
            .unwrap_or_default();
        let net = net_color(message.sender_network, p);
        let is_me = me == Some(&message.sender);

        if message.kind == MessageKind::System {
            let indent = if density == theme::Density::Cozy { 50.0 } else { 0.0 };
            list = list.push(
                row![
                    Space::new().width(indent),
                    ui::mono("→", 11.0, net),
                    ui::mono(&message.body, 11.0, p.text_muted()),
                    ui::mono(if tags { message.sender_network.tag() } else { "" }, 11.0, net),
                ]
                .spacing(8)
                .padding([4, 0]),
            );
            previous_sender = None;
            continue;
        }

        let irc = density == theme::Density::Irc;
        if x.bubbles && !irc {
            let first = day_changed || previous_sender != Some(&message.sender);
            list = list.push(rise(message, bubble_row(message, session, first, &time_label, density, x, (p, l))));
            previous_sender = Some(&message.sender);
            continue;
        }
        let content = message_content(message, session, irc, x.plain_text_mode, true, p, l);
        let name_color = if is_me { p.accent() } else { p.text_bright() };
        list = list.push(rise(message, match density {
            theme::Density::Cozy => {
                // A new author (or a new day) starts a group with avatar + header;
                // their next messages sit under it.
                if day_changed || previous_sender != Some(&message.sender) {
                    let tag = match message.sender_network {
                        Network::Matrix => format!("{} · {}", Network::Matrix.tag(), message.sender.server_name()),
                        other => other.tag().to_string(),
                    };
                    let fill = if is_me { p.accent() } else { net };
                    let name: Element<'a, Message> = match people::sender(message) {
                        Some(who) => people::name(ui::sans(&message.sender_name, 14.0, Weight::Semibold, own_color(message, p.text_bright())), who),
                        None => ui::sans(&message.sender_name, 14.0, Weight::Semibold, own_color(message, p.text_bright())).into(),
                    };
                    let mut header = row![name]
                        .spacing(8)
                        .align_y(iced::Alignment::Center);
                    if tags {
                        header = header.push(ui::tag(tag, net, p, l));
                    }
                    Element::from(
                        row![
                            zoomable(
                                ui::avatar(&message.sender_name, picture(session, message.sender_avatar.as_ref()), 38.0, fill, p, None),
                                message.sender_avatar.as_ref().map(MediaRef::key).filter(|k| session.avatars.get(k).is_some_and(Option::is_some)),
                            ),
                            column![
                                header.push(ui::mono(time_label, 11.0, p.text_muted())),
                                content,
                            ]
                            .spacing(4)
                            .width(Length::Fill),
                        ]
                        .spacing(12)
                        .padding(iced::Padding { top: 10.0, ..iced::Padding::ZERO }),
                    )
                } else {
                    row![Space::new().width(Length::Fixed(50.0)), content].into()
                }
            }
            theme::Density::Compact => row![
                ui::mono(time_label, 11.0, p.text_muted()).width(Length::Fixed(40.0)),
                ui::sans(&message.sender_name, 14.0, Weight::Semibold, own_color(message, name_color)),
                ui::mono(if tags { message.sender_network.tag() } else { "" }, 10.0, net),
                content,
            ]
            .spacing(8)
            .into(),
            theme::Density::Irc => row![
                ui::mono(format!("[{time_label}]"), 12.0, p.text_muted()),
                ui::mono(format!("<{}>", message.sender_name), 12.0, if is_me { p.accent() } else { net }),
                content,
            ]
            .spacing(8)
            .into(),
        }));

        previous_sender = Some(&message.sender);
    }

    list.into()
}

/// A sender's own name colour (a role's), else `fallback`.
fn own_color(message: &TimelineMessage, fallback: iced::Color) -> iced::Color {
    message.name_color.map_or(fallback, |[r, g, b]| iced::Color::from_rgb8(r, g, b))
}

/// A message in a bubble: ours on the right in our colour, theirs on the
/// left in theirs with (cozy) their picture and, first in a run, their name.
fn bubble_row<'a>(
    message: &'a TimelineMessage,
    session: &'a Session,
    first: bool,
    time: &str,
    density: theme::Density,
    x: &theme::Extras,
    (p, l): (&'a theme::Palette, &theme::Layout),
) -> Element<'a, Message> {
    let net = net_color(message.sender_network, p);
    let me = session.my_profile.as_ref().map(|me| &me.user_id);
    let mine = me == Some(&message.sender)
        || message
            .web_id
            .as_ref()
            .is_some_and(|id| session.mesh_mine.contains(id));
    let fill = if mine {
        x.bubble_mine
            .fill(theme::mix(p.accent(), p.surface(), 0.7), net, p)
    } else {
        x.bubble_theirs.fill(p.surface_alt(), net, p)
    };
    let fill = theme::alpha(fill, f32::from(x.bubble_opacity.min(100)) / 100.0);
    // The bubble is as wide as its widest line; ours keeps its time on the right.
    let mut inner = column![].spacing(4).align_x(if mine {
        iced::alignment::Horizontal::Right
    } else {
        iced::alignment::Horizontal::Left
    });
    if first && !mine {
        let who: Element<'_, Message> = match people::sender(message) {
            Some(who) => people::name(ui::sans(&message.sender_name, ui::T_UI, Weight::Semibold, own_color(message, net)), who),
            None => ui::sans(&message.sender_name, ui::T_UI, Weight::Semibold, own_color(message, net)).into(),
        };
        let mut name = row![who].spacing(8);
        if x.show_network_tags {
            name = name.push(ui::mono(message.sender_network.tag(), 10.0, net));
        }
        inner = inner.push(name);
    }
    inner = inner
        .push(message_content(
            message,
            session,
            false,
            x.plain_text_mode,
            false,
            p,
            l,
        ))
        .push(bubble_footer(message, session, time, p, l));
    let bubble = container(inner)
        .padding([6, 10])
        .max_width(theme::BUBBLE_MAX)
        .style({
            let radius = l.control_radius();
            move |_| container::Style {
                background: Some(fill.into()),
                border: iced::border::rounded(radius),
                ..container::Style::default()
            }
        });
    let gap = iced::Padding {
        top: if first { 8.0 } else { 0.0 },
        ..iced::Padding::ZERO
    };
    // The hover bar floats in the free space beside the bubble (left of
    // ours, right of theirs), level with its top, so it covers none of it.
    let id = hover_id(message);
    let bar = id.as_deref().and_then(|id| hover_bar(message, id, session, p, l));
    let hover = |line: Element<'a, Message>| -> Element<'a, Message> {
        let Some(id) = id.clone() else { return line };
        let mut layers = stack![line];
        if let Some(bar) = bar {
            let side = if mine { iced::alignment::Horizontal::Left } else { iced::alignment::Horizontal::Right };
            layers = layers.push(container(bar).width(Length::Fill).padding(gap).align_x(side));
        }
        hover_area(layers, &id, session)
    };
    if mine {
        return hover(row![Space::new().width(Length::Fill), bubble].padding(gap).into());
    }
    // Cozy: their picture by the first of a run, room for it by the rest.
    let face: Element<'a, Message> = match density {
        theme::Density::Cozy if first => ui::avatar(
            &message.sender_name,
            picture(session, message.sender_avatar.as_ref()),
            32.0,
            net,
            p,
            None,
        ),
        theme::Density::Cozy => Space::new().width(32.0).into(),
        _ => Space::new().width(0.0).into(),
    };
    hover(
        row![face, bubble, Space::new().width(Length::Fixed(48.0))]
            .spacing(8)
            .padding(gap)
            // The whole width, so the hover bar has the free space to sit in.
            .width(Length::Fill)
            .into(),
    )
}

/// A message's buttons, links and menus, row by row.
fn controls_view<'a>(rows: &'a [Vec<aflos_core::Control>], id: Option<&str>, p: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let mut col = column![].spacing(6);
    for r in rows {
        let mut line = row![].spacing(6);
        for c in r {
            if let Some((placeholder, choices)) = &c.menu {
                let labels: Vec<String> = choices.iter().map(|(_, l)| l.clone()).collect();
                let (choices, msg, cid) = (choices.clone(), id.map(str::to_string), c.id.clone());
                let mut menu = iced::widget::pick_list(labels, None::<String>, move |label: String| {
                    let value = choices.iter().find(|(_, l)| *l == label).map(|(v, _)| v.clone()).unwrap_or(label);
                    match &msg {
                        Some(m) => Message::Press(m.clone(), cid.clone(), vec![value]),
                        None => Message::Noop,
                    }
                })
                .text_size(ui::T_UI)
                .padding([5, 8]);
                if !placeholder.is_empty() {
                    menu = menu.placeholder(placeholder.clone());
                }
                line = line.push(menu);
                continue;
            }
            let (fill, fg) = match c.style.as_str() {
                "primary" => (p.accent(), p.accent_text()),
                "success" => (p.success(), p.accent_text()),
                "danger" => (p.danger(), p.accent_text()),
                _ => (p.surface_alt(), p.text_bright()),
            };
            let label = if c.url.is_some() { format!("{} ↗", c.label) } else { c.label.clone() };
            let press = match (&c.url, id) {
                _ if c.disabled => None,
                (Some(url), _) => Some(Message::OpenUrl(url.clone())),
                (None, Some(m)) => Some(Message::Press(m.to_string(), c.id.clone(), Vec::new())),
                (None, None) => None,
            };
            let fill = if c.disabled { theme::alpha(fill, 0.5) } else { fill };
            line = line.push(
                button(text(label).size(ui::T_UI).color(fg))
                    .on_press_maybe(press)
                    .padding([5, 12])
                    .style({
                        let radius = l.chip_radius();
                        move |_, _| button::Style { background: Some(fill.into()), border: iced::border::rounded(radius), ..button::Style::default() }
                    }),
            );
        }
        col = col.push(line.wrap());
    }
    col.into()
}

/// A form over everything: a command's options or a bot's form.
fn form_view<'a>(form: &'a FormState, p: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let mut col = column![ui::sans(&form.title, 16.0, Weight::Semibold, p.text_bright())].spacing(10);
    for (i, (field, value)) in form.fields.iter().zip(&form.values).enumerate() {
        let label = if field.required { format!("{} *", field.label) } else { field.label.clone() };
        col = col.push(ui::mono(label, 11.0, p.text_muted()));
        col = col.push(match field.kind.as_str() {
            "choice" => {
                let labels: Vec<String> = field.choices.iter().map(|c| c.label.clone()).collect();
                let picked = field.choices.iter().find(|c| c.value == *value).map(|c| c.label.clone());
                let choices = field.choices.clone();
                Element::from(
                    iced::widget::pick_list(labels, picked, move |label: String| {
                        Message::FormValue(i, choices.iter().find(|c| c.label == label).map(|c| c.value.clone()).unwrap_or(label))
                    })
                    .placeholder(field.placeholder.clone())
                    .width(Length::Fill)
                    .text_size(ui::T_UI),
                )
            }
            _ => text_input(&field.placeholder, value).style(ui::input_style(p, l)).on_input(move |v| Message::FormValue(i, v)).on_submit(Message::FormSubmit).size(ui::T_UI).padding([6, 8]).into(),
        });
    }
    let ready = form.fields.iter().zip(&form.values).all(|(f, v)| !f.required || !v.trim().is_empty());
    col = col.push(ui::primary_button(ui::sans("Submit", ui::T_UI, Weight::Semibold, p.accent_text()), ready.then_some(Message::FormSubmit), p, l));
    // Holds typed input: only its ✕ or Esc closes it.
    ui::modal(scrollable(col).height(Length::Shrink), theme::MODAL_MD, ui::Place::Center, Some(Message::FormClose), false, p, l)
}

/// A poll: each answer a button with its share of the votes, ours ticked;
/// a click picks it (or, picked, takes it back).
fn poll_view<'a>(poll: &'a aflos_core::PollInfo, id: Option<&str>, p: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let total: u64 = poll.answers.iter().map(|a| a.2).sum();
    let mine: Vec<&String> = poll.answers.iter().filter(|a| a.3).map(|a| &a.0).collect();
    let mut col = column![ui::sans(&poll.question, ui::T_LG, Weight::Semibold, p.text_bright())].spacing(6);
    for (i, (answer, label, votes, ours)) in poll.answers.iter().enumerate() {
        let share = if total == 0 { 0.0 } else { *votes as f32 / total as f32 };
        let picked: Vec<String> = match (*ours, poll.multi) {
            (true, _) => mine.iter().filter(|m| **m != answer).map(|m| m.to_string()).collect(),
            (false, true) => mine.iter().map(|m| m.to_string()).chain([answer.clone()]).collect(),
            (false, false) => vec![answer.clone()],
        };
        let press = id.filter(|_| !poll.closed).map(|id| Message::Vote(id.to_string(), picked));
        let tick = if *ours { "◉" } else { "○" };
        let bar = iced::widget::progress_bar(0.0..=1.0, share).girth(4);
        let mut line = column![
            row![
                ui::mono(tick, 12.0, if *ours { p.accent() } else { p.text_muted() }),
                text(label).size(14).color(p.text()).width(Length::Fill),
                ui::mono(format!("{votes} · {:.0}%", share * 100.0), 11.0, p.text_muted()),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
            bar,
        ]
        .spacing(4);
        // Who chose it, where that's known (an Aflos poll's votes are the chat's to see).
        if let Some(who) = poll.voters.get(i).filter(|w| !w.is_empty()) {
            let more = who.len().saturating_sub(5);
            let names = who.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
            line = line.push(ui::mono(if more > 0 { format!("{names} +{more}") } else { names }, 10.0, p.text_muted()));
        }
        col = col.push(button(line).on_press_maybe(press).width(Length::Fill).padding([6, 8]).style(flat_button_style(p, l)));
    }
    let end = match (poll.closed, poll.ends_ms) {
        (true, _) => "Voting has ended".to_string(),
        (false, Some(ms)) => chrono::DateTime::from_timestamp_millis(ms as i64).map(|d| format!("Ends {}", d.with_timezone(&Local).format("%Y-%m-%d %H:%M"))).unwrap_or_default(),
        (false, None) => String::new(),
    };
    let foot = format!("{total} votes{}{end}", if end.is_empty() { "" } else { " · " });
    col = col.push(ui::mono(foot, 10.0, p.text_muted()));
    let surface = p.surface_alt();
    container(col)
        .padding([10, 12])
        .max_width(460)
        .style({
            let radius = l.control_radius();
            move |_| container::Style { background: Some(surface.into()), border: iced::border::rounded(radius), ..container::Style::default() }
        })
        .into()
}

/// A link preview or rich card: a box with a coloured edge, its title a link.
fn card_view<'a>(card: &'a aflos_core::CardInfo, all_mono: bool, color: iced::Color, p: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let mut col = column![].spacing(4);
    if !card.above.is_empty() {
        col = col.push(ui::mono(&card.above, 11.0, p.text_muted()));
    }
    if !card.title.is_empty() {
        let title = ui::sans(&card.title, 14.0, Weight::Semibold, if card.url.is_some() { p.accent() } else { p.text_bright() });
        col = col.push(match &card.url {
            Some(url) => Element::from(mouse_area(title).on_press(Message::OpenUrl(url.clone())).interaction(iced::mouse::Interaction::Pointer)),
            None => title.into(),
        });
    }
    if !card.text.is_empty() {
        col = col.push(prose(&card.text, all_mono, color, p, l));
    }
    for (name, value) in &card.fields {
        col = col.push(column![ui::sans(name, 12.0, Weight::Semibold, p.text_bright()), prose(value, all_mono, color, p, l)].spacing(2));
    }
    if !card.footer.is_empty() {
        col = col.push(ui::mono(&card.footer, 10.0, p.text_muted()));
    }
    let edge = card.color.map_or(p.accent(), |[r, g, b]| iced::Color::from_rgb8(r, g, b));
    let surface = p.surface_alt();
    container(
        row![
            container(Space::new()).width(3).height(Length::Fill).style(move |_| container::Style { background: Some(edge.into()), ..container::Style::default() }),
            container(col).padding([8, 10]).max_width(520),
        ]
        .height(Length::Shrink),
    )
    .style({
        let radius = l.chip_radius();
        move |_| container::Style { background: Some(surface.into()), border: iced::border::rounded(radius), ..container::Style::default() }
    })
    .into()
}

/// A message's body: prose (with inline `code`), fenced code blocks, an
/// image figure, and its reaction pills. `fill`: as wide as the timeline
/// (else as wide as its text, for a bubble).
fn message_content<'a>(
    message: &'a TimelineMessage,
    session: &'a Session,
    all_mono: bool,
    plain: bool,
    fill: bool,
    p: &'a theme::Palette, l: &theme::Layout,
) -> Element<'a, Message> {
    let body_color = p.body();
    let mut col = column![]
        .spacing(6)
        .width(if fill { Length::Fill } else { Length::Shrink });

    if message.forwarded {
        col = col.push(ui::mono("↪ Forwarded", 11.0, p.text_muted()));
    }
    if let Some(quote) = &message.reply_to {
        col = col.push(quote_block(quote, p, l));
    }

    match &message.kind {
        MessageKind::Image(info) if plain => {
            let size = info.size.map(|s| format!(" · {}", human_size(s))).unwrap_or_default();
            col = col.push(ui::mono(format!("🖼 {}{size}", message.body), 12.0, p.text_muted()));
        }
        MessageKind::Image(info) => {
            col = col.push(image_figure(&message.body, info, session, p, l));
        }
        MessageKind::File(info) if let Some(poster) = &info.thumbnail => {
            col = col.push(video_figure(info, poster, session, p, l));
        }
        MessageKind::File(info) if info.kind == "Voice note" => {
            col = col.push(voice_player(info, session, p, l));
        }
        MessageKind::File(info) => {
            col = col.push(file_figure(info, p, l));
        }
        MessageKind::Undecryptable => {
            col = col.push(text(&message.body).size(ui::T_UI).color(p.warning()));
        }
        MessageKind::Card(card) => col = col.push(card_view(card, all_mono, body_color, p, l)),
        MessageKind::Poll(poll) => col = col.push(poll_view(poll, message.web_id.as_deref(), p, l)),
        MessageKind::Controls(rows) => col = col.push(controls_view(rows, message.web_id.as_deref(), p, l)),
        MessageKind::Emote => {
            col = col.push(
                text(format!("* {} {}", message.sender_name, message.body))
                    .size(14)
                    .color(body_color),
            );
        }
        _ => {
            for (is_code, part) in split_fences(&message.body) {
                col = col.push(if is_code {
                    code_block(part, p, l)
                } else if !message.inline.is_empty() {
                    emoji_prose(part, &message.inline, session, all_mono, body_color, p)
                } else {
                    prose(part, all_mono, body_color, p, l)
                });
            }
        }
    }

    // An Aflos message's "sending", "edited" or "late" (a bubble shows it
    // beside its time instead, `bubble_footer`).
    if fill && let Some(mark) = message.web_id.as_ref().and_then(|id| session.web_marks.get(id)) {
        col = col.push(ui::mono(mark.as_str(), 10.0, p.text_muted()));
    }
    if !message.reactions.is_empty() {
        let mut pills = row![].spacing(6);
        for reaction in &message.reactions {
            // Matrix toggles by event; WhatsApp sends the emoji (or "" to undo).
            let press = match (&message.event_id, &message.web_id) {
                (Some(event_id), _) => Some(Message::ToggleReaction {
                    event_id: event_id.clone(),
                    key: reaction.key.clone(),
                    mine: reaction.mine.clone(),
                }),
                (None, Some(id)) if reaction.by_me => Some(Message::Unreact { id: id.clone(), emoji: reaction.key.clone() }),
                (None, Some(id)) => Some(Message::React { id: id.clone(), emoji: reaction.key.clone() }),
                (None, None) => None,
            };
            let mine = reaction.by_me;
            let (fill, edge) = if mine {
                (theme::mix(p.accent(), p.surface(), 0.85), p.accent())
            } else {
                (theme::mix(p.surface(), p.surface_alt(), 0.5), p.border_ctrl())
            };
            let fg = if mine { p.text_bright() } else { p.text() };
            pills = pills.push(
                button(ui::mono(format!("{} {}", reaction.key, reaction.count), 11.0, fg))
                    .on_press_maybe(press)
                    .padding([3, 8])
                    .style({
                        let radius = l.control_radius();
                        move |_, _| button::Style {
                            background: Some(fill.into()),
                            border: iced::border::rounded(radius).color(edge).width(1),
                            ..button::Style::default()
                        }
                    }),
            );
        }
        col = col.push(pills);
    }

    // Every message gets an action bar on hover (copy); WhatsApp's also react, reply, forward.
    let event_id = message.event_id.as_ref().map(|e| e.to_string());
    let Some(id) = message.web_id.as_deref().or(event_id.as_deref()) else {
        return col.into();
    };
    let picking = session.reacting.as_deref() == Some(id);
    if picking && last_part(session, message) {
        col = col.push(quick_reactions(message, id, p, l));
    }
    if !fill {
        // A bubble's hover bar sits beside the bubble, not over it
        // (`bubble_row`), so it never covers a voice note's controls.
        return col.into();
    }
    // The hovered row gets a faint fill.
    let (lit, hover, radius) = (session.hovered.as_deref() == Some(id), p.hover(), l.control_radius());
    let col = container(col).style(move |_| container::Style {
        background: lit.then(|| hover.into()),
        border: iced::border::rounded(radius),
        ..container::Style::default()
    });
    let mut layers = stack![col];
    if let Some(bar) = hover_bar(message, id, session, p, l) {
        layers = layers.push(
            container(bar)
                .width(Length::Fill)
                .align_x(iced::alignment::Horizontal::Right),
        );
    }
    hover_area(layers, id, session)
}

/// Whether `message` is the last row of its message: an integration's
/// splits into rows sharing one `web_id` (media, text, poll, cards), and
/// only the last draws the hover bar and the reaction picker.
// ponytail: a scan of the timeline, done only for the row hovered or picked.
fn last_part(session: &Session, message: &TimelineMessage) -> bool {
    let Some(id) = message.web_id.as_deref() else { return true };
    session
        .timeline
        .iter()
        .rfind(|m| m.web_id.as_deref() == Some(id))
        .is_none_or(|last| std::ptr::eq(last, message))
}

/// Hovering a message shows its bar. A scroll clears it (`TimelineScrolled`):
/// a scroll view hands the wheel to its messages before moving them, so each
/// one checks the cursor a step out of date. With nothing hovered, the first
/// move picks the message under the cursor, even one it never left.
fn hover_area<'a>(
    content: impl Into<Element<'a, Message>>,
    id: &str,
    session: &Session,
) -> Element<'a, Message> {
    let area = mouse_area(content).on_exit(Message::UnhoverMessage(id.to_string()));
    if session.hovered.is_none() {
        let id = id.to_string();
        area.on_move(move |_| Message::HoverMessage(id.clone()))
            .into()
    } else {
        area.on_enter(Message::HoverMessage(id.to_string())).into()
    }
}

/// A message's id for hovering: its Aflos or WhatsApp id, else its Matrix event.
fn hover_id(message: &TimelineMessage) -> Option<String> {
    message
        .web_id
        .clone()
        .or_else(|| message.event_id.as_ref().map(|e| e.to_string()))
}

/// The hover bar for `id`, when it's hovered or its reaction picker is open.
fn hover_bar<'a>(message: &TimelineMessage, id: &str, session: &Session, p: &'a theme::Palette, l: &theme::Layout) -> Option<Element<'a, Message>> {
    let bar = hover_bar_inner(message, id, session, p, l)?;
    let (m, now) = motion::clock();
    let t = motion::progress(&session.hover_anim, &m.fade, now);
    Some(motion::shift(bar, 1.0, iced::Vector::ZERO, t, p.surface(), l.control_radius()))
}

fn hover_bar_inner<'a>(message: &TimelineMessage, id: &str, session: &Session, p: &'a theme::Palette, l: &theme::Layout) -> Option<Element<'a, Message>> {
    let picking = session.reacting.as_deref() == Some(id);
    if !picking && session.hovered.as_deref() != Some(id) || !last_part(session, message) {
        return None;
    }
    let ours = (session.mesh_mine.contains(id), session.mesh_editable.contains(id));
    let channel = session.web_chat.as_ref().is_some_and(|c| mesh_spaces::split(&c.id).is_some());
    let pin = (session.web_chat.as_ref())
        .filter(|c| c.network == Network::Mesh && session.mesh_may_pin)
        .map(|_| session.mesh_pinned.contains(id));
    // A Space channel's line (not a thread's) can start a thread.
    let thread = session.web_chat.as_ref().is_some_and(|c| c.network == Network::Mesh && mesh_spaces::thread_chat(&c.id, id).is_some());
    let actions = session
        .int_actions
        .get(&message.sender_network)
        .map(Vec::as_slice);
    Some(message_actions(message, id, ours, channel, (pin, thread), actions, (p, l)))
}

/// A bubble's last line: the time, then its mark beside it. WhatsApp's ticks
/// show as ✓ or ✓✓ (the accent once read, the word in a tooltip); an Aflos
/// mark ("sending", "edited", "late") follows a dot.
fn bubble_footer<'a>(message: &TimelineMessage, session: &Session, time: &str, p: &theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let mut line = row![ui::mono(time.to_string(), 10.0, p.text_muted())]
        .spacing(4)
        .align_y(iced::Alignment::Center);
    if let Some(mark) = message.web_id.as_ref().and_then(|id| session.web_marks.get(id)) {
        match mark.split_once(' ') {
            Some((ticks, word)) if ticks.starts_with('✓') => {
                let color = if word == "read" { p.accent() } else { p.text_muted() };
                let ticks = if ticks.chars().count() > 1 { ui::Icon::CheckCheck } else { ui::Icon::Check };
                line = line.push(ui::tip(ui::icon(ticks, ui::T_MD, color), word.to_string(), iced::widget::tooltip::Position::Top, p, l));
            }
            _ => line = line.push(ui::mono(format!("· {mark}"), 10.0, p.text_muted())),
        }
    }
    // Not `Fill`: a filling child stretches the bubble past its max width.
    // Ours sits right through the bubble's column (`bubble_row`).
    line.into()
}

/// The quoted message above a reply: its author and a line of its text.
fn quote_block<'a>(quote: &'a aflos_core::Quote, p: &theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let (fill, edge) = (p.panel_dim(), theme::mix(p.accent(), p.border(), 0.5));
    let line = quote.text.lines().next().unwrap_or_default();
    container(
        column![
            ui::sans(&quote.author, 12.0, Weight::Semibold, p.accent()),
            text(line).size(ui::T_UI).color(p.text_muted()),
        ]
        .spacing(2),
    )
    .padding([4, 10])
    .max_width(520)
    .style({
        let radius = l.control_radius();
        move |_| container::Style {
            background: Some(fill.into()),
            border: iced::border::rounded(radius).color(edge).width(1),
            ..container::Style::default()
        }
    })
    .into()
}

/// What a reply to `message` quotes.
fn quote_of(message: &TimelineMessage) -> aflos_core::Quote {
    let text = match &message.kind {
        MessageKind::Image(_) => "Photo".to_string(),
        MessageKind::File(info) => info.kind.clone(),
        _ => message.body.chars().take(200).collect(),
    };
    aflos_core::Quote { author: message.sender_name.clone(), text }
}

/// The hover bar on a message: copy; on WhatsApp react, reply, forward; on
/// Aflos react, reply, edit (`editable`: ours, without files) and delete (for
/// everyone when it's `mine`; in a `channel` only then).
fn message_actions<'a>(
    message: &TimelineMessage,
    id: &str,
    (mine, editable): (bool, bool),
    channel: bool,
    (pin, thread): (Option<bool>, bool),
    actions: Option<&[aflos_integration::Action]>,
    (p, l): (&'a theme::Palette, &theme::Layout),
) -> Element<'a, Message> {
    let action = |glyph: ui::Icon, tip: &'static str, press: Message| {
        ui::tip(button(ui::icon(glyph, ui::ICON_SM, p.text())).on_press(press).padding([4, 7]).style(flat_button_style(p, l)), tip, iced::widget::tooltip::Position::Top, p, l)
    };
    let (fill, edge) = (p.surface(), p.border_ctrl());
    let mut bar = row![].spacing(2);
    // An image's or file's body is just its filename.
    if !message.body.is_empty() && !matches!(message.kind, MessageKind::Image(_) | MessageKind::File(_)) {
        bar = bar.push(action(ui::Icon::Copy, "Copy", Message::CopyText(message.body.clone())));
    }
    if message.sender_network == Network::Mesh {
        bar = bar
            .push(action(ui::Icon::Smile, "React", Message::ToggleReactPicker(id.to_string())))
            .push(action(ui::Icon::Reply, "Reply", Message::ReplyTo(id.to_string(), quote_of(message))));
        // Pin or unpin: anyone in a chat, the owner or an admin in a Space.
        match pin {
            Some(true) => bar = bar.push(action(ui::Icon::Pin, "Unpin", Message::Pin(id.to_string(), false))),
            Some(false) => bar = bar.push(action(ui::Icon::Pin, "Pin", Message::Pin(id.to_string(), true))),
            None => {}
        }
        if thread {
            bar = bar.push(action(ui::Icon::Thread, "Thread", Message::MeshThread(id.to_string(), message.body.clone())));
        }
    }
    if let Some(can) = actions {
        use aflos_integration::Action as A;
        if can.contains(&A::React) {
            bar = bar.push(action(
                ui::Icon::Smile,
                "React",
                Message::ToggleReactPicker(id.to_string()),
            ));
        }
        if can.contains(&A::Reply) {
            bar = bar.push(action(
                ui::Icon::Reply,
                "Reply",
                Message::ReplyTo(id.to_string(), quote_of(message)),
            ));
        }
        if can.contains(&A::Forward) {
            bar = bar.push(action(
                ui::Icon::Forward,
                "Forward",
                Message::ForwardStart(id.to_string()),
            ));
        }
        if can.contains(&A::Pins) {
            bar = bar.push(action(ui::Icon::Pin, "Pin", Message::Pin(id.to_string(), true)));
        }
        if mine && can.contains(&A::Edit) && matches!(message.kind, MessageKind::Text) {
            bar = bar.push(action(
                ui::Icon::Pencil,
                "Edit",
                Message::MeshEdit(id.to_string(), message.body.clone()),
            ));
        }
        if mine && can.contains(&A::DeleteForEveryone) {
            bar = bar.push(action(
                ui::Icon::Trash,
                "Delete for everyone",
                Message::MeshDelete(id.to_string(), true),
            ));
        } else if can.contains(&A::Delete) {
            bar = bar.push(action(
                ui::Icon::Trash,
                "Delete here",
                Message::MeshDelete(id.to_string(), false),
            ));
        }
    }
    if message.sender_network == Network::Mesh {
        if editable {
            bar = bar.push(action(ui::Icon::Pencil, "Edit", Message::MeshEdit(id.to_string(), message.body.clone())));
        }
        // A channel has no "here": a line goes for everyone, ours or as an admin.
        let (tip, everyone) = if mine { ("Delete for everyone", true) } else { ("Delete here", false) };
        if mine || !channel {
            bar = bar.push(action(ui::Icon::Trash, tip, Message::MeshDelete(id.to_string(), everyone)));
        }
    }
    container(bar)
    .padding(2)
    .style({
        let radius = l.rounding;
        move |_| container::Style {
            background: Some(fill.into()),
            border: iced::border::rounded(radius).color(edge).width(1),
            ..container::Style::default()
        }
    })
    .into()
}

/// WhatsApp's quick reactions; picking the one you already used takes it back.
const QUICK_REACTIONS: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "🙏"];

fn quick_reactions<'a>(message: &TimelineMessage, id: &str, p: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    // WhatsApp reports ❤ without the emoji variation selector; compare without it.
    let bare = |e: &str| e.trim_end_matches('\u{fe0f}').to_string();
    let mine = message.reactions.iter().find(|r| r.by_me).map(|r| bare(&r.key));
    let mut strip = row![].spacing(2);
    for emoji in QUICK_REACTIONS {
        let again = mine.as_deref() == Some(bare(emoji).as_str());
        strip = strip.push(
            button(text(emoji).size(ui::T_XL))
                .on_press(Message::React { id: id.to_string(), emoji: if again { String::new() } else { emoji.to_string() } })
                .padding([2, 6])
                .style(flat_button_style(p, l)),
        );
    }
    strip.into()
}

/// Splits a message into `(is_code, text)` parts at ``` fences; a fence's
/// first line is dropped when it's a language tag. An unclosed fence is code
/// to the end, like most renderers do.
fn split_fences(body: &str) -> Vec<(bool, &str)> {
    body.split("```")
        .enumerate()
        .filter_map(|(i, part)| {
            let is_code = i % 2 == 1;
            let part = if is_code {
                match part.split_once('\n') {
                    Some((first, rest)) if !first.trim().contains(' ') => rest,
                    _ => part,
                }
            } else {
                part
            };
            let part = part.trim_matches('\n');
            (!part.trim().is_empty()).then_some((is_code, part))
        })
        .collect()
}

/// Splits text into (is_link, slice) runs: `http(s)://…` tokens at a word
/// boundary are links, everything else is plain. Trailing punctuation
/// (`.`, `)`, `,`…) stays out of the link so "see https://x.com." works.
fn link_segments(s: &str) -> Vec<(bool, &str)> {
    let mut segs = Vec::new();
    let (mut text_start, mut prev_ws) = (0usize, true);
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if prev_ws && (s[i..].starts_with("http://") || s[i..].starts_with("https://")) {
            let rel = s[i..].find(char::is_whitespace).unwrap_or(s.len() - i);
            let url = s[i..i + rel].trim_end_matches([',', '.', '!', '?', ')', ']', '}', '>', '"', '\'', ':', ';']);
            let end = i + url.len();
            if text_start < i {
                segs.push((false, &s[text_start..i]));
            }
            segs.push((true, &s[i..end]));
            text_start = end;
            while chars.peek().is_some_and(|&(j, _)| j < end) {
                chars.next();
            }
            prev_ws = false;
            continue;
        }
        prev_ws = c.is_whitespace();
    }
    if text_start < s.len() {
        segs.push((false, &s[text_start..]));
    }
    segs
}

/// Prose with `inline code` spans and clickable links.
fn prose<'a>(body: &'a str, all_mono: bool, color: iced::Color, p: &theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let font = if all_mono { *ui::MONO } else { *ui::SANS };
    let size = if all_mono { 12.0 } else { 14.0 };
    let has_link = body.contains("http://") || body.contains("https://");
    if !body.contains('`') && !has_link {
        return text(body).font(font).size(size).color(color).into();
    }
    let (code_fill, code_fg, link_color) = (p.surface_alt(), p.text_bright(), p.accent());
    let mut spans: Vec<iced::widget::text::Span<'a, String, iced::Font>> = Vec::new();
    for (i, part) in body.split('`').enumerate() {
        if i % 2 == 1 {
            spans.push(
                iced::widget::span(part)
                    .font(*ui::MONO)
                    .size(12)
                    .color(code_fg)
                    .background(code_fill)
                    .border(iced::border::rounded(l.chip_radius()))
                    .padding([1, 5]),
            );
        } else {
            for (is_link, seg) in link_segments(part) {
                let span = iced::widget::span(seg).font(font).size(size);
                spans.push(if is_link {
                    span.color(link_color).underline(true).link(seg.to_string())
                } else {
                    span.color(color)
                });
            }
        }
    }
    iced::widget::rich_text(spans).on_link_click(Message::OpenUrl).into()
}

/// Prose with custom emoji drawn in place of their tokens: words and
/// pictures in a wrapping row (big when the text is only emoji).
fn emoji_prose<'a>(
    body: &'a str,
    inline: &'a [(String, MediaRef)],
    session: &'a Session,
    all_mono: bool,
    color: iced::Color,
    p: &theme::Palette,
) -> Element<'a, Message> {
    let font = if all_mono { *ui::MONO } else { *ui::SANS };
    let size = if all_mono { 12.0 } else { 14.0 };
    // (is_emoji, piece): text between tokens, split into words to wrap.
    let mut pieces: Vec<(Option<&MediaRef>, &str)> = Vec::new();
    let mut rest = body;
    while !rest.is_empty() {
        let next = inline.iter().filter_map(|(t, m)| rest.find(t.as_str()).map(|i| (i, t.len(), m))).min_by_key(|(i, ..)| *i);
        let Some((i, len, media)) = next else {
            pieces.push((None, rest));
            break;
        };
        pieces.push((None, &rest[..i]));
        pieces.push((Some(media), &rest[i..i + len]));
        rest = &rest[i + len..];
    }
    let only_emoji = pieces.iter().all(|(m, s)| m.is_some() || s.trim().is_empty());
    let side = if only_emoji { 44.0 } else { 22.0 };
    let mut out = row![].spacing(0).align_y(iced::Alignment::Center);
    for (media, piece) in pieces {
        match media {
            Some(media) => {
                out = out.push(match drawn_image(session, &media.key()) {
                    Some(image) => Element::from(image.width(side).height(side).content_fit(iced::ContentFit::Contain)),
                    None => text(piece).font(font).size(size).color(p.text_muted()).into(),
                });
            }
            None => {
                for word in piece.split_inclusive(' ') {
                    out = out.push(text(word).font(font).size(size).color(color));
                }
            }
        }
    }
    out.wrap().into()
}

fn code_block<'a>(code: &'a str, p: &theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let (fill, edge) = (p.background(), p.border());
    container(ui::mono(code, 12.0, p.text()))
        .padding([12, 14])
        .max_width(520)
        .style({
            let radius = l.rounding;
            move |_| container::Style {
                background: Some(fill.into()),
                border: iced::border::rounded(radius).color(edge).width(1),
                ..container::Style::default()
            }
        })
        .into()
}

/// An image with a mono caption (`name` · `W×H · size`), scaled to fit 440×320.
fn image_figure<'a>(
    name: &'a str,
    info: &'a aflos_core::ImageInfo,
    session: &'a Session,
    p: &theme::Palette, l: &theme::Layout,
) -> Element<'a, Message> {
    const MAX_W: f32 = 440.0;
    const MAX_H: f32 = 320.0;
    let (w, h) = match (info.width, info.height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => {
            let scale = (MAX_W / w as f32).min(MAX_H / h as f32).min(1.0);
            (w as f32 * scale, h as f32 * scale)
        }
        _ => (MAX_W, 220.0),
    };
    let key = info.media.key();
    let picture: Element<'_, Message> = match drawn_image(session, &key) {
        Some(image) => mouse_area(image.width(w).height(h).content_fit(iced::ContentFit::Contain))
        .on_press(Message::OpenImage(key.clone(), info.full.as_ref().map(MediaRef::key)))
        .interaction(iced::mouse::Interaction::Pointer)
        .into(),
        _ => container(ui::mono("loading…", 11.0, p.text_muted()))
            .width(w)
            .height(h)
            .center_x(w)
            .center_y(h)
            .into(),
    };

    let mut details = Vec::new();
    if let (Some(w), Some(h)) = (info.width, info.height) {
        details.push(format!("{w}×{h}"));
    }
    if let Some(size) = info.size {
        details.push(human_size(size));
    }
    let caption_fill = p.panel_dim();
    let caption = container(
        row![
            ui::mono(name, 11.0, p.text_muted()).width(Length::Fill),
            ui::mono(details.join(" · "), 11.0, p.text_muted()),
        ]
        .spacing(10),
    )
    .padding([6, 10])
    .width(w)
    .style(move |_| container::Style {
        background: Some(caption_fill.into()),
        ..container::Style::default()
    });

    let edge = p.border_ctrl();
    container(column![picture, caption])
        .clip(true)
        .style({
            let radius = l.rounding;
            move |_| container::Style {
                border: iced::border::rounded(radius).color(edge).width(1),
                ..container::Style::default()
            }
        })
        .into()
}

/// A video as its preview with a ▶ on it; click to play it in your video
/// player. ponytail: the preview is WhatsApp's tiny one, so it's soft.
fn video_figure<'a>(
    info: &'a aflos_core::FileInfo,
    poster: &'a aflos_core::ImageInfo,
    session: &'a Session,
    p: &'a theme::Palette, l: &theme::Layout,
) -> Element<'a, Message> {
    const MAX: f32 = 320.0;
    let (w, h) = match (poster.width, poster.height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => {
            let scale = (MAX / w as f32).min(MAX / h as f32).min(1.0);
            (w as f32 * scale, h as f32 * scale)
        }
        _ => (MAX, 180.0),
    };
    let (fill, edge, badge_fill) = (p.panel_dim(), p.border_ctrl(), theme::alpha(p.background(), 0.75));
    let picture: Element<'a, Message> = match session.images.get(&poster.media.key()) {
        Some(Some(handle)) => iced::widget::image(handle.clone()).width(w).height(h).content_fit(iced::ContentFit::Cover).into(),
        _ => Space::new().width(w).height(h).into(),
    };
    let badge = container(ui::mono("▶", 20.0, p.text_bright())).padding([8, 14]).style(move |_| container::Style {
        background: Some(badge_fill.into()),
        border: iced::border::rounded(24),
        ..container::Style::default()
    });
    let mut details = Vec::new();
    if let Some(secs) = info.duration {
        details.push(format!("{}:{:02}", secs as u64 / 60, secs as u64 % 60));
    }
    if let Some(size) = info.size {
        details.push(human_size(size));
    }
    let caption = container(
        row![ui::mono("video · click to play", 11.0, p.text_muted()).width(Length::Fill), ui::mono(details.join(" · "), 11.0, p.text_muted())]
            .spacing(10),
    )
    .padding([6, 10])
    .width(w);
    let url = info.media.web_url().unwrap_or_default().to_string();
    mouse_area(
        container(column![stack![picture, container(badge).width(w).height(h).center_x(w).center_y(h)], caption])
            .clip(true)
            .style({
                let radius = l.rounding;
                move |_| container::Style {
                    background: Some(fill.into()),
                    border: iced::border::rounded(radius).color(edge).width(1),
                    ..container::Style::default()
                }
            }),
    )
    .on_press(Message::OpenMedia(url))
    .interaction(iced::mouse::Interaction::Pointer)
    .into()
}

/// A voice note played inside Aflos: ▶/⏸, a text waveform (click a bar to
/// jump there) and the time.
fn voice_player<'a>(info: &'a aflos_core::FileInfo, session: &'a Session, p: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    const BARS: usize = 32;
    const LEVELS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let rate = aflos_core::SAMPLE_RATE as usize;
    let key = info.media.key();
    let total = session
        .voice_pcm
        .get(&key)
        .map(|pcm| pcm.len())
        .unwrap_or_else(|| (info.duration.unwrap_or(0.0) * rate as f64) as usize)
        .max(1);
    let player = session.player.as_ref().filter(|pl| pl.key == key);
    let position = player.map_or(0, Player::position).min(total);
    let glyph = match player {
        Some(pl) if pl.loading => "…",
        Some(pl) if pl.out.is_some() => "⏸",
        _ => "▶",
    };
    let played = position as f32 / total as f32;
    let mut bars = row![];
    for (i, level) in waveform_bars(&info.waveform, BARS).into_iter().enumerate() {
        let at = i as f32 / BARS as f32;
        let color = if at < played { p.accent() } else { p.text_muted() };
        bars = bars.push(
            mouse_area(ui::mono(LEVELS[level as usize * 7 / 100].to_string(), 16.0, color))
                .on_press(Message::VoiceSeek(key.clone(), at))
                .interaction(iced::mouse::Interaction::Pointer),
        );
    }
    let clock = |samples: usize| format!("{}:{:02}", samples / rate / 60, samples / rate % 60);
    let (fill, edge) = (p.surface_alt(), p.border_ctrl());
    container(
        row![
            button(ui::mono(glyph, 14.0, p.accent()))
                .on_press(Message::VoiceToggle(key.clone()))
                .padding([2, 8])
                .style(flat_button_style(p, l)),
            bars,
            ui::mono(format!("{} / {}", clock(position), clock(total)), 11.0, p.text_muted()),
            button(ui::mono(format!("{}×", session.voice_speed), 11.0, p.text()))
                .on_press(Message::VoiceSpeed)
                .padding([2, 6])
                .style(flat_button_style(p, l)),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center),
    )
    .padding([6, 10])
    .style({
        let radius = l.rounding;
        move |_| container::Style {
            background: Some(fill.into()),
            border: iced::border::rounded(radius).color(edge).width(1),
            ..container::Style::default()
        }
    })
    .into()
}

/// A waveform (0–100 each) squeezed or stretched to `bars` levels (0–100),
/// keeping each span's peak; flat when there's none.
fn waveform_bars(wave: &[u8], bars: usize) -> Vec<u8> {
    (0..bars)
        .map(|i| {
            if wave.is_empty() {
                return 30;
            }
            let start = i * wave.len() / bars;
            let end = ((i + 1) * wave.len() / bars).max(start + 1).min(wave.len());
            wave[start..end].iter().copied().max().unwrap_or(0).min(100)
        })
        .collect()
}

/// Keeps a filename to its basename and safe characters, so a crafted name
/// can't escape the temp directory.
fn safe_filename(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cleaned: String = base
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') { c } else { '_' })
        .collect();
    let cleaned = cleaned.trim_matches(['.', ' ']).to_string();
    if cleaned.is_empty() { "aflos-file".to_string() } else { cleaned }
}

/// A video / voice note / document as a clickable card; opening it downloads
/// the file through the hidden client and hands it to the OS player/viewer.
fn file_figure<'a>(info: &'a aflos_core::FileInfo, p: &theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let url = info.media.web_url().unwrap_or_default().to_string();
    let size = info.size.map(|s| format!(" · {}", human_size(s))).unwrap_or_default();
    let (surface, edge) = (p.surface_alt(), p.border_ctrl());
    let label = row![
        ui::icon(ui::Icon::Paperclip, 16.0, p.accent()),
        column![
            ui::sans(&info.name, ui::T_UI, Weight::Semibold, p.text_bright()),
            ui::mono(format!("{}{size} · Click to open", info.kind), 11.0, p.text_muted()),
        ]
        .spacing(2),
    ]
    .spacing(10)
    .align_y(iced::Alignment::Center);
    button(label)
        .on_press(Message::OpenMedia(url))
        .padding([8, 12])
        .style({
            let radius = l.rounding;
            move |_, status| button::Style {
                background: Some(if matches!(status, button::Status::Hovered) { edge } else { surface }.into()),
                border: iced::border::rounded(radius).color(edge).width(1),
                ..button::Style::default()
            }
        })
        .into()
}

fn human_size(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / (1 << 20) as f64),
        b if b >= 1 << 10 => format!("{} KB", b >> 10),
        b => format!("{b} B"),
    }
}

/// "alice is typing…" under the composer.
fn typing_line<'a>(names: &[String], network: Network, p: &theme::Palette) -> Element<'a, Message> {
    let verb = match names.len() {
        0 => return Space::new().into(),
        1 => " is typing…",
        _ => " are typing…",
    };
    let who = if names.len() > 3 {
        "several people".to_string()
    } else {
        names.join(", ")
    };
    // The "…" pulses while it shows.
    let (m, now) = motion::clock();
    let dots = theme::alpha(p.text_muted(), motion::pulse(&m.layers, now));
    let verb = verb.trim_end_matches('…');
    row![ui::mono(who, 11.0, net_color(network, p)), ui::mono(verb, 11.0, p.text_muted()), ui::mono("…", 11.0, dots)].into()
}

fn day_label(day: chrono::NaiveDate) -> String {
    let today = Local::now().date_naive();
    if day == today {
        "Today".to_string()
    } else if today.pred_opt() == Some(day) {
        "Yesterday".to_string()
    } else {
        day.format("%A, %-d %B %Y").to_string()
    }
}

fn verification_banner<'a>(
    prompt: &'a VerificationPrompt,
    palette: &'a theme::Palette, l: &theme::Layout,
) -> Element<'a, Message> {
    let content: Element<'_, Message> = match &prompt.stage {
        VerifyStage::Requested => column![
            text(format!("Verification request from {}", prompt.user_id))
                .size(14)
                .color(palette.text()),
            row![
                ui::primary_button(text("Accept").size(ui::T_UI), None, palette, l)
                    .on_press(Message::AcceptVerification)
                    .padding(8),
                ui::danger_button(text("Decline").size(ui::T_UI), None, palette, l)
                    .on_press(Message::CancelVerification)
                    .padding(8),
            ]
            .spacing(8),
        ]
        .spacing(8)
        .into(),
        VerifyStage::Accepted => column![
            text("Verification accepted — waiting for the other device...")
                .size(14)
                .color(palette.text()),
            button(text("Cancel").size(ui::T_UI)).style(flat_button_style(palette, l))
                .on_press(Message::CancelVerification)
                .padding(8),
        ]
        .spacing(8)
        .into(),
        VerifyStage::Emojis(emojis) => {
            let emoji_row = emojis.iter().fold(row![].spacing(12), |r, emoji| {
                r.push(
                    column![
                        text(emoji.symbol.clone()).size(28),
                        text(emoji.description.clone())
                            .size(11)
                            .color(palette.text_muted()),
                    ]
                    .spacing(2)
                    .align_x(iced::Alignment::Center),
                )
            });
            column![
                text("Compare these emojis with the other device:")
                    .size(14)
                    .color(palette.text()),
                emoji_row,
                row![
                    ui::primary_button(text("They match").size(ui::T_UI), None, palette, l)
                        .on_press(Message::ConfirmVerification)
                        .padding(8),
                    ui::danger_button(text("They don't match").size(ui::T_UI), None, palette, l)
                        .on_press(Message::CancelVerification)
                        .padding(8),
                ]
                .spacing(8),
            ]
            .spacing(10)
            .into()
        }
        VerifyStage::Confirmed => text("Waiting for the other side to confirm...")
            .size(14)
            .color(palette.text())
            .into(),
    };

    let surface = palette.surface();
    let border_color = palette.border();
    container(content)
        .padding(12)
        .width(Length::Fill)
        .style({
            let radius = l.rounding;
            move |_theme| container::Style {
                background: Some(surface.into()),
                border: iced::border::rounded(radius).color(border_color).width(1),
                ..container::Style::default()
            }
        })
        .into()
}

/// Pushes the current mic/speaker choice down into the call engine.
/// A device picker's choice: `None` for the system's default.
fn chosen(device: &str) -> Option<String> {
    (device != DEFAULT_DEVICE).then(|| device.to_string())
}

fn apply_audio_devices(session: &Session) {
    let input =
        (session.selected_input != DEFAULT_DEVICE).then(|| session.selected_input.clone());
    let output =
        (session.selected_output != DEFAULT_DEVICE).then(|| session.selected_output.clone());
    if let Some(client) = &session.client {
        client.set_audio_devices(input, output);
    }
}

/// Microphone / speaker pickers for the settings screen.
fn audio_view<'a>(session: &'a Session, palette: &'a theme::Palette) -> Element<'a, Message> {
    let mic = row![
        text("Microphone").size(ui::T_UI).width(Length::Fixed(90.0)).color(palette.text()),
        pick_list(
            session.input_devices.clone(),
            Some(session.selected_input.clone()),
            Message::InputDeviceSelected,
        )
        .padding(6),
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center);

    let speaker = row![
        text("Speaker").size(ui::T_UI).width(Length::Fixed(90.0)).color(palette.text()),
        pick_list(
            session.output_devices.clone(),
            Some(session.selected_output.clone()),
            Message::OutputDeviceSelected,
        )
        .padding(6),
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center);

    column![
        text("Audio").size(14).color(palette.text_muted()),
        mic,
        speaker,
    ]
    .spacing(8)
    .into()
}

/// The settings layout: nav │ page │ (on the Rice page) preview + export.
fn settings_shell<'a>(session: &'a Session, state: &'a App, width: f32) -> Element<'a, Message> {
    let (p, l, x) = (&state.palette, &state.layout, &state.extras);
    let wide = width > theme::WIDE;
    let mut panes = row![
        tile(session, state, Pane::Channels, settings_nav(session, state, p, l), theme::SETTINGS_NAV_W),
        tile(session, state, Pane::Chat, settings_page(session, state, width), 0.0),
    ]
    .spacing(l.gaps_out)
    .height(Length::Fill);
    if session.settings_page == SettingsPage::Accounts {
        panes = panes.push(ui::pane(accounts::panel(state), 1.0, p, l, x.translucent_panes).height(Length::Fill));
    }
    if session.settings_page == SettingsPage::Rice && wide {
        panes = panes.push(
            column![
                ui::pane(rice_preview(p, l), 0.0, p, l, x.translucent_panes).width(Length::Fill),
                ui::pane(rice_export(state), 0.0, p, l, x.translucent_panes)
                    .width(Length::Fill)
                    .height(Length::Fill),
            ]
            .spacing(l.gaps_out)
            .width(theme::PREVIEW_W),
        );
    }
    panes.into()
}

/// The Settings footer: Aflos's version, and checking for (and installing) a newer one.
fn update_footer<'a>(
    updating: &'a Updating,
    p: &'a theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let link = |label: &'a str, press: Message| {
        button(ui::mono(label, 11.0, p.accent()))
            .on_press(press)
            .padding([2, 0])
            .style(button::text)
    };
    let line: Element<'a, Message> = match updating {
        Updating::Idle => link("Check for updates", Message::CheckUpdate(true)).into(),
        Updating::Checking => ui::mono("Checking…", 11.0, p.text_muted()).into(),
        Updating::UpToDate => column![
            ui::mono("You have the newest.", 11.0, p.success()),
            link("Check again", Message::CheckUpdate(true))
        ]
        .into(),
        Updating::Available(release) => {
            let label = ui::sans(
                format!("Update to {}", release.version),
                ui::T_UI,
                Weight::Semibold,
                p.accent_text(),
            );
            column![
                ui::mono(
                    format!("Aflos {} is out.", release.version),
                    11.0,
                    p.text_bright()
                ),
                ui::primary_button(label, Some(Message::InstallUpdate), p, l).padding([6, 12]),
                ui::mono("Aflos restarts to finish.", 11.0, p.text_muted()),
            ]
            .spacing(6)
            .into()
        }
        Updating::Installing(version) => {
            ui::mono(format!("Installing {version}…"), 11.0, p.text_muted()).into()
        }
        Updating::Failed(err) => column![
            text(format!("Update failed: {err}"))
                .size(11)
                .color(p.danger()),
            link("Try again", Message::CheckUpdate(true)),
        ]
        .spacing(2)
        .into(),
    };
    column![
        ui::mono(
            concat!(
                "aflos ",
                env!("CARGO_PKG_VERSION"),
                "\niced · matrix-rust-sdk"
            ),
            11.0,
            p.text_muted()
        ),
        line
    ]
    .spacing(6)
    .padding(10)
    .into()
}

fn settings_nav<'a>(
    session: &'a Session,
    state: &'a App,
    p: &'a theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let item = |label: &'static str, page: SettingsPage| -> Element<'a, Message> {
        let active = session.settings_page == page;
        let bar = if active {
            p.accent()
        } else {
            iced::Color::TRANSPARENT
        };
        let color = if active { p.text_bright() } else { p.text() };
        let weight = if active {
            Weight::Semibold
        } else {
            Weight::Normal
        };
        ui::row_button(
            row![
                ui::swatch(bar, 2.0, 18.0, 1.0),
                ui::sans(label, 14.0, weight, color)
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
            Message::OpenSettings(page),
            active,
            p,
            l,
        )
        .padding(iced::Padding { top: 6.0, right: 8.0, bottom: 6.0, left: 0.0 })
        .into()
    };
    column![
        button(
            row![
                ui::mono("← back", 12.0, p.text_muted()).width(Length::Fill),
                ui::outline_chip(ui::mono("Esc", 11.0, p.text_muted()), p, l),
            ]
            .align_y(iced::Alignment::Center),
        )
        .on_press(Message::ToggleSettings)
        .padding([6, 8])
        .style(flat_button_style(p, l)),
        ui::section("user", p),
        item("Accounts", SettingsPage::Accounts),
        item("Integrations", SettingsPage::Integrations),
        button(ui::sans("Friends", 14.0, Weight::Normal, p.text()))
            .on_press(Message::OpenAddFriend)
            .width(Length::Fill)
            .padding([7, 10])
            .style(flat_button_style(p, l)),
        item("Privacy & E2EE", SettingsPage::Privacy),
        ui::section("app", p),
        item("Rice", SettingsPage::Rice),
        item("Keybinds", SettingsPage::Keybinds),
        item("Voice & audio", SettingsPage::Voice),
        item("Sounds", SettingsPage::Sounds),
        Space::new().height(Length::Fill),
        update_footer(&state.update, p, l),
    ]
    .spacing(2)
    .padding([14, 10])
    .height(Length::Fill)
    .into()
}

fn settings_page<'a>(session: &'a Session, state: &'a App, width: f32) -> Element<'a, Message> {
    let l = &state.layout;
    let p = &state.palette;
    let page: Element<'a, Message> = match session.settings_page {
        SettingsPage::Rice => rice_page(state),
        SettingsPage::Accounts => accounts::page(state, if width > 1300.0 { 4 } else { 2 }),
        SettingsPage::Integrations => integrations::page::page(state),
        SettingsPage::Privacy => column![
            page_header("Privacy & E2EE", "Your message keys, backed up so they follow you.", p),
            ui::switch_row(
                "Hide my IP",
                "Everyone reaches you through a relay, friends too. Calls get slower (about a third of a second more delay in South Africa). \
                 Off, only friends get a direct connection; nobody else can learn your IP address.",
                state.mesh.hide_ip,
                Some(Message::MeshHideIp(!state.mesh.hide_ip)),
                p,
            ),
            ui::switch_row(
                "Link previews",
                "When you send a link in an Aflos chat, your device fetches a preview of it and sends it with the message, encrypted. \
                 The site sees your IP address and that someone opened the link, as when you open it yourself. \
                 People you send it to never contact the site. Off, nothing is fetched.",
                state.mesh.link_previews,
                Some(Message::MeshLinkPreviews(!state.mesh.link_previews)),
                p,
            ),
            backup_view(&session.backup, p, l),
        ]
        .spacing(20)
        .into(),
        SettingsPage::Voice => voice_page(session, &state.mesh, p, l),
        SettingsPage::Sounds => sounds_page(&state.sounds, state.mesh.profile.autoplay, p, l),
        SettingsPage::Keybinds => keybinds_page(p, l),
    };
    scrollable(container(page).padding([24, 28]).width(Length::Fill))
        .height(Length::Fill)
        .into()
}

fn page_header<'a>(title: &'a str, sub: &'a str, p: &theme::Palette) -> Element<'a, Message> {
    column![
        ui::sans(title, ui::T_2XL, Weight::Semibold, p.text_bright()),
        text(sub).size(14).color(p.text_muted()),
    ]
    .spacing(4)
    .into()
}

/// A mono uppercase heading for a settings section.
fn heading<'a>(label: impl Into<String>, p: &theme::Palette) -> Element<'a, Message> {
    ui::mono(label.into().to_uppercase(), 12.0, p.text_muted()).into()
}

fn rice_page<'a>(state: &'a App) -> Element<'a, Message> {
    let (p, l) = (&state.palette, &state.layout);
    let choice = state.theme_choice.as_str();
    let is_preset = choice != theme::RICE && choice != theme::CUSTOM;
    let source = match choice {
        theme::RICE => "rice",
        theme::CUSTOM => "toml",
        _ => "preset",
    };

    let rice_meta = if theme::colors_conf_path().exists() {
        (format!("● watching · reloaded {}", state.theme_reloaded), p.success())
    } else {
        ("not found · using defaults".to_string(), p.warning())
    };
    let toml_meta = if theme_path().exists() {
        ("hand-edited".to_string(), p.text_muted())
    } else {
        ("not found · using defaults".to_string(), p.warning())
    };
    let first_preset = theme::presets()[0].0.to_string();
    let sources = column![
        source_card(
            "Follow my rice",
            theme::colors_conf_path().display().to_string(),
            rice_meta,
            choice == theme::RICE,
            Message::ThemeChosen(theme::RICE.to_string()),
            p,
            l,
        ),
        source_card(
            "Built-in preset",
            theme::presets().iter().map(|(n, _)| *n).collect::<Vec<_>>().join(" · "),
            (format!("{} presets", theme::presets().len()), p.text_muted()),
            is_preset,
            Message::ThemeChosen(if is_preset { choice.to_string() } else { first_preset }),
            p,
            l,
        ),
        source_card(
            "Custom theme.toml",
            theme_path().display().to_string(),
            toml_meta,
            choice == theme::CUSTOM,
            Message::ThemeChosen(theme::CUSTOM.to_string()),
            p,
            l,
        ),
    ]
    .spacing(8);
    let mut source_section = column![heading("theme source", p), sources].spacing(8);
    if is_preset {
        let chips = theme::presets().into_iter().map(|(name, _)| (name, choice == name, Message::ThemeChosen(name.to_string())));
        source_section = source_section.push(ui::segmented(chips, p, l));
    }

    // Base tokens use the rice's names when following it.
    let rice_keys = choice == theme::RICE;
    let base = [
        ("$bg2", "background", p.background(), "Gaps / window background, inputs, code blocks"),
        ("$bg1", "surface", p.surface(), "Pane background"),
        ("$surface", "surface_alt", p.surface_alt(), "Selected rows, chips, active space tile"),
        ("$accent", "accent", p.accent(), "Focused pane border, active indicators, primary buttons"),
        ("$text", "text", p.text(), "Body text"),
    ];
    // Custom theme: click a color to edit it.
    let editable = choice == theme::CUSTOM;
    let edit_msg = |key: &'static str| editable.then_some(Message::EditColor(Some(key)));
    let editor = |key: &str, derived: bool| -> Option<Element<'a, Message>> {
        state.color_edit.as_ref().filter(|e| e.key == key).map(|e| color_editor(e, derived, p, l))
    };
    let mut table = column![];
    for (rice_key, field, color, used_for) in base {
        let key = if rice_keys { rice_key } else { field };
        table = table.push(token_row(key.to_string(), color, used_for.to_string(), source, net_color(Network::Matrix, p), edit_msg(field), p));
        if let Some(open) = editor(field, false) {
            table = table.push(open);
        }
    }
    let muted_contrast = theme::contrast(p.text_muted(), p.surface_alt());
    let derived = [
        ("text_bright", &p.text_bright, p.text_bright(), "Names, headings, active labels".to_string()),
        ("text_muted", &p.text_muted, p.text_muted(), format!("Timestamps, hints · {muted_contrast:.1}:1 on surface_alt")),
        ("accent_text", &p.accent_text, p.accent_text(), "Text on accent fills".to_string()),
        ("border", &p.border, p.border(), "Unfocused pane borders, separators".to_string()),
        ("border_ctrl", &p.border_ctrl, p.border_ctrl(), "Input and chip borders".to_string()),
        ("panel_dim", &p.panel_dim, p.panel_dim(), "User panel and footer strips".to_string()),
    ];
    for (key, set, color, used_for) in derived {
        let (tag, tag_color) = if set.is_some() { ("set", p.text_muted()) } else { ("derived", p.warning()) };
        table = table.push(token_row(key.to_string(), color, used_for, tag, tag_color, edit_msg(key), p));
        if let Some(open) = editor(key, true) {
            table = table.push(open);
        }
    }
    let edge = p.border();
    let tokens = column![
        heading(
            match choice {
                theme::RICE => "tokens — read from colors.conf".to_string(),
                theme::CUSTOM => "tokens — read from theme.toml".to_string(),
                _ => format!("tokens — {choice}"),
            },
            p,
        ),
        container(table).style({
            let radius = l.rounding;
            move |_| container::Style {
                border: iced::border::rounded(radius).color(edge).width(1),
                ..container::Style::default()
            }
        }),
        text(if editable {
            "Click a color to change it; theme.toml is saved as you go. Derived colors follow the base ones until you set them."
        } else {
            "Muted text is derived and nudged until it reaches 4.5:1 contrast, so a dark rice never turns into unreadable grey."
        })
        .size(12)
        .color(p.text_muted()),
    ]
    .spacing(8);

    let knobs = row![
        knob("gaps_in", l.gaps_in, 24.0, p, l),
        knob("gaps_out", l.gaps_out, 24.0, p, l),
        knob("border_size", l.border_size, 8.0, p, l),
        knob("rounding", l.rounding, 20.0, p, l),
    ]
    .spacing(8);
    let densities = theme::Density::ALL.into_iter().map(|d| (d.label(), state.density == d, Message::DensityChosen(d)));
    let layout = column![
        heading(
            if state.layout_from_hyprland {
                "layout — mirrors hyprland.conf"
            } else {
                "layout — defaults (layout_from_hyprland = false)"
            },
            p,
        ),
        knobs,
        ui::setting_line("Message density", state.density.hint(), ui::segmented(densities, p, l), p),
    ]
    .spacing(10);

    let x = &state.extras;
    let extras = column![
        heading("extras", p),
        background_rows(state, p, l),
        ui::switch_row(
            "Translucent panes",
            "Panes at 92% opacity so Hyprland's blur shows through",
            x.translucent_panes,
            Some(Message::ToggleExtra(Extra::Translucent)),
            p
        ),
        ui::switch_row(
            "Show platform tags",
            "mx / dc next to names, so you always know where a message goes",
            x.show_network_tags,
            Some(Message::ToggleExtra(Extra::Tags)),
            p
        ),
        ui::switch_row(
            "Plain-text mode",
            "No image downloads or previews: just text, links and code",
            x.plain_text_mode,
            Some(Message::ToggleExtra(Extra::PlainText)),
            p
        ),
        ui::switch_row(
            "Message bubbles",
            "Yours on the right, theirs on the left, as in WhatsApp (not in irc density)",
            x.bubbles,
            Some(Message::ToggleExtra(Extra::Bubbles)),
            p
        ),
    ]
    .spacing(2);
    let extras = if x.bubbles {
        extras.push(bubble_rows(state, p, l))
    } else {
        extras
    };

    column![
        page_header(
            "Rice",
            "Aflos wears your desktop. Change your theme once, every pane follows.",
            p
        ),
        source_section,
        tokens,
        layout,
        motion_rows(state, p, l),
        extras,
    ]
    .spacing(20)
    .into()
}

/// The Rice page's bubble colours (ours, theirs) and opacity.
fn bubble_rows<'a>(
    state: &'a App,
    p: &'a theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let x = &state.extras;
    let picker = |mine: bool, now: theme::BubbleColor| {
        let colors = theme::BubbleColor::ALL.into_iter().map(move |c| (c.label(), now == c, Message::BubbleColorChosen(mine, c)));
        ui::segmented(colors, p, l)
    };
    let line = |title: &'a str, sub: String, control: Element<'a, Message>| ui::setting_line(title, sub, control, p);
    let opacity = slider(10.0..=100.0, f32::from(x.bubble_opacity), |v| {
        Message::BubbleOpacity(v.round() as u8)
    })
    .step(5.0_f32)
    .on_release(Message::ExtrasSaved)
    .width(200);
    column![
        line(
            "Your bubbles",
            "theme: your accent · network: the network's colour".into(),
            picker(true, x.bubble_mine)
        ),
        line(
            "Their bubbles",
            "theme: the panes' second colour".into(),
            picker(false, x.bubble_theirs)
        ),
        line(
            "Bubble opacity",
            format!("{}%", x.bubble_opacity),
            opacity.into()
        ),
    ]
    .into()
}

/// The Rice page's motion: the master switch, hyprland.conf, speed, groups.
fn motion_rows<'a>(state: &'a App, p: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let x = &state.extras;
    let on = x.motion;
    let when_on = |extra: Extra| on.then_some(Message::ToggleExtra(extra));
    let follow_sub = if state.motion_conf.is_some() {
        "Use your animations {} curves and speeds"
    } else {
        "Not running Hyprland: the Aflos timings are used"
    };
    let follow = (on && state.motion_conf.is_some()).then_some(Message::ToggleExtra(Extra::MotionFollow));
    let speed = slider(25.0..=200.0, f32::from(x.motion_speed), |v| Message::MotionSpeed(v.round() as u8))
        .step(5.0_f32)
        .on_release(Message::ExtrasSaved)
        .width(200);
    let replay = button(ui::mono("replay", 12.0, p.text())).on_press_maybe(on.then_some(Message::OpenCreate)).padding([6, 10]).style(flat_button_style(p, l));
    column![
        heading("motion", p),
        ui::switch_row("Motion", "Panes pop in, spaces slide, borders fade, like Hyprland", on, Some(Message::ToggleExtra(Extra::Motion)), p),
        ui::switch_row("Follow hyprland.conf", follow_sub, x.motion_from_hyprland, follow, p),
        ui::setting_line("Speed", format!("{}% of each animation's length", x.motion_speed), speed, p),
        ui::switch_row("Windows", "Dialogs, menus and side panes", x.motion_windows, when_on(Extra::MotionWindows), p),
        ui::switch_row("Workspaces", "Switching space or server slides", x.motion_workspaces, when_on(Extra::MotionWorkspaces), p),
        ui::switch_row("Borders", "The focused pane's border fades in", x.motion_border, when_on(Extra::MotionBorder), p),
        ui::switch_row("Fades", "Scrims, hover bars and toasts", x.motion_fade, when_on(Extra::MotionFade), p),
        ui::setting_line("Preview", "Pops a dialog with these settings", replay, p),
    ]
    .spacing(2)
    .into()
}

/// The Rice page's background: which animation, and a picture behind it all.
fn background_rows<'a>(state: &'a App, p: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let x = &state.extras;
    let animations = std::iter::once(("off", !x.digital_rain, Message::AnimationChosen(None)))
        .chain(theme::Animation::ALL.into_iter().map(|a| (a.label(), x.digital_rain && x.animation == a, Message::AnimationChosen(Some(a)))));
    let picker = ui::segmented(animations, p, l);
    let image_name = state.background.as_ref().and_then(|(path, _)| path.file_name()).map(|n| n.to_string_lossy().into_owned());
    let mut image_actions = row![button(ui::mono("choose…", 12.0, p.text())).on_press(Message::PickBackground).padding([6, 10]).style(flat_button_style(p, l))].spacing(4);
    if image_name.is_some() {
        image_actions = image_actions.push(button(ui::mono("remove", 12.0, p.text())).on_press(Message::ClearBackground).padding([6, 10]).style(flat_button_style(p, l)));
    }
    let line = |title: &'a str, sub: String, control: Element<'a, Message>| ui::setting_line(title, sub, control, p);
    column![
        line("Background", "Behind the panes, drawn in your accent and muted text".into(), picker),
        line(
            "Background image",
            image_name.map_or("None · shows in the gaps, and faintly through translucent panes".into(), |n| format!("{n} · shows in the gaps, and faintly through translucent panes")),
            image_actions.into(),
        ),
    ]
    .into()
}

/// A radio card for the theme source.
fn source_card<'a>(
    title: &'a str,
    path: String,
    (meta, meta_color): (String, iced::Color),
    on: bool,
    msg: Message,
    p: &theme::Palette, l: &theme::Layout,
) -> Element<'a, Message> {
    let edge = if on { p.accent() } else { p.border_ctrl() };
    let fill = if on { theme::mix(p.surface(), p.surface_alt(), 0.5) } else { iced::Color::TRANSPARENT };
    let dot = if on { p.accent() } else { iced::Color::TRANSPARENT };
    let radio = container(ui::swatch(dot, 6.0, 6.0, 3.0))
        .center_x(16)
        .center_y(16)
        .style({
            let radius = l.rounding;
            move |_| container::Style {
                border: iced::border::rounded(radius).color(edge).width(2),
                ..container::Style::default()
            }
        });
    button(
        row![
            radio,
            column![
                ui::sans(title, 14.0, Weight::Medium, p.text_bright()),
                ui::mono(path, 12.0, p.text_muted()),
            ]
            .spacing(2)
            .width(Length::Fill),
            ui::mono(meta, 11.0, meta_color),
        ]
        .spacing(12)
        .align_y(iced::Alignment::Center),
    )
    .on_press(msg)
    .width(Length::Fill)
    .padding([12, 14])
    .style({
        let radius = l.rounding;
        move |_, _| button::Style {
            background: Some(fill.into()),
            border: iced::border::rounded(radius).color(edge).width(1),
            ..button::Style::default()
        }
    })
    .into()
}

fn token_row<'a>(
    key: String,
    color: iced::Color,
    used_for: String,
    tag: &'a str,
    tag_color: iced::Color,
    on_press: Option<Message>,
    p: &theme::Palette,
) -> Element<'a, Message> {
    let edge = p.border_ctrl();
    let chip = container(Space::new()).width(22).height(22).style(move |_| container::Style {
        background: Some(color.into()),
        border: iced::border::rounded(5).color(edge).width(1),
        ..container::Style::default()
    });
    let hover = p.surface_alt();
    let line = button(
        row![
            ui::mono(key, 12.0, p.text_bright()).width(120),
            chip,
            ui::mono(theme::to_hex(color), 12.0, p.text()).width(80),
            text(used_for).size(ui::T_UI).color(p.text_muted()).width(Length::Fill),
            ui::mono(tag, 12.0, tag_color),
        ]
        .spacing(12)
        .align_y(iced::Alignment::Center),
    )
    .on_press_maybe(on_press)
    .width(Length::Fill)
    .padding([8, 14])
    .style(move |_, status| button::Style {
        background: matches!(status, button::Status::Hovered).then_some(hover.into()),
        ..button::Style::default()
    });
    column![ui::hline(p), line].into()
}

/// Hex field and HSL sliders for one theme.toml color.
fn color_editor<'a>(edit: &'a ColorEdit, derived: bool, p: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let [hue, sat, light] = edit.hsl;
    let channel = |label: &'a str, range: std::ops::RangeInclusive<f32>, value: f32, step: f32, shown: String, i: usize| {
        row![
            ui::mono(label, 12.0, p.text_muted()).width(90),
            slider(range, value, move |v| Message::ColorHsl(i, v)).step(step),
            ui::mono(shown, 12.0, p.text()).width(48),
        ]
        .spacing(12)
        .align_y(iced::Alignment::Center)
    };
    let valid = theme::valid_hex(&edit.hex).is_some();
    let mut actions = row![
        text_input("#rrggbb", &edit.hex).style(ui::input_style(p, l)).on_input(Message::ColorHex).font(*ui::MONO).size(ui::T_UI).width(120),
        ui::swatch(theme::from_hsl(edit.hsl), 28.0, 28.0, 6.0),
        ui::mono(if valid { "" } else { "not a #rrggbb color" }, 12.0, p.warning()).width(Length::Fill),
    ]
    .spacing(12)
    .align_y(iced::Alignment::Center);
    if derived {
        actions = actions.push(button(ui::mono("back to derived", 12.0, p.text())).on_press(Message::ColorReset).padding([6, 10]).style(flat_button_style(p, l)));
    }
    actions = actions.push(ui::primary_button(ui::mono("done", 12.0, p.accent_text()), Some(Message::EditColor(None)), p, l));
    let fill = p.background();
    container(
        column![
            actions,
            channel("hue", 0.0..=360.0, hue, 1.0, format!("{hue:.0}°"), 0),
            channel("saturation", 0.0..=1.0, sat, 0.005, format!("{:.0}%", sat * 100.0), 1),
            channel("lightness", 0.0..=1.0, light, 0.005, format!("{:.0}%", light * 100.0), 2),
        ]
        .spacing(8),
    )
    .padding([12, 14])
    .width(Length::Fill)
    .style(move |_| container::Style { background: Some(fill.into()), ..container::Style::default() })
    .into()
}

/// A read-only layout value with a bar showing it against `max`.
fn knob<'a>(key: &'a str, value: f32, max: f32, p: &theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let filled = ((value / max).clamp(0.0, 1.0) * 100.0).round() as u16;
    let (fill, edge, track, accent) = (p.panel_dim(), p.border(), p.surface_alt(), p.accent());
    let bar = container(
        row![
            container(Space::new())
                .width(Length::FillPortion(filled.max(1)))
                .height(4)
                .style(move |_| container::Style {
                    background: Some(accent.into()),
                    border: iced::border::rounded(2),
                    ..container::Style::default()
                }),
            Space::new().width(Length::FillPortion(100 - filled.min(99))),
        ],
    )
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(track.into()),
        border: iced::border::rounded(2),
        ..container::Style::default()
    });
    container(
        column![
            ui::mono(key, 11.0, p.text_muted()),
            row![
                ui::mono_bold(format!("{value}"), ui::T_XL, p.text_bright()),
                ui::mono(" px", 11.0, p.text_muted()),
            ]
            .align_y(iced::Alignment::End),
            bar,
        ]
        .spacing(4),
    )
    .padding([10, 12])
    .width(Length::Fill)
    .style({
        let radius = l.rounding;
        move |_| container::Style {
            background: Some(fill.into()),
            border: iced::border::rounded(radius).color(edge).width(1),
            ..container::Style::default()
        }
    })
    .into()
}

/// One option of a segmented control (density, preset, add-friend mode).
/// A Home filter toggle: a network icon (tooltip = its name), lit when active.
fn filter_chip<'a>(
    filter: Option<Network>,
    icon: ui::Icon,
    label: &'a str,
    color: iced::Color,
    current: Option<Network>,
    p: &'a theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let on = current == filter;
    let (fill, hover, radius) = (if on { p.surface_alt() } else { iced::Color::TRANSPARENT }, p.hover(), l.control_radius());
    let button = button(ui::icon(icon, 16.0, if on { color } else { p.text_muted() }))
        .on_press(Message::HomeFilter(filter))
        .padding([5, 9])
        .style(move |_, status| button::Style {
            background: Some(if !on && status == button::Status::Hovered { hover } else { fill }.into()),
            border: iced::border::rounded(radius),
            ..button::Style::default()
        });
    ui::tip(button, label, iced::widget::tooltip::Position::Bottom, p, l)
}

/// A tiny drawing of the shell in the current colors.
fn rice_preview<'a>(p: &theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let mini = |content: Element<'a, Message>, width: Length, focused: bool| {
        let (fill, edge) = (p.surface(), if focused { p.accent() } else { p.border() });
        container(content)
            .width(width)
            .height(Length::Fill)
            .padding(6)
            .style({
                let radius = l.chip_radius();
                move |_| container::Style {
                    background: Some(fill.into()),
                    border: iced::border::rounded(radius).color(edge).width(1),
                    ..container::Style::default()
                }
            })
    };
    let line = |color: iced::Color, width: f32| ui::swatch(color, width, 5.0, 2.0);
    let (bg, ctrl) = (p.background(), p.border_ctrl());
    let input = container(Space::new()).width(Length::Fill).height(14).style({
        let radius = l.chip_radius();
        move |_| container::Style {
            background: Some(bg.into()),
            border: iced::border::rounded(radius).color(ctrl).width(1),
            ..container::Style::default()
        }
    });
    let window = row![
        mini(column![ui::swatch(p.surface_alt(), 12.0, 12.0, 3.0), ui::swatch(p.accent(), 12.0, 12.0, 3.0)].spacing(4).into(), Length::Fixed(24.0), false),
        mini(column![line(p.border_ctrl(), 40.0), line(p.text(), 30.0), line(p.text_muted(), 36.0)].spacing(5).into(), Length::Fixed(60.0), false),
        mini(
            column![
                line(p.text(), 60.0),
                line(p.border_ctrl(), 100.0),
                line(p.text(), 50.0),
                ui::swatch(p.background(), 110.0, 30.0, 3.0),
                Space::new().height(Length::Fill),
                input,
            ]
            .spacing(6)
            .into(),
            Length::Fill,
            true,
        ),
    ]
    .spacing(5)
    .padding(5)
    .height(190);
    let fill = p.background();
    column![
        ui::mono("LIVE PREVIEW", 11.0, p.text_muted()),
        container(window).style({
            let radius = l.control_radius();
            move |_| container::Style {
                background: Some(fill.into()),
                border: iced::border::rounded(radius),
                ..container::Style::default()
            }
        }),
    ]
    .spacing(10)
    .padding(14)
    .into()
}

fn rice_export<'a>(state: &'a App) -> Element<'a, Message> {
    let (p, l) = (&state.palette, &state.layout);
    let toml = theme::export_toml(
        &state.theme_choice,
        p,
        l,
        state.layout_from_hyprland,
        state.density,
        &state.extras,
    );
    let fill = p.background();
    column![
        ui::mono("THEME.TOML", 11.0, p.text_muted()),
        scrollable(
            container(ui::mono(toml, 11.0, p.text()))
                .padding(12)
                .width(Length::Fill)
                .style({
                    let radius = l.control_radius();
                    move |_| container::Style {
                        background: Some(fill.into()),
                        border: iced::border::rounded(radius),
                        ..container::Style::default()
                    }
                }),
        )
        .height(Length::Fill),
        row![
            ui::primary_button(
                container(ui::sans("Export theme", ui::T_UI, Weight::Semibold, p.accent_text())).center_x(Length::Fill),
                Some(Message::ExportTheme),
                p,
                l,
            )
            .width(Length::Fill),
            ui::not_yet(
                button(container(ui::sans("Share to #rice-showcase", ui::T_UI, Weight::Normal, p.text_muted())).center_x(Length::Fill))
                    .padding([6, 10])
                    .width(Length::Fill)
                    .style(flat_button_style(p, l)),
                "Sharing a theme to a room isn't built yet: paste the exported text.",
                p,
                l,
            ),
        ]
        .spacing(8),
        ui::mono("Export copies it to the clipboard.", 11.0, p.text_muted()),
    ]
    .spacing(10)
    .padding(14)
    .into()
}

fn voice_page<'a>(
    session: &'a Session,
    mesh: &'a mesh_ui::Mesh,
    p: &'a theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let (ptt, gain, prefs) = (mesh.ptt, mesh.input_volume, mesh.audio);
    let discord = match &session.discord_voice {
        Some(theme::DiscordVoice::Url(url)) => format!("The 🎧 button opens {url} for Discord voice."),
        Some(theme::DiscordVoice::Command(cmd)) => format!("The 🎧 button runs `{cmd}` for Discord voice."),
        None => "Set discord_voice_command or discord_voice_url in config.toml to get a 🎧 button for Discord voice.".to_string(),
    };
    column![
        page_header("Voice & audio", "Devices for 1:1 calls, and Discord voice.", p),
        audio_view(session, p),
        ui::setting_line(
            "Input volume in Aflos calls",
            format!("{gain}%"),
            slider(0.0..=200.0, gain as f32, |v| Message::MeshCall(mesh_calls::Msg::Gain(v.round() as u32)))
                .step(5.0_f32)
                .on_release(Message::MeshCall(mesh_calls::Msg::GainSaved)),
            p,
        ),
        audio_processing(mesh, prefs, p, l),
        voice_quality(prefs, p),
        fx_ui::view(mesh, p, l),
        ui::switch_row(
            "Push to talk in calls",
            format!("Hold {} to talk", mesh.keys.ptt),
            ptt,
            Some(Message::MeshCall(mesh_calls::Msg::PttSetting(!ptt))),
            p,
        ),
        hotkeys::settings(&mesh.keys, p, l),
        text(discord).size(ui::T_UI).color(p.text_muted()),
        text("Aflos calls have no echo cancellation yet: use headphones, or an EasyEffects input preset with an echo canceller.")
            .size(ui::T_UI)
            .color(p.text_muted()),
    ]
    .spacing(20)
    .into()
}

/// SPEC-voice-quality: Low to Studio, and what it costs to send.
fn voice_quality<'a>(prefs: mesh_ui::AudioPrefs, p: &'a theme::Palette) -> Element<'a, Message> {
    let labels: Vec<&'static str> = fx_ui::QUALITIES.iter().map(|(l, _, _)| *l).collect();
    let now = fx_ui::QUALITIES
        .iter()
        .find(|(_, q, _)| *q == prefs.quality)
        .copied()
        .unwrap_or(fx_ui::QUALITIES[1]);
    let pick = pick_list(labels, Some(now.0), move |label| {
        let mut next = prefs;
        next.quality = fx_ui::QUALITIES
            .iter()
            .find(|(l, _, _)| *l == label)
            .map_or("standard", |(_, q, _)| q);
        Message::MeshCall(mesh_calls::Msg::Audio(next, true))
    })
    .padding(4);
    ui::setting_line(
        "Voice quality in Aflos calls",
        format!("{} kb/s · about {} kb/s up in a call of 5", now.2, fx_ui::upload(now.2, 5)),
        pick,
        p,
    )
}

/// SPEC-audio A3 to A5: the switches, the sensitivity over the live meter,
/// output volume and the mic test.
fn audio_processing<'a>(
    mesh: &mesh_ui::Mesh,
    prefs: mesh_ui::AudioPrefs,
    p: &'a theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let call = |m: mesh_calls::Msg| Message::MeshCall(m);
    let switch = |label: &'static str, on: bool, set: fn(&mut mesh_ui::AudioPrefs, bool)| {
        let mut next = prefs;
        set(&mut next, !on);
        ui::toggle(label, on, Some(call(mesh_calls::Msg::Audio(next, true))), p, l)
    };
    // The meter: -70 to 0 dBFS, green while the mic goes out.
    let (level, open) = mesh.level.unwrap_or((-90.0, false));
    let fill = ((level + 70.0) / 70.0).clamp(0.0, 1.0);
    let colour = if open { p.success() } else { p.text_muted() };
    let filled = ((fill * 1000.0) as u16).clamp(1, 999);
    let part = |portion: u16, colour: iced::Color| {
        container(text(""))
            .width(Length::FillPortion(portion))
            .height(8)
            .style(move |_| container::Style {
                background: Some(colour.into()),
                ..Default::default()
            })
    };
    let bar = container(row![part(filled, colour), part(1000 - filled, p.surface())]).width(300);
    let meter = row![
        bar,
        text(match mesh.level {
            Some(_) => format!(
                "{level:.0} dBFS · {}",
                if open { "sending" } else { "not sending" }
            ),
            None => "test your mic to see your level".into(),
        })
        .size(12)
        .color(p.text_muted()),
    ]
    .spacing(10)
    .align_y(iced::Alignment::Center);
    let auto = prefs.threshold.is_none();
    let mut manual = prefs;
    manual.threshold = Some(prefs.threshold.unwrap_or(-50.0));
    let mut automatic = prefs;
    automatic.threshold = None;
    let mut sensitivity = row![
        ui::toggle(
            "Automatic input sensitivity",
            auto,
            Some(call(mesh_calls::Msg::Audio(if auto { manual } else { automatic }, true))),
            p,
            l,
        )
    ]
    .spacing(12)
    .align_y(iced::Alignment::Center);
    if let Some(t) = prefs.threshold {
        sensitivity = sensitivity.push(
            slider(-70.0..=0.0, t, move |v| {
                let mut next = prefs;
                next.threshold = Some(v.round());
                call(mesh_calls::Msg::Audio(next, false))
            })
            .on_release(call(mesh_calls::Msg::AudioSaved))
            .width(220),
        );
        sensitivity = sensitivity.push(
            text(format!("send above {t:.0} dBFS"))
                .size(12)
                .color(p.text_muted()),
        );
    }
    let output = ui::setting_line(
        "Output volume in Aflos calls",
        format!("{}%", prefs.output),
        slider(0.0..=200.0, prefs.output as f32, move |v| {
            let mut next = prefs;
            next.output = v.round() as u32;
            call(mesh_calls::Msg::Audio(next, false))
        })
        .step(5.0_f32)
        .on_release(call(mesh_calls::Msg::AudioSaved)),
        p,
    );
    let test = match mesh.mic_test {
        None => row![
            button(text("Test my mic").size(ui::T_UI)).style(flat_button_style(p, l))
                .on_press(call(mesh_calls::Msg::MicTest(Some(false))))
                .padding([4, 10]),
            button(text("Test and hear myself").size(ui::T_UI)).style(flat_button_style(p, l))
                .on_press(call(mesh_calls::Msg::MicTest(Some(true))))
                .padding([4, 10]),
        ],
        Some(_) => row![
            button(text("Stop the test").size(ui::T_UI)).style(flat_button_style(p, l))
                .on_press(call(mesh_calls::Msg::MicTest(None)))
                .padding([4, 10])
        ],
    }
    .spacing(8);
    column![
        switch(
            "Automatic gain: quiet mics brought up to a normal level",
            prefs.gain,
            |a, on| a.gain = on
        ),
        switch("Noise suppression", prefs.noise, |a, on| a.noise = on),
        switch(
            "Echo cancellation: off is fine with headphones",
            prefs.echo,
            |a, on| a.echo = on
        ),
        sensitivity,
        meter,
        test,
        output,
    ]
    .spacing(8)
    .into()
}

fn sounds_page<'a>(settings: &'a sounds::Settings, autoplay: bool, p: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    use sounds::Sound;
    let row_of = |sound: Sound| -> Element<'a, Message> {
        let file = settings.files.get(&sound.key());
        let name = file
            .and_then(|f| std::path::Path::new(f).file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "built-in".into());
        let small = |label: Element<'a, Message>, msg: Message| button(label).on_press(msg).padding([4, 10]).style(flat_button_style(p, l));
        let mut actions = row![
            small(ui::icon_text(ui::Icon::Play, "Play", ui::T_MD, p.text()), Message::SoundTest(sound)),
            small(text("Choose…").size(ui::T_MD).into(), Message::SoundPick(sound))
        ]
        .spacing(4);
        if file.is_some() {
            actions = actions.push(small(text("Reset").size(ui::T_MD).into(), Message::SoundReset(sound)));
        }
        column![
            row![
                text(sound.label()).size(14).color(p.text_bright()).width(Length::FillPortion(3)),
                container(ui::mono(name, 12.0, p.text_muted())).width(Length::FillPortion(2)),
                actions,
            ]
            .spacing(12)
            .padding([6, 0])
            .align_y(iced::Alignment::Center),
            ui::hline(p),
        ]
        .into()
    };
    let kind = |pick: fn(&Sound) -> bool| Sound::ALL.into_iter().filter(pick).collect::<Vec<_>>();
    let group = |title: &'static str, list: &[Sound]| list.iter().fold(column![heading(title, p)].spacing(2), |col, &s| col.push(row_of(s)));
    let volume = row![
        text("Volume").size(14).color(p.text_bright()).width(90),
        slider(0.0..=1.0, settings.volume, Message::SoundVolume).step(0.05_f32).on_release(Message::SoundVolumeSaved),
        container(ui::mono(format!("{:>3}%", (settings.volume * 100.0).round()), 12.0, p.text_muted())).width(48),
    ]
    .spacing(12)
    .align_y(iced::Alignment::Center);
    column![
        page_header("Sounds", "Built-in sounds, or your own: WAV, MP3, OGG or FLAC. Each network rings its own way.", p),
        ui::switch_row("Play sounds", "Message chirps, call rings and voice channel cues", settings.enabled, Some(Message::SoundsEnabled(!settings.enabled)), p),
        volume,
        ui::switch_row(
            "Autoplay profile songs",
            "Play a friend's profile song when you open their profile. Off, it waits for its play button.",
            autoplay,
            Some(Message::Profile(profile_ui::Msg::Autoplay(!autoplay))),
            p
        ),
        // By kind, not by place in the list, so the list can change.
        group("Messages", &kind(|s| matches!(s, Sound::Message(_)))),
        group("Calls", &kind(|s| matches!(s, Sound::Ring(_) | Sound::Ringback))),
        group("Voice channels", &kind(|s| matches!(s, Sound::VoiceJoin | Sound::VoiceLeave))),
    ]
    .spacing(20)
    .into()
}

fn keybinds_page<'a>(p: &theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let mut rows = column![].spacing(2);
    for (keys, what) in [
        ("Alt+1..9", "Switch to space n on the rail"),
        ("Ctrl+K", "Jump to a room or space"),
        ("Esc", "Close settings, dialogs and the jump palette"),
        ("Enter", "Send the message"),
    ] {
        rows = rows.push(
            column![
                row![
                    container(ui::outline_chip(ui::mono(keys, 12.0, p.text_bright()), p, l)).width(140),
                    text(what).size(14).color(p.text()),
                ]
                .spacing(12)
                .padding([8, 0])
                .align_y(iced::Alignment::Center),
                ui::hline(p),
            ],
        );
    }
    column![
        page_header("Keybinds", "Keyboard first. These work everywhere in Aflos.", p),
        rows,
        text("Rebinding isn't supported yet.").size(12).color(p.text_muted()),
    ]
    .spacing(20)
    .into()
}

/// Which network the add-friend input is read as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum FriendMode {
    #[default]
    Auto,
    Matrix,
    Discord,
}

/// What the add-friend input looks like.
#[derive(Debug, Clone, PartialEq)]
enum Detected {
    Empty,
    /// `guessed`: a bare name completed with your homeserver.
    Matrix { id: String, guessed: bool },
    Discord(String),
    Bad(String),
}

/// Reads the add-friend input: `@name:server` is Matrix, a new-style
/// Discord username (`[a-z0-9_.]{2,32}`) is Discord, and the usual mistakes
/// get a specific explanation.
fn detect_friend(query: &str, mode: FriendMode, my_server: &str) -> Detected {
    let v = query.trim();
    if v.is_empty() {
        return Detected::Empty;
    }
    let is_discord = |v: &str| {
        (2..=32).contains(&v.len())
            && v.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.')
    };
    let is_matrix = v.starts_with('@')
        && v.split_once(':').is_some_and(|(local, server)| local.len() > 1 && !server.is_empty())
        && OwnedUserId::try_from(v).is_ok();
    if mode != FriendMode::Discord && is_matrix {
        return Detected::Matrix { id: v.to_string(), guessed: false };
    }
    let lower = v.to_lowercase();
    if mode == FriendMode::Matrix && is_discord(&lower) && !my_server.is_empty() {
        return Detected::Matrix { id: format!("@{lower}:{my_server}"), guessed: true };
    }
    if mode != FriendMode::Matrix && is_discord(&lower) {
        return Detected::Discord(lower);
    }
    if mode != FriendMode::Matrix
        && let Some((_, tag)) = v.rsplit_once('#')
        && tag.len() == 4
        && tag.chars().all(|c| c.is_ascii_digit())
    {
        return Detected::Bad("Discord dropped #1234 tags — use their new username.".to_string());
    }
    if v.starts_with('@') && !v.contains(':') {
        return Detected::Bad(format!("Matrix IDs need a server: {v}:matrix.org"));
    }
    Detected::Bad(format!("Not a {} ID or {} username.", Network::Matrix.spec().name, Network::Discord.spec().name))
}

/// The add-friend dialog's state.
#[derive(Default)]
struct AddFriend {
    mode: FriendMode,
    query: String,
    /// The last profile lookup: (user id, display name if found).
    profile: Option<(String, Option<String>)>,
    pending: Vec<PendingContact>,
    busy: bool,
    /// Last result, and whether it's an error.
    note: Option<(String, bool)>,
}

/// Text input id of the add-friend field, to focus it on open.
const FRIEND_INPUT: &str = "friend";

const DISCORD_REQUESTS_UNSUPPORTED: &str = "mautrix-discord can't send Discord friend requests. Message them in a server you share; the DM shows up here once it's bridged.";

fn load_pending(client: Option<Arc<AflosClient>>) -> Task<Message> {
    let Some(client) = client else { return Task::none() };
    Task::perform(async move { client.pending_contacts().await }, Message::PendingLoaded)
}

/// The add-friend dialog, over the shell.
fn add_friend_view<'a>(
    session: &'a Session,
    dialog: &'a AddFriend,
    p: &'a theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let server = my_server(session);
    let detected = detect_friend(&dialog.query, dialog.mode, &server);
    let (tag, tag_color) = match &detected {
        Detected::Matrix { .. } => (Network::Matrix.tag(), net_color(Network::Matrix, p)),
        Detected::Discord(_) => (Network::Discord.tag(), net_color(Network::Discord, p)),
        _ => ("··", p.text_muted()),
    };
    let (hint, hint_color) = match &detected {
        Detected::Empty => (
            "Start typing — @user:server for Matrix, a plain username for Discord.".to_string(),
            p.text_muted(),
        ),
        Detected::Matrix { id, guessed: true } => (format!("✓ {} · assumed your homeserver — {id}", Network::Matrix.tag()), net_color(Network::Matrix, p)),
        Detected::Matrix { id, .. } => (
            format!("✓ {} user on {}", Network::Matrix.tag(), id.split_once(':').map_or("", |(_, s)| s)),
            net_color(Network::Matrix, p),
        ),
        Detected::Discord(_) => (format!("✓ {} username · via your bridge on {server}", Network::Discord.tag()), net_color(Network::Discord, p)),
        Detected::Bad(why) => (format!("✗ {why}"), p.danger()),
    };
    let edge = match &detected {
        Detected::Bad(_) => p.danger(),
        Detected::Matrix { .. } | Detected::Discord(_) => p.accent(),
        Detected::Empty => p.border_ctrl(),
    };

    let send: Element<'_, Message> = match &detected {
        Detected::Matrix { .. } => ui::primary_button(
            ui::sans(if dialog.busy { "Sending…" } else { "Send DM invite" }, 14.0, Weight::Semibold, p.accent_text()),
            (!dialog.busy).then_some(Message::FriendSend),
            p,
            l,
        )
        .padding([10, 16])
        .into(),
        Detected::Discord(_) => ui::not_yet(
            ui::primary_button(ui::sans("Send friend request", 14.0, Weight::Semibold, p.accent_text()), None, p, l)
                .padding([10, 16]),
            DISCORD_REQUESTS_UNSUPPORTED,
            p,
            l,
        ),
        _ => ui::primary_button(ui::sans("Send", 14.0, Weight::Semibold, p.accent_text()), None, p, l)
            .padding([10, 16])
            .into(),
    };
    let input = text_input("@someone:matrix.org  or  discord_name", &dialog.query)
        .id(iced::widget::Id::new(FRIEND_INPUT))
        .on_input(Message::FriendQuery)
        .on_submit(Message::FriendSend)
        .padding([10.0, l.gap()])
        .size(14)
        .font(*ui::MONO)
        .style(ui::bare_input_style(p, l));
    let fill = p.background();
    let field = container(
        row![
            container(ui::mono_bold(tag, 11.0, tag_color)).width(20),
            input,
            send,
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center),
    )
    .padding(iced::Padding { top: 4.0, right: 4.0, bottom: 4.0, left: 14.0 })
    .style({
        let radius = l.rounding;
        move |_| container::Style {
            background: Some(fill.into()),
            border: iced::border::rounded(radius).color(edge).width(1),
            ..container::Style::default()
        }
    });

    let modes = ui::segmented(
        [(FriendMode::Auto, "auto-detect"), (FriendMode::Matrix, "matrix"), (FriendMode::Discord, "discord")]
            .map(|(mode, label)| (label, dialog.mode == mode, Message::FriendMode(mode))),
        p,
        l,
    );

    let mut col = column![
        row![
            column![
                ui::sans("Add a friend", 20.0, Weight::Semibold, p.text_bright()),
                text("Paste anything — a Matrix ID, a Discord username. Aflos works out where it goes.")
                    .size(14)
                    .color(p.text_muted()),
            ]
            .spacing(4)
            .width(Length::Fill),
        ],
        modes,
        column![
            ui::mono("USER ID OR USERNAME", 11.0, p.text_muted()),
            field,
            ui::mono(hint, 12.0, hint_color),
        ]
        .spacing(8),
    ]
    .spacing(18);

    // Preview card: who this reaches, and from which account.
    let me = session.my_profile.as_ref().map(|m| m.user_id.to_string()).unwrap_or_default();
    let preview = match &detected {
        Detected::Matrix { id, .. } => {
            let name = dialog
                .profile
                .as_ref()
                .filter(|(looked_up, _)| looked_up == id)
                .and_then(|(_, name)| name.clone())
                .unwrap_or_else(|| id.trim_start_matches('@').split(':').next().unwrap_or_default().to_string());
            Some((name, format!("{id}  →  from {me}"), net_color(Network::Matrix, p)))
        }
        Detected::Discord(name) => Some((name.clone(), format!("{name}  →  through your bridge on {server}"), net_color(Network::Discord, p))),
        _ => None,
    };
    if let Some((name, route, color)) = preview {
        let (card, card_edge) = (theme::mix(p.surface(), p.surface_alt(), 0.4), p.border_ctrl());
        col = col.push(
            container(
                row![
                    ui::avatar(&name, None, 40.0, color, p, None),
                    column![
                        ui::sans(name, 14.0, Weight::Semibold, p.text_bright()),
                        ui::mono(route, 12.0, p.text_muted()),
                    ]
                    .spacing(2),
                ]
                .spacing(12)
                .align_y(iced::Alignment::Center),
            )
            .padding([12, 14])
            .width(Length::Fill)
            .style({
                let radius = l.rounding;
                move |_| container::Style {
                    background: Some(card.into()),
                    border: iced::border::rounded(radius).color(card_edge).width(1),
                    ..container::Style::default()
                }
            }),
        );
    }

    let explain = if matches!(detected, Detected::Discord(_)) {
        DISCORD_REQUESTS_UNSUPPORTED
    } else {
        "Matrix has no friend list of its own, so Aflos opens an encrypted DM invite. It's recorded in your account data (m.direct), so it follows you to every device."
    };
    let box_edge = p.border_ctrl();
    col = col.push(
        container(text(explain).size(12).color(p.text_muted()))
            .padding([10, 12])
            .width(Length::Fill)
            .style({
                let radius = l.rounding;
                move |_| container::Style {
                    border: iced::border::rounded(radius).color(box_edge).width(1),
                    ..container::Style::default()
                }
            }),
    );
    if let Some((note, error)) = &dialog.note {
        col = col.push(ui::mono(note, 12.0, if *error { p.danger() } else { p.success() }));
    }

    let mut pending = column![ui::mono(format!("PENDING — {}", dialog.pending.len()), 11.0, p.text_muted())].spacing(6);
    for contact in &dialog.pending {
        let color = net_color(contact.network, p);
        let mut line = row![
            ui::avatar(contact.user_id.localpart(), None, 32.0, color, p, None),
            column![
                ui::mono(contact.user_id.to_string(), ui::T_UI, p.text_bright()),
                text(if contact.incoming { "wants to connect" } else { "invite sent" })
                    .size(11)
                    .color(p.text_muted()),
            ]
            .width(Length::Fill),
            ui::mono(contact.network.tag(), 10.0, color),
        ]
        .spacing(12)
        .align_y(iced::Alignment::Center);
        if contact.incoming {
            line = line
                .push(
                    ui::primary_button(ui::sans("Accept", ui::T_UI, Weight::Semibold, p.accent_text()), Some(Message::PendingAccept(contact.room_id.clone())), p, l),
                )
                .push(
                    button(text("Ignore").size(ui::T_UI))
                        .on_press(Message::PendingIgnore(contact.room_id.clone()))
                        .padding([6, 12])
                        .style(flat_button_style(p, l)),
                );
        } else {
            line = line.push(
                button(text("Cancel").size(ui::T_UI))
                    .on_press(Message::PendingCancel(contact.room_id.clone(), contact.user_id.clone()))
                    .padding([6, 12])
                    .style(flat_button_style(p, l)),
            );
        }
        pending = pending.push(column![container(line).padding([8, 4]), ui::hline(p)]);
    }
    col = col.push(scrollable(pending).height(Length::Fill));

    // Holds a typed name: only its ✕ or Esc closes it.
    ui::modal(col, theme::MODAL_LG, ui::Place::Center, Some(Message::Escape), false, p, l)
}

/// The join-a-Discord-server dialog's state.
#[derive(Default)]
struct JoinServer {
    /// The integration it joins through.
    network: Network,
    link: String,
    /// Waiting on it, for this command's reply.
    busy: bool,
    waiting: Option<u64>,
    /// Last result, and whether it's an error.
    note: Option<(String, bool)>,
}

/// Text input id of the invite field, to focus it on open.
const INVITE_INPUT: &str = "invite";

/// The join-a-Discord-server dialog, over the shell.
/// The "+" menu: each thing you can start, on the networks that are on.
fn create_view<'a>(
    session: &'a Session,
    state: &'a App,
    p: &'a theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let item =
        |icon: ui::Icon, color: iced::Color, title: String, hint: &'a str, press: Vec<Message>| {
            let line = row![
                ui::icon(icon, 20.0, color),
                column![
                    ui::sans(title, 14.0, Weight::Semibold, p.text_bright()),
                    text(hint).size(12).color(p.text_muted())
                ]
                .spacing(2),
            ]
            .spacing(14)
            .align_y(iced::Alignment::Center);
            Element::from(
                ui::row_button(line, Message::Create(press), false, p, l).padding([10, 12]),
            )
        };
    let mesh = net_color(Network::Mesh, p);
    let mut list = column![].spacing(4);
    if state.mesh_node.is_some() {
        let space = state
            .mesh
            .spaces
            .iter()
            .find(|s| Some(&s.id) == session.active_mesh_space.as_ref());
        if let Some(space) =
            space.filter(|s| s.role.as_deref().is_some_and(|r| r != "member") && !s.ended)
        {
            let open = vec![Message::MeshSpace(mesh_spaces::Msg::Quick(Some((
                space.id.clone(),
                String::new(),
            ))))];
            list = list.push(item(
                ui::Icon::Hash,
                mesh,
                format!("New channel in {}", space.name),
                "A text channel in this Space",
                open,
            ));
        }
        // Its name is asked for on Home, under your friends.
        let space = vec![
            Message::ShowFriends(mesh_ui::Tab::Online),
            Message::MeshSpace(mesh_spaces::Msg::NewSpace(true)),
        ];
        list = list.push(item(
            ui::Icon::Plus,
            mesh,
            "New Aflos Space".into(),
            "Your own server: channels, voice, your friends",
            space,
        ));
        let add = vec![Message::ShowFriends(mesh_ui::Tab::Add)];
        list = list.push(item(
            ui::Icon::UserPlus,
            mesh,
            "Add a friend".into(),
            "By their Aflos friend code or ID",
            add,
        ));
    }
    for (_, live, network) in state.integrations.ready() {
        let starts = live.hello.as_ref().is_some_and(|h| {
            h.supports
                .actions
                .contains(&aflos_integration::Action::StartChat)
        });
        if starts && live.state == Some(aflos_integration::State::Online) {
            let name = network.spec().name;
            list = list.push(item(
                ui::Icon::At,
                net_color(network, p),
                format!("New {name} chat"),
                "Message a contact or a number",
                vec![Message::NewChatOpen(network)],
            ));
        }
    }
    for (_, live, network) in state.integrations.ready() {
        let joins = live.hello.as_ref().is_some_and(|h| {
            h.supports
                .actions
                .contains(&aflos_integration::Action::JoinByLink)
        });
        if joins && live.state == Some(aflos_integration::State::Online) {
            list = list.push(item(
                ui::Icon::Plus,
                net_color(network, p),
                format!("Join by invite on {}", network.spec().name),
                "Paste an invite link",
                vec![Message::OpenJoinServer(network)],
            ));
        }
    }
    if session.client.is_some() {
        list = list.push(item(
            ui::Icon::UserPlus,
            net_color(Network::Matrix, p),
            "Add a Matrix friend".into(),
            "By their username",
            vec![Message::OpenAddFriendDialog],
        ));
    }
    let col = column![
        ui::sans("Create or join", 20.0, Weight::Semibold, p.text_bright()),
        list,
    ]
    .spacing(16);
    ui::modal(col, theme::MODAL_SM, ui::Place::Center, Some(Message::Escape), true, p, l)
}

fn join_server_view<'a>(
    dialog: &'a JoinServer,
    engine_up: bool,
    p: &'a theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let ready = engine_up && !dialog.busy && !dialog.link.trim().is_empty();
    let join = ui::primary_button(
        ui::sans(if dialog.busy { "Joining…" } else { "Join" }, 14.0, Weight::Semibold, p.accent_text()),
        ready.then_some(Message::JoinServerSubmit),
        p,
        l,
    )
    .padding([10, 16]);
    let input = text_input("https://…", &dialog.link)
        .id(iced::widget::Id::new(INVITE_INPUT))
        .on_input(Message::JoinServerLink)
        .on_submit(Message::JoinServerSubmit)
        .padding([10.0, l.gap()])
        .size(14)
        .font(*ui::MONO)
        .style(ui::bare_input_style(p, l));
    let (fill, edge) = (p.background(), p.border_ctrl());
    let field = container(
        row![container(ui::mono_bold(dialog.network.tag(), 11.0, net_color(dialog.network, p))).width(20), input, join]
            .spacing(10)
            .align_y(iced::Alignment::Center),
    )
    .padding(iced::Padding { top: 4.0, right: 4.0, bottom: 4.0, left: 14.0 })
    .style({
        let radius = l.rounding;
        move |_| container::Style {
            background: Some(fill.into()),
            border: iced::border::rounded(radius).color(edge).width(1),
            ..container::Style::default()
        }
    });

    let mut col = column![
        row![
            column![
                ui::sans(format!("Join on {}", dialog.network.spec().name), 20.0, Weight::Semibold, p.text_bright()),
                text(format!("Paste an invite link. Aflos accepts it through your {} account.", dialog.network.spec().name))
                    .size(14)
                    .color(p.text_muted()),
            ]
            .spacing(4)
            .width(Length::Fill),
        ],
        column![ui::mono("INVITE LINK", 11.0, p.text_muted()), field].spacing(8),
    ]
    .spacing(18);
    if !engine_up {
        col = col.push(ui::mono("Aflos's Discord client isn't running; see the README.", 12.0, p.danger()));
    }
    if let Some((note, error)) = &dialog.note {
        col = col.push(ui::mono(note, 12.0, if *error { p.danger() } else { p.success() }));
    }

    // Holds a typed invite: only its ✕ or Esc closes it.
    ui::modal(col, theme::MODAL_MD, ui::Place::Center, Some(Message::Escape), false, p, l)
}

/// Secure Backup controls: status, set-up (shows the recovery key once), and
/// restore-with-recovery-key to recover previously-undecryptable messages.
fn backup_view<'a>(backup: &'a BackupUi, palette: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let status_text = match backup.status {
        Some(BackupStatus::Enabled) => "Enabled — your message keys are backed up.",
        Some(BackupStatus::Disabled) => {
            "Not set up. Enabling it stops message keys from being lost across sessions."
        }
        Some(BackupStatus::Incomplete) => {
            "A backup exists, but this device is missing the keys. Restore with your recovery key below."
        }
        Some(BackupStatus::Unknown) | None => "Checking backup status…",
    };

    // Anything but "Disabled" means a backup exists, and the button would replace it.
    let setup_label = if matches!(backup.status, Some(BackupStatus::Disabled)) {
        "Set up Secure Backup"
    } else {
        "Reset Secure Backup (old backup becomes unreadable)"
    };
    let setup_btn: Element<'_, Message> = if backup.busy {
        ui::primary_button(text("Working…").size(ui::T_UI), None, palette, l).padding(8).into()
    } else {
        ui::primary_button(text(setup_label).size(ui::T_UI), None, palette, l)
            .on_press(Message::SetupBackup)
            .padding(8)
            .into()
    };

    let mut col = column![
        text("Secure Backup").size(14).color(palette.text_muted()),
        text(status_text).size(ui::T_UI).color(palette.text()),
        setup_btn,
    ]
    .spacing(8);

    if let Some(key) = &backup.new_key {
        let surface_alt = palette.surface_alt();
        col = col.push(
            text("Recovery key — write this down, it will not be shown again:")
                .size(12)
                .color(palette.danger()),
        );
        col = col.push(
            container(text(key.clone()).size(ui::T_LG).color(palette.text()))
                .padding(10)
                .width(Length::Fill)
                .style({
                    let radius = l.control_radius();
                    move |_theme| container::Style {
                        background: Some(surface_alt.into()),
                        border: iced::border::rounded(radius),
                        ..container::Style::default()
                    }
                }),
        );
    }

    col = col.push(
        text("Have a recovery key? Restore your message keys:")
            .size(12)
            .color(palette.text_muted()),
    );
    let mut restore_row = row![
        text_input("Recovery key", &backup.key_input).style(ui::input_style(palette, l))
            .on_input(Message::RecoveryKeyInput)
            .on_submit(Message::RestoreBackup)
            .padding(8),
    ]
    .spacing(8);
    if !backup.busy {
        restore_row = restore_row.push(
            ui::primary_button(text("Restore").size(ui::T_UI), None, palette, l)
                .on_press(Message::RestoreBackup)
                .padding(8),
        );
    }
    col = col.push(restore_row);

    if let Some(message) = &backup.message {
        col = col.push(text(message.clone()).size(12).color(palette.accent()));
    }

    col.into()
}

fn main() -> iced::Result {
    // WebRTC (DTLS) and matrix-sdk both pull rustls, and with two crypto
    // providers in the tree rustls can't auto-pick one — install `ring`
    // explicitly, or the DTLS handshake panics mid-call. Must run first.
    let _ = rustls::crypto::ring::default_provider().install_default();

    tracing_subscriber::fmt::init();
    // Before anything opens a store: Mesh's folders become Aflos's (copied).
    if std::env::var_os("AFLOS_DATA").or_else(|| std::env::var_os("MESH_DATA")).is_none() {
        migrate::from_mesh([dirs::data_dir(), dirs::config_dir()].into_iter().flatten());
    }
    std::thread::spawn(cache::prune);

    let app = ui::FONTS
        .into_iter()
        .fold(iced::daemon(boot, update, view), |app, font| app.font(font));
    app.default_font(*ui::SANS)
        .theme(theme)
        .subscription(subscription)
        .title("Aflos")
        .run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fences_split_prose_and_code() {
        let body = "look:\n```toml\ngaps_in = 4\n```\nnice\n```\nraw code here\n```";
        assert_eq!(
            split_fences(body),
            [(false, "look:"), (true, "gaps_in = 4"), (false, "nice"), (true, "raw code here")]
        );
        assert_eq!(split_fences("```unclosed\nx"), [(true, "x")]);
        assert_eq!(split_fences("plain"), [(false, "plain")]);
    }

    #[test]
    fn links_split_from_text() {
        assert_eq!(link_segments("plain text"), [(false, "plain text")]);
        assert_eq!(
            link_segments("see https://x.com/a now"),
            [(false, "see "), (true, "https://x.com/a"), (false, " now")]
        );
        // Trailing punctuation stays out of the link.
        assert_eq!(
            link_segments("go to http://a.co."),
            [(false, "go to "), (true, "http://a.co"), (false, ".")]
        );
        // Not a link mid-word (no boundary), and unicode before it is fine.
        assert_eq!(link_segments("café https://é.example"), [(false, "café "), (true, "https://é.example")]);
        assert_eq!(link_segments("email=http://x"), [(false, "email=http://x")]);
    }

    #[test]
    fn animated_pictures_play_and_stills_dont() {
        use image::codecs::gif::GifEncoder;
        let mut gif = Vec::new();
        {
            let mut enc = GifEncoder::new(&mut gif);
            for shade in [0u8, 255] {
                let img = image::RgbaImage::from_pixel(512, 300, image::Rgba([shade, 0, 0, 255]));
                enc.encode_frame(image::Frame::from_parts(img, 0, 0, image::Delay::from_numer_denom_ms(100, 1))).unwrap();
            }
        }
        let (delay, frames) = animated_frames(&gif).expect("a two-frame GIF animates");
        assert_eq!((delay, frames.len()), (100, 2));
        assert_eq!(frames[0].dimensions(), (ANIM_MAX_SIDE, 150), "shrunk to fit, aspect kept");
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(4, 4).write_to(&mut png, image::ImageFormat::Png).unwrap();
        assert!(animated_frames(png.get_ref()).is_none(), "a plain PNG is a still");
    }

    #[test]
    fn gif_frames_round_trip_and_waveform_fits() {
        let frames = vec![b"one".to_vec(), Vec::new(), b"three".to_vec()];
        assert_eq!(unpack_frames(&pack_frames(83, &frames)), Some((83, frames)));
        assert_eq!(unpack_frames(&[1, 0]), None);
        assert_eq!(waveform_bars(&[10, 90, 20, 40], 2), [90, 40]);
        assert_eq!(waveform_bars(&[50], 3), [50, 50, 50]);
        assert_eq!(waveform_bars(&[], 2), [30, 30]);
    }

    #[test]
    fn tells_numbers_from_names() {
        assert!(looks_like_number("082 123 4567"));
        assert!(looks_like_number("+27 (82) 123-4567"));
        assert!(!looks_like_number("Brendon"));
        assert!(!looks_like_number("123"));
        assert!(!looks_like_number("Room 1234567"));
    }

    #[test]
    fn filenames_cant_escape() {
        assert_eq!(safe_filename("video.mp4"), "video.mp4");
        assert_eq!(safe_filename("../../etc/passwd"), "passwd");
        assert_eq!(safe_filename(r"C:\Windows\evil.exe"), "evil.exe");
        assert_eq!(safe_filename("..."), "aflos-file");
    }

    #[test]
    fn friend_detection() {
        use Detected::*;
        let d = |q: &str, mode| detect_friend(q, mode, "strange.lab");
        assert_eq!(d("", FriendMode::Auto), Empty);
        assert_eq!(
            d(" @nix:tiling.club ", FriendMode::Auto),
            Matrix { id: "@nix:tiling.club".into(), guessed: false }
        );
        assert_eq!(
            d("Nix", FriendMode::Matrix),
            Matrix { id: "@nix:strange.lab".into(), guessed: true }
        );
        assert_eq!(d("wayland_wanda", FriendMode::Auto), Discord("wayland_wanda".into()));
        assert!(matches!(d("@nix:tiling.club", FriendMode::Discord), Bad(_)));
        assert!(matches!(d("wanda#1234", FriendMode::Auto), Bad(why) if why.contains("#1234")));
        assert!(matches!(d("@nix", FriendMode::Auto), Bad(why) if why.contains("@nix:matrix.org")));
        assert!(matches!(d("no spaces allowed", FriendMode::Auto), Bad(_)));
    }

    #[test]
    fn initials_from_words_or_letters() {
        assert_eq!(initials("tiling club"), "TC");
        assert_eq!(initials("Nagbreek"), "NA");
        assert_eq!(initials("strange.lab"), "ST");
    }

    fn chat(network: Network, name: &str) -> WebChat {
        WebChat { network, id: "c1".into(), name: name.into(), dm: true }
    }

    fn file(name: &str) -> Attachment {
        Attachment::new(name.into(), mime_guess_from(name), vec![1, 2, 3], None)
    }

    /// Aflos as it boots, signed in, its files in a scratch folder.
    fn app() -> App {
        let dir = std::env::temp_dir().join(format!("aflos-test-{}", std::process::id()));
        // SAFETY: every test that sets it sets the same value.
        unsafe { std::env::set_var("AFLOS_DATA", &dir) };
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let _inside = runtime.enter();
        let (mut app, _) = boot();
        app.screen = Screen::LoggedIn(Session::new(None));
        app
    }

    fn signed_in(app: &mut App) -> &mut Session {
        match &mut app.screen {
            Screen::LoggedIn(session) => session,
            Screen::Booting => unreachable!(),
        }
    }

    #[test]
    fn more_on_a_card_shows_the_menu() {
        let mut app = app();
        signed_in(&mut app).overlay = Some(Overlay::Card(Network::Integration(0), "u1".into()));
        let _ = update(&mut app, Message::People(people::Msg::Open(people::Person::Mesh("u1".into()))));
        let s = signed_in(&mut app);
        assert!(matches!(s.overlay, Some(Overlay::PersonMenu(_))), "the card made way for the menu");
    }

    #[test]
    fn a_dialog_opening_closes_the_one_up_and_escape_closes_it() {
        let mut app = app();
        signed_in(&mut app).overlay = Some(Overlay::Lightbox("img".into(), None));
        let _ = update(&mut app, Message::OpenJump);
        let s = signed_in(&mut app);
        assert!(matches!(s.overlay, Some(Overlay::Jump(_))), "Ctrl+K over the lightbox replaces it");
        let _ = update(&mut app, Message::Escape);
        assert!(signed_in(&mut app).overlay.is_none());
        // A form: Escape closes it too.
        signed_in(&mut app).overlay = Some(Overlay::Form(FormState::new(Network::Mesh, FormFor::Modal("f".into()), "Form".into(), Vec::new())));
        let _ = update(&mut app, Message::Escape);
        assert!(signed_in(&mut app).overlay.is_none());
        // A profile's open-this-link confirm.
        let _ = update(&mut app, Message::Profile(profile_ui::Msg::Link("https://x.co".into())));
        let _ = update(&mut app, Message::Escape);
        assert!(!profile_ui::close_dialog(&mut app.mesh.profile), "Escape closed it");
    }

    #[test]
    fn side_panes_close_when_their_chat_does() {
        let mut app = app();
        let pick = |id: &str| Message::WebChatSelected(WebChat { network: Network::Mesh, id: id.into(), name: id.into(), dm: true });
        let s = signed_in(&mut app);
        s.pins = Some(integrations::panes::Pins { network: Network::Mesh, chat: "a".into(), ..Default::default() });
        s.threads = Some(integrations::panes::Threads {
            network: Network::Mesh,
            chat: "a".into(),
            list: vec![aflos_integration::ThreadInfo { id: "t1".into(), ..Default::default() }],
            ..Default::default()
        });
        let _ = update(&mut app, pick("t1"));
        let s = signed_in(&mut app);
        assert!(s.pins.is_none(), "pins were the last chat's");
        assert!(s.threads.is_some(), "a listed thread keeps its list open");
        let _ = update(&mut app, pick("b"));
        assert!(signed_in(&mut app).threads.is_none());
    }

    #[test]
    fn motion_off_runs_no_frames() {
        let mut app = app();
        app.extras.motion = true;
        refresh_motion(&mut app);
        let _ = update(&mut app, Message::OpenCreate);
        assert!(motion_running(&app), "a dialog popping in runs frames");
        let end = app.motion_until.unwrap();
        let _ = update(&mut app, Message::Frame(end));
        assert!(!motion_running(&app) && app.motion_until.is_none(), "frames stop when it ends");
        let _ = update(&mut app, Message::Escape);
        app.extras.motion = false;
        refresh_motion(&mut app);
        let _ = update(&mut app, Message::OpenCreate);
        assert!(!motion_running(&app), "motion off: no frames");
        let (spec, now) = (app.motion.windows_in, app.now);
        let open = motion::progress(&signed_in(&mut app).overlay_anim, &spec, now);
        assert_eq!(open, 1.0, "and the dialog draws at its end state");
        // Nor for focus, a space switch or settings.
        let _ = update(&mut app, Message::Escape);
        let _ = update(&mut app, Message::FocusPane(Pane::Channels));
        let _ = update(&mut app, Message::ToggleSettings);
        assert!(!motion_running(&app) && app.motion_until.is_none());
        let (m, now) = (app.motion, app.now);
        let s = signed_in(&mut app);
        for pane in [Pane::Rail, Pane::Channels, Pane::Chat, Pane::Members] {
            let lit = if pane == s.focused { 1.0 } else { 0.0 };
            assert_eq!(motion::progress(&s.focus_anim[pane as usize], &m.border, now), lit, "{pane:?}");
        }
        assert_eq!(motion::progress(&s.settings_anim, &m.windows_in, now), 1.0);
        // With motion on, moving focus fades the borders.
        let _ = update(&mut app, Message::ToggleSettings);
        app.extras.motion = true;
        refresh_motion(&mut app);
        let _ = update(&mut app, Message::FocusPane(Pane::Rail));
        assert!(motion_running(&app), "a border fade runs frames");
    }

    #[test]
    fn a_click_inside_a_pane_focuses_it() {
        let mut app = app();
        let _ = update(&mut app, Message::FocusPane(Pane::Rail));
        // The emoji button takes the click before the tile's mouse_area.
        let _ = update(&mut app, Message::ToggleEmoji);
        assert_eq!(signed_in(&mut app).focused, Pane::Chat);
    }

    #[test]
    fn toasts_queue_up_to_three_and_a_click_takes_one_down() {
        let mut app = app();
        let s = signed_in(&mut app);
        for text in ["a", "b", "c", "d"] {
            s.toast(ToastKind::Info, text);
        }
        s.toast(ToastKind::Error, "d");
        let texts: Vec<&str> = s.toasts.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["b", "c", "d"], "the oldest went; the same text didn't stack");
        assert_eq!(s.toasts.back().map(|t| t.kind), Some(ToastKind::Error));
        let id = s.toasts[0].id;
        let _ = update(&mut app, Message::DismissToast(id));
        assert_eq!(signed_in(&mut app).toasts.len(), 2);
        assert!(ToastKind::Ok.lasts() < ToastKind::Warn.lasts() && ToastKind::Warn.lasts() < ToastKind::Error.lasts());
    }

    #[test]
    fn only_a_messages_last_part_draws_its_bar() {
        let mut session = Session::new(None);
        let sender = OwnedUserId::try_from("@a:mesh").unwrap();
        let part = |body: &str| TimelineMessage {
            event_id: None,
            sender: sender.clone(),
            sender_name: "a".into(),
            sender_avatar: None,
            sender_network: Network::Mesh,
            body: body.into(),
            kind: MessageKind::Text,
            reactions: Vec::new(),
            timestamp_ms: 0,
            web_id: Some("m1".into()),
            sender_id: None,
            name_color: None,
            inline: Vec::new(),
            reply_to: None,
            forwarded: false,
        };
        session.timeline = vec![part("picture"), part("caption")];
        assert!(!last_part(&session, &session.timeline[0]));
        assert!(last_part(&session, &session.timeline[1]));
    }

    #[test]
    fn drops_go_to_the_open_chat_and_never_to_discord() {
        let mut session = Session::new(None);
        assert_eq!(drop_target(&session), DropTarget::Nowhere);
        session.web_chat = Some(chat(Network::Integration(0), "Mom"));
        assert_eq!(drop_target(&session), DropTarget::Chat("Mom".into()));
        session.web_chat = Some(chat(Network::Mesh, "Strange"));
        assert_eq!(drop_target(&session), DropTarget::Chat("Strange".into()));
        session.web_chat = Some(chat(Network::Discord, "nix"));
        assert_eq!(drop_target(&session), DropTarget::NoFiles("Discord"));
    }

    #[test]
    fn several_files_queue_behind_the_first() {
        let mut session = Session::new(None);
        session.web_chat = Some(chat(Network::Mesh, "Strange"));
        for name in ["a.png", "b.txt", "c.pdf"] {
            attach(&mut session, file(name));
        }
        assert_eq!(session.pending_attachment.as_ref().map(|a| a.filename.as_str()), Some("a.png"));
        let queued: Vec<_> = session.queued_attachments.iter().map(|a| a.filename.as_str()).collect();
        assert_eq!(queued, ["b.txt", "c.pdf"]);
    }

    #[test]
    fn discord_says_it_cant_take_files() {
        let mut session = Session::new(None);
        session.web_chat = Some(chat(Network::Discord, "nix"));
        attach(&mut session, file("a.png"));
        assert!(session.pending_attachment.is_none());
        assert!(session.toasts.back().is_some_and(|t| t.text.contains("Discord")));
    }

    #[test]
    fn pictures_get_a_preview_and_other_files_dont() {
        assert!(file("shot.png").preview.is_some());
        assert!(file("notes.txt").preview.is_none());
    }

    #[test]
    fn pasted_files_attach_and_a_folder_among_them_is_refused() {
        let dir = std::env::temp_dir().join(format!("aflos-paste-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a folder")).unwrap();
        let names = ["my holiday photo.png", "ñandú café 日本.txt"];
        for name in names {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let paths = vec![dir.join(names[0]), dir.join("a folder"), dir.join(names[1])];
        let mut session = Session::new(None);
        session.web_chat = Some(chat(Network::Integration(0), "Mom"));
        assert_eq!(attach_files(&mut session, read_files(&paths)), 2);
        assert_eq!(session.pending_attachment.as_ref().map(|a| a.filename.as_str()), Some(names[0]));
        assert!(session.pending_attachment.as_ref().unwrap().preview.is_some(), "a picture has a preview");
        assert_eq!(session.queued_attachments.iter().map(|a| a.filename.as_str()).collect::<Vec<_>>(), [names[1]]);
        assert!(session.toasts.back().is_some_and(|t| t.text.contains("a folder")));

        let mut discord = Session::new(None);
        discord.web_chat = Some(chat(Network::Discord, "nix"));
        assert_eq!(attach_files(&mut discord, read_files(&paths[..1])), 0);
        assert!(discord.toasts.back().is_some_and(|t| t.text.contains("Discord")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn reading_a_file_checks_folders_and_the_size_limit() {
        let dir = std::env::temp_dir().join(format!("aflos-attach-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let small = dir.join("hi.txt");
        std::fs::write(&small, b"hello").unwrap();
        let read = read_attachment(&small).unwrap();
        assert_eq!((read.filename.as_str(), read.data.as_slice(), read.path.as_deref()), ("hi.txt", &b"hello"[..], Some(small.as_path())));
        assert!(read_attachment(&dir).unwrap_err().contains("folder"));
        let big = dir.join("big.bin");
        std::fs::File::create(&big).unwrap().set_len(MAX_ATTACHMENT + 1).unwrap();
        assert!(read_attachment(&big).unwrap_err().contains("100 MB"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
