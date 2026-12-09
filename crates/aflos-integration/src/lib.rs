//! The protocol between Aflos and an integration (SPEC-integrations).
//!
//! An integration is a program Aflos starts. They talk over its stdin and
//! stdout, one JSON object per line:
//!
//! - Aflos sends [`Command`]s: `{"cmd": "send", "id": 7, "chat": "…", "text": "…"}`.
//!   Every command carries an `id`.
//! - The integration sends [`Event`]s: `{"event": "messages", …}`. It answers
//!   a command with [`Event::Reply`] carrying the same `id`, and reports
//!   anything else (new messages, a call ringing) whenever it happens.
//!
//! The first line is always Aflos's [`Command::Hello`]; the integration
//! answers with [`Event::Hello`], saying which protocol version it speaks
//! and what it [`Supports`]. Aflos shows only what's supported.
//!
//! Big things (pictures, files, voice notes) don't go in lines: the
//! integration writes them into the files folder Aflos gives it in `hello`
//! and names the file ([`Event::Fetched`]).
//!
//! Lines Aflos doesn't understand (an unknown event, a malformed line) are
//! ignored, and so are unknown fields, so either side can be newer.
//! Integrations should do the same.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The protocol version this crate speaks.
pub const PROTOCOL: u32 = 1;
/// The oldest version Aflos still speaks.
pub const OLDEST: u32 = 1;

/// Whether an integration speaking `theirs` can run with this Aflos.
pub fn check_version(theirs: u32) -> Result<(), VersionError> {
    if theirs > PROTOCOL {
        Err(VersionError::Newer {
            theirs,
            ours: PROTOCOL,
        })
    } else if theirs < OLDEST {
        Err(VersionError::Older {
            theirs,
            oldest: OLDEST,
        })
    } else {
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VersionError {
    /// It needs a newer Aflos.
    Newer { theirs: u32, ours: u32 },
    /// It's too old for this Aflos.
    Older { theirs: u32, oldest: u32 },
}

impl std::fmt::Display for VersionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Newer { theirs, ours } => write!(
                f,
                "it needs a newer Aflos (it speaks protocol {theirs}, this Aflos {ours})"
            ),
            Self::Older { theirs, oldest } => write!(
                f,
                "it's too old for this Aflos (it speaks protocol {theirs}, the oldest this Aflos speaks is {oldest})"
            ),
        }
    }
}

impl std::error::Error for VersionError {}

/// One line from Aflos to the integration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Command {
    /// Echoed back in [`Event::Reply`].
    pub id: u64,
    #[serde(flatten)]
    pub body: Cmd,
}

/// What Aflos asks for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Cmd {
    // Lifecycle.
    /// Always first. Answered with [`Event::Hello`].
    Hello(Hello),
    /// Answered with an `ok` reply; one that doesn't answer in 10 s is
    /// treated as hung and restarted.
    Ping,
    /// Stop: finish writing, then exit.
    Quit,

    // Sign-in.
    /// Start signing in. `values` are a form's fields by name (empty for
    /// QR and web sign-in).
    SignIn {
        #[serde(default)]
        values: BTreeMap<String, String>,
    },
    /// The code a [`SignIn::Code`] step asked for.
    SignInCode {
        code: String,
    },
    SignOut,

    // Chats.
    /// Show this chat: its messages come as [`Event::Messages`] now and
    /// whenever they change, until another is opened. `None` closes it.
    Open {
        chat: Option<String>,
    },
    /// Aflos's window left the front (`on`) or came back. The open chat keeps
    /// streaming, but nothing in it is marked read, and we show offline,
    /// until it's back. Sent on every change, and after hello when away.
    Away {
        on: bool,
    },
    Send {
        chat: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply_to: Option<String>,
    },
    /// Send a file Aflos wrote into the files folder.
    SendFile {
        chat: String,
        path: PathBuf,
        #[serde(default)]
        caption: String,
    },
    /// React with `emoji`; an empty one takes our reaction back.
    React {
        message: String,
        emoji: String,
    },
    /// Takes back our reaction `emoji` (as the message's reactions show it),
    /// leaving any others we made: for integrations that let us react more
    /// than once (they list [`Action::Unreact`]).
    Unreact {
        message: String,
        emoji: String,
    },
    Edit {
        message: String,
        text: String,
    },
    /// Delete a message: for everyone, or only here.
    Delete {
        message: String,
        everyone: bool,
    },
    Forward {
        message: String,
        to: String,
    },
    Typing {
        chat: String,
        on: bool,
    },
    /// Write `key` (a [`Media::key`], an avatar) into the files folder,
    /// as `form`. Answered with [`Event::Fetched`].
    Fetch {
        key: String,
        #[serde(default)]
        form: FetchForm,
    },
    Search {
        query: String,
    },
    /// Start a chat with a contact or a number from [`Event::Contacts`].
    StartChat {
        who: String,
    },
    Archive {
        chat: String,
        archived: bool,
    },
    DeleteChat {
        chat: String,
    },
    /// Join by an invite link.
    JoinByLink {
        link: String,
    },
    /// A section's member list (a server's people), as [`Event::Members`].
    Members {
        section: String,
    },

    // Calls and voice rooms.
    CallStart {
        chat: String,
        video: bool,
    },
    CallAccept {
        video: bool,
    },
    CallDecline,
    CallEnd,
    /// Join a voice room (or a call that's ringing there).
    Join {
        room: String,
    },
    Leave,
    Mute {
        on: bool,
    },
    Deafen {
        on: bool,
    },
    Camera {
        on: bool,
    },
    /// Share a screen or window (a [`Source::id`]), or stop.
    Screen {
        on: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<String>,
    },
    /// List cameras and screens, as [`Event::Sources`].
    Sources,
    /// Watch someone's stream in our voice room, or stop.
    Watch {
        stream: String,
        on: bool,
    },
    /// Someone's profile, as [`Event::Profile`]; `section` is where it was
    /// opened from (a server, for its roles).
    Profile {
        who: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        section: Option<String>,
    },
    /// The custom emoji and stickers we may pick in a chat, answered with
    /// [`Event::Emojis`].
    Emojis {
        chat: String,
    },
    /// Our friends on the network, and requests and blocks: answered with
    /// [`Event::Friends`] (and again whenever they change).
    Friends,
    /// One change to them, by the person: always one at a time (no bulk
    /// adds). `Add`'s `who` is the name the person typed.
    Friend {
        who: String,
        act: FriendAct,
    },
    /// Messages with `query` in a chat (with `everywhere`, in every chat of
    /// its section), answered with [`Event::Found`].
    FindMessages {
        chat: String,
        query: String,
        #[serde(default)]
        everywhere: bool,
    },
    /// Sends a voice note: an Ogg Opus file Aflos recorded, in the
    /// integration's files folder like [`Cmd::SendFile`]'s, with its length
    /// and loudness (up to 256 values, 0-255) to draw.
    SendVoice {
        chat: String,
        path: std::path::PathBuf,
        duration_ms: u64,
        #[serde(default)]
        waveform: Vec<u8>,
    },
    /// A button pressed or a menu picked under a message (`values`: the
    /// menu's choices).
    Press {
        chat: String,
        message: String,
        component: String,
        #[serde(default)]
        values: Vec<String>,
    },
    /// The `/` commands that work in a chat, answered with [`Event::Commands`].
    Commands {
        chat: String,
    },
    /// Runs a command with its options' values (name, value).
    RunCommand {
        chat: String,
        command: String,
        #[serde(default)]
        options: Vec<(String, String)>,
    },
    /// A filled-in [`Event::Form`]: each field's id and value.
    SubmitForm {
        form: String,
        values: Vec<(String, String)>,
    },
    /// Our vote in a message's poll: every answer we pick (none takes the
    /// vote back).
    Vote {
        chat: String,
        message: String,
        answers: Vec<String>,
    },
    /// A chat's pinned messages, answered with [`Event::Pins`].
    Pins {
        chat: String,
    },
    /// Pins a message in a chat, or with `on` false unpins it: answered
    /// with [`Event::Pins`].
    Pin {
        chat: String,
        message: String,
        on: bool,
    },
    /// A chat's threads (or a forum's posts), answered with [`Event::Threads`].
    /// A thread opens, and is written in, as a chat of its own.
    Threads {
        chat: String,
    },
    /// Starts a thread (a post, in a forum) in a chat, with `text` as its
    /// first message (a forum needs one): answered with [`Event::Threads`]
    /// and [`Event::Show`] for it.
    CreateThread {
        chat: String,
        name: String,
        #[serde(default)]
        text: String,
    },
    /// What `query` (an `@name` or `#channel` being typed) could be,
    /// answered with [`Event::Suggestions`].
    Suggest {
        chat: String,
        query: String,
    },
    /// Sends a sticker (an [`Event::Emojis`] sticker's `id`) to a chat.
    SendSticker {
        chat: String,
        sticker: String,
    },
    /// Older messages in the open chat: the page before `before` (a
    /// message id), answered with [`Event::Older`].
    Older {
        chat: String,
        before: String,
    },
    /// Our private note on someone.
    Note {
        who: String,
        note: String,
    },
    /// How loud someone is for us, in percent (100 as sent, 0 muted, up
    /// to 200): their voice, or with `stream` their stream's sound. Aflos
    /// sends each one after hello and whenever it changes.
    PersonVolume {
        who: String,
        percent: u32,
        #[serde(default)]
        stream: bool,
    },
    /// The microphone and speakers the person chose in Aflos.
    AudioDevices {
        input: Option<String>,
        output: Option<String>,
    },

    // Settings.
    /// A setting from its [`Supports::settings`] page changed.
    Setting {
        key: String,
        value: serde_json::Value,
    },
}

/// What [`Cmd::Hello`] tells the integration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    /// The protocol version Aflos speaks ([`PROTOCOL`]).
    pub protocol: u32,
    /// Aflos's version, for logs.
    pub aflos: String,
    /// Its own folder, kept until it's removed.
    pub data_dir: PathBuf,
    /// Where it writes files for Aflos, and Aflos writes files for it.
    pub files_dir: PathBuf,
    /// The permissions the person granted.
    #[serde(default)]
    pub granted: Vec<Permission>,
    /// Its settings' stored values, by key.
    #[serde(default)]
    pub settings: BTreeMap<String, serde_json::Value>,
}

/// A permission an integration asks for in its manifest (spec T3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    Microphone,
    Camera,
    Screen,
    Notifications,
    Files,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FetchForm {
    /// The file as it is.
    #[default]
    Original,
    /// A voice note or audio as raw 48 kHz mono `i16` little-endian samples.
    Pcm,
    /// A GIF as numbered JPEG frames in a folder, with its frame delay.
    Frames,
}

/// One line from the integration to Aflos.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// The answer to [`Cmd::Hello`].
    Hello(HelloBack),
    /// The answer to a command.
    Reply {
        id: u64,
        ok: bool,
        /// Why not, in words a person can read.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Connected, signed out, and so on: the rail tile's dot.
    Status {
        state: State,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// The next sign-in step.
    SignIn(SignIn),
    /// Every chat, in sections; sent whole whenever something changes.
    Chats(Chats),
    /// The open chat's latest messages, oldest first.
    Messages {
        chat: String,
        messages: Vec<Message>,
    },
    /// A new message worth a notification.
    Notify {
        chat: String,
        title: String,
        body: String,
    },
    Typing {
        chat: String,
        who: String,
        on: bool,
    },
    Presence {
        who: String,
        online: bool,
        /// Last online, ms since the epoch, if they share it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        last_seen: Option<u64>,
    },
    /// The answer to [`Cmd::Fetch`]: the file in the files folder.
    Fetched {
        key: String,
        #[serde(default)]
        form: FetchForm,
        /// Where it is, or why not.
        #[serde(flatten)]
        result: Fetched,
    },
    Contacts {
        query: String,
        contacts: Vec<Contact>,
    },
    Members {
        section: String,
        rows: Vec<MemberRow>,
    },
    /// The call going on, or `None`.
    Call {
        call: Option<Call>,
    },
    /// Where we are in voice rooms, and what's ringing.
    Voice(Voice),
    /// A frame of someone's video (or our own, `local`), as JPEG, base64.
    /// `track` names whose it is: a voice room member's id for their camera,
    /// `<id>:screen` for their screen share (Aflos labels those tiles with
    /// their name); any other track shows unlabelled.
    Video {
        track: String,
        #[serde(default)]
        local: bool,
        jpeg: String,
    },
    VideoEnded {
        track: String,
    },
    Sources {
        cameras: Vec<Source>,
        screens: Vec<Source>,
    },
    /// Show this chat: one it just started or joined for the person.
    Show {
        chat: String,
    },
    /// The answer to [`Cmd::Profile`].
    Profile(Profile),
    /// The answer to [`Cmd::FindMessages`]: newest first; `total` how many match
    /// in all (more than shown, maybe).
    Found {
        chat: String,
        query: String,
        #[serde(default)]
        hits: Vec<Hit>,
        #[serde(default)]
        total: u64,
    },
    /// The answer to [`Cmd::Commands`].
    Commands {
        chat: String,
        #[serde(default)]
        commands: Vec<SlashCommand>,
    },
    /// A form to show the person (a bot asked, after a command or a press).
    Form(Form),
    /// The answer to [`Cmd::Pins`] and [`Cmd::Pin`]: newest pin first.
    Pins {
        chat: String,
        #[serde(default)]
        messages: Vec<Message>,
    },
    /// The answer to [`Cmd::Friends`], sent again when they change.
    Friends {
        #[serde(default)]
        friends: Vec<Friend>,
    },
    /// The answer to [`Cmd::Threads`]: latest first. `forum`: its threads
    /// are posts, and a new one needs a first message.
    Threads {
        chat: String,
        #[serde(default)]
        threads: Vec<ThreadInfo>,
        #[serde(default)]
        forum: bool,
    },
    /// The answer to [`Cmd::Suggest`], best first.
    Suggestions {
        chat: String,
        query: String,
        #[serde(default)]
        items: Vec<Suggestion>,
    },
    /// The answer to [`Cmd::Emojis`]: what the picker shows beyond Unicode.
    Emojis {
        chat: String,
        #[serde(default)]
        emoji: Vec<Pickable>,
        #[serde(default)]
        stickers: Vec<Pickable>,
    },
    /// The answer to [`Cmd::Older`]: the page before it, oldest first;
    /// `more` if there's more before these.
    Older {
        chat: String,
        messages: Vec<Message>,
        #[serde(default)]
        more: bool,
    },
}

/// A message that matched a search, and the chat it's in.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    pub chat: String,
    #[serde(default)]
    pub chat_name: String,
    pub message: Message,
}

/// Someone on the friends view.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Friend {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    /// `online`, `idle`, `dnd` or `offline`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    pub kind: FriendKind,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FriendKind {
    #[default]
    Friend,
    /// They asked us.
    Incoming,
    /// We asked them.
    Outgoing,
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FriendAct {
    /// Ask someone (by name) to be friends.
    Add,
    Accept,
    /// Unfriend, decline, cancel a request or unblock.
    Remove,
    Block,
}

/// A thread or a forum post: its `id` is a chat.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ThreadInfo {
    pub id: String,
    pub name: String,
    /// A quieter line: how many messages, how its first one starts.
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub archived: bool,
}

/// One way to finish an `@` or `#` being typed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Suggestion {
    /// What replaces the query in the text (the integration reads it back
    /// when it's sent, like `@ann`).
    pub insert: String,
    pub label: String,
    /// A second, quieter line (a username, a category).
    #[serde(default)]
    pub detail: String,
}

/// A custom emoji or sticker in the picker.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Pickable {
    /// An emoji's token to put in the text (like `:wave:`); a sticker's id.
    pub id: String,
    pub name: String,
    /// Its picture (a [`Cmd::Fetch`] key).
    pub key: String,
    /// The group it's shown under (a server, a pack).
    #[serde(default)]
    pub section: String,
    /// False when it's shown but can't be used here (shown dimmed).
    #[serde(default = "yes")]
    pub usable: bool,
}

fn yes() -> bool {
    true
}

/// Someone's profile card.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub who: String,
    pub name: String,
    /// Their handle, as shown under the name.
    #[serde(default)]
    pub username: String,
    /// [`Cmd::Fetch`] keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner: Option<String>,
    /// `#rrggbb`: the banner's colour when there's no picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    #[serde(default)]
    pub bio: String,
    #[serde(default)]
    pub pronouns: String,
    /// Their roles in the section it was opened from.
    #[serde(default)]
    pub roles: Vec<Role>,
    /// Badges, by name.
    #[serde(default)]
    pub badges: Vec<String>,
    /// Friends and sections (servers) we share, by name.
    #[serde(default)]
    pub mutual_friends: Vec<String>,
    #[serde(default)]
    pub mutual_sections: Vec<String>,
    /// Our private note on them; `None` if the network has no notes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Role {
    pub name: String,
    /// `#rrggbb`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// What [`Event::Hello`] tells Aflos.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HelloBack {
    /// The protocol version it speaks.
    pub protocol: u32,
    pub name: String,
    pub tile: Tile,
    #[serde(default)]
    pub supports: Supports,
}

/// Its rail tile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tile {
    /// An SVG icon, drawn in the tile's colour.
    pub icon_svg: String,
    /// Two or three letters: `wa`, `dc`.
    pub tag: String,
    /// `#rrggbb`.
    pub color: String,
}

/// The building blocks it fills in. Anything not listed is hidden.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Supports {
    /// How it signs in (empty: no sign-in).
    #[serde(default)]
    pub sign_in: Vec<SignInKind>,
    /// What can be done to messages and chats.
    #[serde(default)]
    pub actions: Vec<Action>,
    #[serde(default)]
    pub calls: Option<Calls>,
    /// Its settings page.
    #[serde(default)]
    pub settings: Vec<Setting>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignInKind {
    Qr,
    Code,
    Form,
    Web,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Send,
    Reply,
    React,
    Edit,
    Delete,
    DeleteForEveryone,
    Forward,
    SendFiles,
    Typing,
    Search,
    StartChat,
    Archive,
    DeleteChat,
    JoinByLink,
    Members,
    /// Someone's volume and local mute in calls ([`Cmd::PersonVolume`]).
    PersonVolume,
    /// Profile cards ([`Cmd::Profile`], and [`Cmd::Note`] when it has notes).
    Profile,
    /// Loading older messages as the person scrolls up ([`Cmd::Older`]).
    Older,
    Emojis,
    Suggest,
    Threads,
    Friends,
    FindMessages,
    Pins,
    Vote,
    VoiceNotes,
    Interactions,
    Unreact,
}

/// What its calls can do.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Calls {
    #[serde(default)]
    pub video: bool,
    #[serde(default)]
    pub screen: bool,
    /// Rooms people join and leave (Discord's voice channels).
    #[serde(default)]
    pub voice_rooms: bool,
    /// Others' screen shares to watch in a voice room.
    #[serde(default)]
    pub streams: bool,
}

/// One field on its settings page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Setting {
    pub key: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    #[serde(flatten)]
    pub kind: SettingKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SettingKind {
    Switch {
        default: bool,
    },
    /// One of `choices` (value, label).
    Choice {
        choices: Vec<(String, String)>,
        default: String,
    },
    Text {
        default: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    SignedOut,
    Connecting,
    Online,
    /// Signed in but can't reach the service.
    Offline,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum SignIn {
    /// A QR code to scan; a new one replaces it.
    Qr {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        png: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        svg: Option<String>,
    },
    /// Ask for a code (2FA, SMS), answered with [`Cmd::SignInCode`].
    Code {
        prompt: String,
    },
    /// A form, answered with [`Cmd::SignIn`]'s `values`.
    Form {
        fields: Vec<Field>,
    },
    /// Open this page in the browser.
    Web {
        url: String,
    },
    Failed {
        error: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    pub label: String,
    #[serde(default)]
    pub secret: bool,
}

/// Every chat it has, in sections (Direct, Groups, each server).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Chats {
    /// Our own id there.
    #[serde(default)]
    pub me: String,
    /// Our own name there, for the panel under its chats.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub me_name: Option<String>,
    /// A [`Cmd::Fetch`] key for our own picture there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub me_avatar: Option<String>,
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub id: String,
    pub name: String,
    /// Its chats show in Aflos's Home, with everyone's direct messages;
    /// other sections get their own rail tile (a server, "Groups").
    #[serde(default)]
    pub home: bool,
    /// A [`Cmd::Fetch`] key for its icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub chats: Vec<Chat>,
    #[serde(default)]
    pub rooms: Vec<Room>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Chat {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: ChatKind,
    /// The category it's under, in a server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// A [`Cmd::Fetch`] key for its picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    #[serde(default)]
    pub unread: u64,
    #[serde(default)]
    pub mentions: u64,
    /// Last activity, ms since the epoch.
    #[serde(default)]
    pub last_ms: u64,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub archived: bool,
    /// Shown but can't be opened.
    #[serde(default)]
    pub locked: bool,
    /// Who's typing, by name.
    #[serde(default)]
    pub typing: Vec<String>,
    /// A direct chat's person: `online`, `idle`, `dnd` or `offline`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatKind {
    #[default]
    Direct,
    Group,
    Channel,
}

/// A voice room people join and leave.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Room {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default)]
    pub members: Vec<Member>,
    #[serde(default)]
    pub locked: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    #[serde(default)]
    pub speaking: bool,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub deafened: bool,
}

/// A member list row: a group header, or a person.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "row", rename_all = "snake_case")]
pub enum MemberRow {
    Group {
        name: String,
        count: u64,
    },
    Person {
        id: String,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        avatar: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<String>,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub author_id: String,
    pub author: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    /// `#rrggbb`: the author's name colour here (a role's), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_color: Option<String>,
    /// Custom emoji in the text: each `name` (as written, like `:wave:`)
    /// is drawn as its picture.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emoji: Vec<InlineEmoji>,
    /// The text (with Aflos's formatting: `**bold**`, `*italic*`, `` `code` ``,
    /// links), or for a system message, what happened.
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub system: bool,
    /// Ours.
    #[serde(default)]
    pub mine: bool,
    /// Sent, ms since the epoch.
    pub at_ms: u64,
    #[serde(default)]
    pub media: Vec<Media>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<Quote>,
    #[serde(default)]
    pub forwarded: bool,
    #[serde(default)]
    pub edited: bool,
    #[serde(default)]
    pub reactions: Vec<Reaction>,
    /// Link previews and rich cards, shown under the text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub embeds: Vec<Embed>,
    /// A poll, voted on with [`Cmd::Vote`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poll: Option<Poll>,
    /// Buttons and menus under it, in rows: used with [`Cmd::Press`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<Vec<Component>>,
    /// Ours only: 1 sent, 2 delivered, 3 read (0 unknown).
    #[serde(default)]
    pub ticks: u8,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Media {
    /// Its [`Cmd::Fetch`] key.
    pub key: String,
    pub kind: MediaKind,
    /// Suggested filename.
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u64>,
    /// Seconds, for audio and video.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    /// A voice note's loudness over time, 0 to 100 each.
    #[serde(default)]
    pub waveform: Vec<u8>,
    /// A small preview: a [`Cmd::Fetch`] key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

/// A button, link or menu under a message.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Component {
    pub kind: ComponentKind,
    /// What [`Cmd::Press`] names it by (none for a link).
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    /// A button's look: `primary`, `secondary`, `success` or `danger`.
    #[serde(default)]
    pub style: String,
    /// A link's address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub disabled: bool,
    /// A menu's prompt and choices.
    #[serde(default)]
    pub placeholder: String,
    #[serde(default)]
    pub options: Vec<Choice>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentKind {
    #[default]
    Button,
    Link,
    Select,
}

/// One choice in a menu, a command option or a form field.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
}

/// A command typed as `/name`, run with [`Cmd::RunCommand`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SlashCommand {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Whose it is (a bot's name).
    #[serde(default)]
    pub app: String,
    #[serde(default)]
    pub options: Vec<CommandOption>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CommandOption {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// `text`, `integer`, `number`, `boolean`, `user`, `channel`, `role` or
    /// `mentionable` (the last four as an id or a name).
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub choices: Vec<Choice>,
}

/// A form to fill in (a bot's): answered with [`Cmd::SubmitForm`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Form {
    pub id: String,
    pub title: String,
    pub fields: Vec<FormField>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FormField {
    pub id: String,
    pub label: String,
    /// `short`, `paragraph` or `choice`.
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub placeholder: String,
    /// What it starts with.
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub choices: Vec<Choice>,
}

/// A poll in a message.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Poll {
    pub question: String,
    pub answers: Vec<PollAnswer>,
    /// More than one answer may be picked.
    #[serde(default)]
    pub multi: bool,
    /// When voting ends (ms since the epoch), if it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends_ms: Option<u64>,
    /// Voting has ended.
    #[serde(default)]
    pub closed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PollAnswer {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub votes: u64,
    /// We picked it.
    #[serde(default)]
    pub mine: bool,
}

/// A custom emoji drawn inline: `name` in the text, `key` its picture
/// (a [`Cmd::Fetch`] key).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct InlineEmoji {
    pub name: String,
    pub key: String,
}

/// A link preview or a rich card under a message.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Embed {
    #[serde(default)]
    pub title: String,
    /// Where the title links to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub text: String,
    /// `#rrggbb`: its edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// The site or author above the title, and the line under it all.
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub footer: String,
    #[serde(default)]
    pub fields: Vec<EmbedField>,
    /// Its picture (or a thumbnail), fetched like any media.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<Media>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EmbedField {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Image,
    Sticker,
    Gif,
    Video,
    Voice,
    Audio,
    #[default]
    File,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Quote {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub author: String,
    /// A line of its text, or its kind ("Photo").
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Reaction {
    pub emoji: String,
    pub count: u64,
    /// One of them is ours.
    #[serde(default)]
    pub mine: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Fetched {
    Done {
        path: PathBuf,
        /// A GIF's frame delay ([`FetchForm::Frames`]).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_ms: Option<u64>,
    },
    Failed {
        error: String,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    pub id: String,
    pub name: String,
    /// A phone number or handle, as shown.
    #[serde(default)]
    pub detail: String,
}

/// A call (one at a time).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Call {
    pub id: String,
    /// The chat it's in.
    pub chat: String,
    pub name: String,
    pub phase: Phase,
    #[serde(default)]
    pub video: bool,
    #[serde(default)]
    pub group: bool,
    #[serde(default)]
    pub muted: bool,
    /// Our camera is on.
    #[serde(default)]
    pub camera: bool,
    /// We're sharing our screen.
    #[serde(default)]
    pub screen: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Incoming,
    Outgoing,
    Connecting,
    Active,
    Ended,
}

/// Where we are in voice rooms.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Voice {
    /// The room we're in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<String>,
    #[serde(default)]
    pub room_name: String,
    #[serde(default)]
    pub connected: bool,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub deafened: bool,
    #[serde(default)]
    pub camera: bool,
    #[serde(default)]
    pub screen: bool,
    #[serde(default)]
    pub members: Vec<Member>,
    #[serde(default)]
    pub streams: Vec<Stream>,
    /// Calls ringing us in rooms we're not in: join with [`Cmd::Join`].
    #[serde(default)]
    pub ringing: Vec<Ring>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Stream {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub watching: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Ring {
    pub room: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    pub name: String,
    /// A small JPEG preview, base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
}

impl Command {
    /// The line to write (without its newline).
    pub fn to_line(&self) -> String {
        serde_json::to_string(self).expect("a command always serializes")
    }

    /// Parses a line from Aflos; `None` for anything it doesn't understand.
    pub fn from_line(line: &str) -> Option<Self> {
        serde_json::from_str(line).ok()
    }
}

impl Event {
    /// The line to write (without its newline).
    pub fn to_line(&self) -> String {
        serde_json::to_string(self).expect("an event always serializes")
    }

    /// Parses a line from an integration; `None` for anything this version
    /// doesn't understand, which the caller ignores.
    pub fn from_line(line: &str) -> Option<Self> {
        serde_json::from_str(line).ok()
    }
}

pub mod manifest;
pub mod signing;

#[cfg(feature = "host")]
pub mod harness;
/// The name Aflos gave a file it hands over (`out-<pid>-<n>-<name>`), less
/// its prefix.
pub fn sent_name(path: &std::path::Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut parts = name.splitn(4, '-');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some("out"), Some(_), Some(_), Some(rest)) if !rest.is_empty() => rest.to_owned(),
        _ => name,
    }
}

/// A file's kind by its extension, for networks that want one.
pub fn mime_of(name: &str) -> &'static str {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "ogg" | "opus" => "audio/ogg",
        "mp3" => "audio/mpeg",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

#[cfg(feature = "host")]
pub mod host;

#[cfg(test)]
mod tests;
