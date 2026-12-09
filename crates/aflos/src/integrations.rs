//! Integrations (SPEC-integrations): the ones Aflos runs, what each has
//! said, and their rail tiles. Each runs under `aflos_integration::host`;
//! this keeps the latest of what it sent, for the panes to draw.

use crate::{App, Message, data_dir, theme, ui};
use aflos_core::Network;
use aflos_integration::host::{self, Report, Spec};
use aflos_integration::{Chats, Cmd, Event, Hello, HelloBack, PROTOCOL, SignIn, State};
use iced::widget::column;
use iced::{Element, Subscription, Task};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

/// One integration to run. For now they're listed in config.toml
/// (`[[integrations]]`); installed ones join them in PLAN Task 11.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub(crate) struct Entry {
    /// Its id (reverse-DNS, as in its manifest).
    pub id: String,
    pub program: PathBuf,
    #[serde(default)]
    pub args: Vec<String>,
    /// Turned off: kept, not run.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

/// What one integration has said, kept for the panes.
#[derive(Debug, Default)]
pub(crate) struct Live {
    /// Its network, once it has said hello.
    pub network: Option<Network>,
    pub handle: Option<host::Handle>,
    pub hello: Option<HelloBack>,
    pub icon: Option<iced::widget::svg::Handle>,
    pub state: Option<State>,
    /// Why it's in that state, if it said.
    pub error: Option<String>,
    /// Restarting or stopped, and why (spec T7).
    pub trouble: Option<Trouble>,
    /// The sign-in step it's asking for.
    pub sign_in: Option<SignIn>,
    /// Why the last sign-in didn't work (the step stays up to try again).
    pub sign_in_error: Option<String>,
    pub chats: Chats,
    /// Who's typing in each chat, by name (its `typing` events).
    pub typing: HashMap<String, Vec<String>>,
    /// People's online state and last seen (ms), from `presence`.
    pub presence: HashMap<String, (bool, Option<u64>)>,
    /// Its call, while there is one.
    pub call: Option<aflos_integration::Call>,
    /// Where we are in its voice rooms, and what's ringing.
    pub voice: aflos_integration::Voice,
    /// Rooms whose ringing was dismissed here.
    pub dismissed: Vec<String>,
    /// The share picker: `Some(empty)` while its screens are asked for.
    pub sources: Option<Vec<crate::ShareChoice>>,
    /// The last profile card it sent.
    pub profile: Option<aflos_integration::Profile>,
    /// Its friends view: friends, requests, blocks (never Aflos's own).
    pub friends: Vec<aflos_integration::Friend>,
    /// Sections' member lists, once asked for.
    pub members: HashMap<String, Vec<aflos_integration::MemberRow>>,
    /// What it may use (spec T3): what its consent card listed.
    pub granted: Vec<aflos_integration::Permission>,
    /// The `away` commands sent it, whose answers aren't shown.
    pub away_sent: HashSet<u64>,
}

/// Tells it Aflos left the front (`on`) or came back. Only a hint, so its
/// answer isn't shown: one that doesn't know `away` answers that it can't.
pub(crate) fn send_away(live: &mut Live, on: bool) {
    let Some(handle) = &live.handle else { return };
    // ponytail: ids whose answer never came pile up; cleared now and then.
    if live.away_sent.len() > 64 {
        live.away_sent.clear();
    }
    live.away_sent.insert(handle.send(Cmd::Away { on }));
}

impl Live {
    /// Whether `event` answers an `away` hint (taken off the list if so).
    pub fn away_answer(&mut self, event: &Event) -> bool {
        matches!(event, Event::Reply { id, .. } if self.away_sent.remove(id))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Trouble {
    Restarting(String),
    Stopped(String),
}

#[derive(Debug, Default)]
pub(crate) struct Integrations {
    pub entries: Vec<Entry>,
    /// By id.
    pub live: HashMap<String, Live>,
    /// The sign-in form being filled in, by field name, and a code typed.
    pub form: BTreeMap<String, String>,
    pub code: String,
    /// Bumped by Restart, so its subscription starts over.
    pub generation: HashMap<String, u32>,
    /// Remove asked once; the next press removes it.
    pub confirm_remove: Option<String>,
    /// Files fetched to be opened, by media key (`chats::url`).
    pub opening: std::collections::HashSet<String>,
    /// The invite link being typed into a section's Join by link.
    pub join_link: String,
    /// Each one's settings (its settings page), by id: kept in its folder.
    pub settings: HashMap<String, BTreeMap<String, serde_json::Value>>,
    /// Installing one: Settings → Integrations.
    pub install: InstallUi,
    /// The integration Aflos was handling when it last crashed: asked about
    /// before it runs (spec T8).
    pub crashed: Option<String>,
    /// Not started this run (safe start, or the crashed one): started again
    /// one at a time (spec T9).
    pub paused: std::collections::HashSet<String>,
    /// This start is a safe start: say so once.
    pub safe: bool,
    /// The sign-in screen's Integrations list is open (spec T10).
    pub rescue_open: bool,
    /// Say once that WhatsApp and Discord are no longer built in (spec M1).
    pub moved: bool,
    /// People's volumes for us, and whether they're muted for us, by
    /// [`volume_key`]: kept in config.toml, sent to each after its hello.
    pub volumes: BTreeMap<String, (u32, bool)>,
    /// The microphone and speakers chosen in Aflos (`None`: the system's),
    /// sent to each after its hello and whenever they change.
    pub devices: (Option<String>, Option<String>),
}

/// Where someone's volume is kept: the integration's id, their id there,
/// and their voice or their stream.
pub(crate) fn volume_key(id: &str, who: &str, stream: bool) -> String {
    format!("{id}/{who}/{}", if stream { "stream" } else { "voice" })
}

impl Integrations {
    /// Sends someone's volume (0 while they're muted for us).
    pub fn send_volume(&self, network: Network, who: &str, stream: bool) {
        let Some(id) = self.id_of(network) else { return };
        let (percent, muted) = self.volumes.get(&volume_key(id, who, stream)).copied().unwrap_or((100, false));
        let percent = if muted { 0 } else { percent };
        self.send(network, Cmd::PersonVolume { who: who.to_owned(), percent, stream });
    }
}

impl Integrations {
    /// The integration behind a network, by id (for the crash note).
    pub fn id_of(&self, network: Network) -> Option<&str> {
        self.live
            .iter()
            .find(|(_, l)| l.network == Some(network))
            .map(|(id, _)| id.as_str())
    }

    /// This start's crash question and pauses ([`rescue::on_start`]).
    pub fn start_up(&mut self, start: rescue::StartUp) {
        if start.safe {
            self.paused = self.entries.iter().map(|e| e.id.clone()).collect();
            self.safe = true;
        }
        if let Some(id) = start
            .crashed
            .filter(|id| self.entries.iter().any(|e| e.id == *id))
        {
            self.paused.insert(id.clone());
            self.crashed = Some(id);
        }
    }

    pub fn new(entries: Vec<Entry>) -> Self {
        let moved = moved_notice_due(&data_dir(), entries.is_empty());
        Self {
            entries,
            moved,
            ..Self::default()
        }
    }

    /// The running ones that have said hello, in list order.
    pub fn ready(&self) -> impl Iterator<Item = (&Entry, &Live, Network)> {
        self.entries.iter().filter_map(|e| {
            let live = self.live.get(&e.id)?;
            Some((e, live, live.network?))
        })
    }

    /// The integration behind `network`.
    pub fn by_network(&self, network: Network) -> Option<(&Entry, &Live)> {
        self.ready()
            .find(|(_, _, n)| *n == network)
            .map(|(e, l, _)| (e, l))
    }

    /// Sends a command to the integration behind `network`; its id, or
    /// `None` if it isn't running.
    /// Whether the integration behind `network` may use `permission`.
    pub fn allows(&self, network: Network, permission: aflos_integration::Permission) -> bool {
        self.live
            .values()
            .any(|l| l.network == Some(network) && l.granted.contains(&permission))
    }

    pub fn live_mut(&mut self, network: Network) -> Option<&mut Live> {
        self.live.values_mut().find(|l| l.network == Some(network))
    }

    /// New devices chosen: kept, and sent to every running integration.
    pub fn set_devices(&mut self, input: Option<String>, output: Option<String>) {
        self.devices = (input, output);
        for handle in self.live.values().filter_map(|l| l.handle.as_ref()) {
            handle.send(Cmd::AudioDevices { input: self.devices.0.clone(), output: self.devices.1.clone() });
        }
    }

    pub fn send(&self, network: Network, cmd: Cmd) -> Option<u64> {
        let (_, live) = self.by_network(network)?;
        live.handle.as_ref().map(|h| h.send(cmd))
    }

    /// Asks for a section's member list, if it keeps them (WhatsApp
    /// doesn't, and would say so each time its Groups tile is opened).
    pub fn members(&self, network: Network, section: &str) {
        let keeps = self.by_network(network).and_then(|(_, l)| l.hello.as_ref()).is_some_and(|h| {
            h.supports.actions.contains(&aflos_integration::Action::Members)
        });
        if keeps {
            self.send(network, Cmd::Members { section: section.to_owned() });
        }
    }
}

/// What the host sends the app about one integration.
#[derive(Debug, Clone)]
pub(crate) enum Update {
    /// Running: the handle to command it.
    Started(host::Handle),
    Report(Report),
}

/// Marks the "no longer built in" notice as read, in `<data>/integrations`.
const MOVED_SEEN: &str = "moved-seen";

/// Whether to say WhatsApp and Discord left Aflos (0.7.0, spec M1): Aflos
/// 0.6 left their folders in `data`, nothing's installed in their place, and
/// it hasn't been said yet. Their old folders are left as they are.
pub(crate) fn moved_notice_due(data: &std::path::Path, none_installed: bool) -> bool {
    let had = data.join("whatsapp").is_dir() || data.join("discord").is_dir();
    had && none_installed && !data.join("integrations").join(MOVED_SEEN).exists()
}

/// What an integration may use: an installed one, what its consent card
/// listed; a bundled or configured one (no card), everything.
pub(crate) fn granted_for(id: &str) -> Vec<aflos_integration::Permission> {
    use aflos_integration::Permission::*;
    match installed_manifest(id) {
        Some(m) => m.permissions,
        None => vec![Microphone, Camera, Screen, Notifications, Files],
    }
}

/// An installed integration's manifest (none for a bundled or configured one).
pub(crate) fn installed_manifest(id: &str) -> Option<aflos_integration::manifest::Manifest> {
    let text = std::fs::read_to_string(dir(id).join(aflos_integration::manifest::FILE)).ok()?;
    toml::from_str(&text).ok()
}

/// Its folders: `<data>/integrations/<id>/data` and `…/files`.
pub(crate) fn dir(id: &str) -> PathBuf {
    data_dir().join("integrations").join(id)
}

pub(crate) fn subscription(state: &App) -> Subscription<Message> {
    let all = &state.integrations;
    let running = all
        .entries
        .iter()
        .filter(|e| !e.off && !all.paused.contains(&e.id));
    Subscription::batch(running.map(|e| {
        let generation = all.generation.get(&e.id).copied().unwrap_or(0);
        Subscription::run_with((e.clone(), generation), events)
    }))
}

/// Runs one integration for as long as its subscription lives.
fn events((entry, _): &(Entry, u32)) -> impl iced::futures::Stream<Item = Message> + use<> {
    let entry = entry.clone();
    iced::stream::channel(
        64,
        async move |mut output: iced::futures::channel::mpsc::Sender<Message>| {
            use iced::futures::SinkExt;
            let dir = dir(&entry.id);
            let hello = Hello {
                protocol: PROTOCOL,
                aflos: env!("CARGO_PKG_VERSION").into(),
                data_dir: dir.join("data"),
                files_dir: dir.join("files"),
                granted: granted_for(&entry.id),
                settings: load_settings(&dir),
            };
            let _ = std::fs::create_dir_all(&hello.files_dir);
            let mut spec = Spec::new(entry.id.clone(), entry.program.clone(), hello);
            spec.args = entry.args.clone();
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let handle = host::start(spec, tx);
            if output
                .send(Message::Integration(
                    entry.id.clone(),
                    Update::Started(handle),
                ))
                .await
                .is_err()
            {
                return;
            }
            while let Some((id, report)) = rx.recv().await {
                if output
                    .send(Message::Integration(id, Update::Report(report)))
                    .await
                    .is_err()
                {
                    break;
                }
            }
        },
    )
}

pub(crate) fn update(state: &mut App, id: String, update: Update) -> Task<Message> {
    // A crash while handling what it sent is named on the next start (T8).
    let _handling = rescue::handling(&id);
    let network = state.integrations.live.get(&id).and_then(|l| l.network);
    let task = match (&update, network) {
        (Update::Report(Report::Event(event)), Some(network)) => {
            chats::on_event(state, network, event)
        }
        _ => Task::none(),
    };
    let new_chats = matches!(update, Update::Report(Report::Event(Event::Chats(_))));
    let ready = matches!(update, Update::Report(Report::Ready(_)));
    state.integrations.apply(id.clone(), update);
    // Started while Aflos is in the background: it holds read marks too.
    if ready
        && !state.window_focused
        && let Some(live) = state.integrations.live.get_mut(&id)
    {
        send_away(live, true);
    }
    sync_session(state);
    if new_chats && let Some(network) = network {
        load_pictures(state, network);
    }
    task
}

/// What the session keeps of integrations for drawing: each one's message
/// actions, for the hover bar.
pub(crate) fn sync_session(state: &mut App) {
    let crate::Screen::LoggedIn(session) = &mut state.screen else {
        return;
    };
    session.int_actions = state
        .integrations
        .ready()
        .filter_map(|(_, live, n)| Some((n, live.hello.as_ref()?.supports.actions.clone())))
        .collect();
}

/// Asks for its chats' and sections' pictures not cached or loading.
fn load_pictures(state: &mut App, network: Network) {
    let crate::Screen::LoggedIn(session) = &mut state.screen else {
        return;
    };
    let Some((_, live)) = state.integrations.by_network(network) else {
        return;
    };
    let keys = live.chats.me_avatar.iter().chain(live.chats.sections.iter().flat_map(|s| {
        s.icon
            .iter()
            .chain(s.chats.iter().filter_map(|c| c.avatar.as_ref()))
    }));
    for key in keys {
        let url = chats::url(network, aflos_integration::FetchForm::Original, key);
        if crate::wants(&mut session.avatars, crate::cache::Kind::Avatar, &url) {
            live.handle.as_ref().map(|h| {
                h.send(Cmd::Fetch {
                    key: key.clone(),
                    form: aflos_integration::FetchForm::Original,
                })
            });
        }
    }
}

/// Who's typing in one of its chats.
pub(crate) fn typing<'a>(state: &'a App, network: Network, chat: &str) -> &'a [String] {
    let Some((_, live)) = state.integrations.by_network(network) else {
        return &[];
    };
    match live.typing.get(chat) {
        Some(names) => names,
        None => self::chat(state, network, chat).map_or(&[], |c| c.typing.as_slice()),
    }
}

impl Integrations {
    /// Keeps what an integration said.
    pub fn apply(&mut self, id: String, update: Update) {
        let live = self.live.entry(id.clone()).or_default();
        match update {
            Update::Started(handle) => live.handle = Some(handle),
            Update::Report(Report::Ready(back)) => {
                live.granted = granted_for(&id);
                self.settings
                    .entry(id.clone())
                    .or_insert_with(|| load_settings(&dir(&id)));
                let slot = aflos_core::networks::register_integration(
                    &id,
                    &back.name,
                    &back.tile.tag,
                    &back.tile.color,
                );
                live.network = Some(Network::Integration(slot));
                live.icon = Some(iced::widget::svg::Handle::from_memory(
                    back.tile.icon_svg.clone().into_bytes(),
                ));
                live.trouble = None;
                // The devices chosen in Aflos, and everyone's volume for us, before any call.
                if let Some(handle) = &live.handle {
                    handle.send(Cmd::AudioDevices { input: self.devices.0.clone(), output: self.devices.1.clone() });
                }
                if let (Some(handle), true) = (&live.handle, back.supports.actions.contains(&aflos_integration::Action::PersonVolume)) {
                    let prefix = format!("{id}/");
                    for (key, (percent, muted)) in self.volumes.range(prefix.clone()..).take_while(|(k, _)| k.starts_with(&prefix)) {
                        let Some((who, kind)) = key[prefix.len()..].rsplit_once('/') else { continue };
                        let percent = if *muted { 0 } else { *percent };
                        handle.send(Cmd::PersonVolume { who: who.to_owned(), percent, stream: kind == "stream" });
                    }
                }
                live.hello = Some(back);
            }
            Update::Report(Report::Restarting { why, .. }) => {
                live.trouble = Some(Trouble::Restarting(why))
            }
            Update::Report(Report::Stopped { why }) => {
                live.trouble = Some(Trouble::Stopped(why));
                live.handle = None;
            }
            Update::Report(Report::Event(event)) => match event {
                Event::Status { state: s, error } => {
                    live.state = Some(s);
                    live.error = error;
                    if s == State::Online {
                        live.sign_in = None;
                        live.sign_in_error = None;
                    }
                }
                Event::SignIn(SignIn::Failed { error }) => live.sign_in_error = Some(error),
                Event::SignIn(step) => {
                    live.sign_in = Some(step);
                    live.sign_in_error = None;
                }
                Event::Chats(chats) => live.chats = chats,
                Event::Typing { chat, who, on } => {
                    let names = live.typing.entry(chat).or_default();
                    names.retain(|n| *n != who);
                    if on {
                        names.push(who);
                    }
                }
                Event::Presence {
                    who,
                    online,
                    last_seen,
                } => {
                    live.presence.insert(who, (online, last_seen));
                }
                // Their message ends their "typing…".
                Event::Notify { chat, .. } => drop(live.typing.remove(&chat)),
                Event::Call { call } => {
                    live.call = call.filter(|c| c.phase != aflos_integration::Phase::Ended)
                }
                Event::Members { section, rows } => drop(live.members.insert(section, rows)),
                Event::Voice(voice) => {
                    live.dismissed
                        .retain(|r| voice.ringing.iter().any(|x| x.room == *r));
                    live.voice = voice;
                }
                // Only while the picker's open: a late answer after Cancel is dropped.
                Event::Sources { screens, .. } if live.sources.is_some() => {
                    live.sources = Some(screens.iter().map(calls::choice).collect());
                }
                // The rest arrive with the panes that show them (PLAN Tasks 5 to 8).
                _ => {}
            },
        }
    }
}

/// What the Accounts panel asks of integrations.
#[derive(Debug, Clone)]
pub(crate) enum Act {
    /// A sign-in form field changed.
    Field(String, String),
    /// The sign-in code changed.
    Code(String),
    /// Send the form, or the code, to the integration behind it.
    Submit(Network),
    /// Start a stopped one again.
    Restart(String),
    /// Turn it off (kept, not run) or back on.
    Off(String, bool),
    /// Remove it: asks once, then does it.
    Remove(String),
    /// The Join by link box changed.
    JoinLink(String),
    /// Join by the link typed.
    Join(Network),
    /// A setting changed (by id and key): kept and sent to it.
    Setting(String, String, serde_json::Value),
    /// A text setting being typed: kept, sent when it's submitted.
    SettingDraft(String, String, String),
    /// After a crash it was handling: remove it, turn it off, or keep it.
    CrashRemove(String),
    CrashOff(String),
    CrashKeep(String),
    /// Start a paused one (after a safe start).
    Resume(String),
    /// Aflos has run long enough: not a start-up crash.
    StartedFine,
    /// Close the safe-start notice.
    SafeSeen,
    /// Close the "WhatsApp and Discord moved" notice, for good.
    MovedSeen,
    /// Look for newer releases of the ones installed from GitHub.
    CheckUpdates,
    UpdatesChecked(
        Vec<(
            String,
            Result<aflos_integration::manifest::Manifest, String>,
        )>,
    ),
    /// Fetch and install its newer release (asking again only if it asks
    /// for more: spec T4).
    Update(String),
    /// The sign-in screen's Integrations list, open or closed.
    Rescue(bool),
    /// The install box's link changed.
    InstallLink(String),
    /// Fetch what the link names, for the person to look at.
    InstallFromLink,
    /// One of Aflos's official integrations, by its link.
    InstallOfficial(String),
    /// Choose a zip on this computer.
    InstallPickZip,
    InstallZipPicked(Option<PathBuf>),
    /// Fetched and checked (or why not): it waits for a yes.
    InstallPrepared(Result<Box<install::Prepared>, String>),
    /// Yes: put it in place and run it.
    InstallConfirm,
    InstallCancel,
    Installed(Result<Entry, String>),
}

/// Settings → Integrations' install box.
#[derive(Debug, Default)]
pub(crate) struct InstallUi {
    pub link: String,
    pub busy: bool,
    /// Fetched, waiting for the person's yes.
    pub pending: Option<Box<install::Prepared>>,
    /// The last outcome, and whether it's a problem.
    pub note: Option<(String, bool)>,
    /// Newer releases found, by id: their version.
    pub updates: HashMap<String, String>,
}

pub(crate) fn act(state: &mut App, act: Act) -> Task<Message> {
    let all = &mut state.integrations;
    if !matches!(act, Act::Remove(_)) {
        all.confirm_remove = None;
    }
    match act {
        Act::Field(name, value) => drop(all.form.insert(name, value)),
        Act::Code(code) => all.code = code,
        Act::JoinLink(link) => all.join_link = link,
        Act::CrashRemove(id) => {
            all.remove(&id);
            all.crashed = None;
            all.paused.remove(&id);
            let entries = all.entries.clone();
            crate::persist(|c| c.integrations = entries);
            let _ = std::fs::remove_dir_all(dir(&id));
        }
        Act::CrashOff(id) => {
            all.set_off(&id, true);
            all.crashed = None;
            all.paused.remove(&id);
            let entries = all.entries.clone();
            crate::persist(|c| c.integrations = entries);
        }
        Act::CrashKeep(id) | Act::Resume(id) => {
            if all.crashed.as_deref() == Some(id.as_str()) {
                all.crashed = None;
            }
            all.paused.remove(&id);
        }
        Act::StartedFine => rescue::started_fine(&data_dir().join("integrations")),
        Act::SafeSeen => all.safe = false,
        Act::MovedSeen => {
            all.moved = false;
            let root = data_dir().join("integrations");
            let _ = std::fs::create_dir_all(&root);
            let _ = std::fs::write(root.join(MOVED_SEEN), "");
        }
        Act::CheckUpdates => {
            let sources: Vec<(String, String)> = all
                .entries
                .iter()
                .filter_map(|e| Some((e.id.clone(), install::source_of(&dir(&e.id))?)))
                .collect();
            if sources.is_empty() {
                return Task::none();
            }
            let check = async move {
                let checks = sources
                    .into_iter()
                    .map(|(id, link)| async move { (id, install::latest(link).await) });
                iced::futures::future::join_all(checks).await
            };
            return Task::perform(check, |found| {
                Message::Integrations(Act::UpdatesChecked(found))
            });
        }
        Act::UpdatesChecked(found) => {
            for (id, latest) in found {
                let installed = installed_manifest(&id);
                match (latest, installed) {
                    (Ok(latest), Some(installed))
                        if install::is_newer(&installed.version, &latest.version) =>
                    {
                        all.install.updates.insert(id, latest.version);
                    }
                    (Ok(_), _) => drop(all.install.updates.remove(&id)),
                    // Offline, or GitHub said no: try again next time.
                    (Err(why), _) => tracing::info!("checking {id} for updates: {why}"),
                }
            }
        }
        Act::Update(id) => {
            let Some(link) = install::source_of(&dir(&id)) else {
                return Task::none();
            };
            (all.install.busy, all.install.note, all.install.pending) = (true, None, None);
            return Task::perform(install::from_github(link), |r| {
                Message::Integrations(Act::InstallPrepared(r.map(Box::new)))
            });
        }
        Act::Rescue(open) => all.rescue_open = open,
        Act::InstallLink(link) => all.install.link = link,
        Act::InstallOfficial(link) => {
            all.install.link = link;
            return self::act(state, Act::InstallFromLink);
        }
        Act::InstallFromLink => {
            let link = all.install.link.trim().to_owned();
            if link.is_empty() || all.install.busy {
                return Task::none();
            }
            (all.install.busy, all.install.note, all.install.pending) = (true, None, None);
            return Task::perform(install::from_github(link), |r| {
                Message::Integrations(Act::InstallPrepared(r.map(Box::new)))
            });
        }
        Act::InstallPickZip => {
            let pick = async {
                let file = rfd::AsyncFileDialog::new()
                    .add_filter("Aflos integration", &["zip"])
                    .pick_file()
                    .await?;
                Some(file.path().to_path_buf())
            };
            return Task::perform(pick, |p| Message::Integrations(Act::InstallZipPicked(p)));
        }
        Act::InstallZipPicked(None) => {}
        Act::InstallZipPicked(Some(path)) => {
            (all.install.busy, all.install.note, all.install.pending) = (true, None, None);
            let read = async move {
                tokio::task::spawn_blocking(move || install::from_zip(path))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
            };
            return Task::perform(read, |r| {
                Message::Integrations(Act::InstallPrepared(r.map(Box::new)))
            });
        }
        Act::InstallPrepared(result) => {
            all.install.busy = false;
            match result {
                // An update asking for nothing new goes straight in (T4).
                Ok(prepared)
                    if installed_manifest(&prepared.manifest.id)
                        .is_some_and(|old| !install::asks_more(&old, &prepared.manifest)) =>
                {
                    all.install.pending = Some(prepared);
                    return self::act(state, Act::InstallConfirm);
                }
                Ok(prepared) => all.install.pending = Some(prepared),
                Err(why) => all.install.note = Some((format!("Couldn't install it: {why}"), true)),
            }
        }
        Act::InstallCancel => all.install.pending = None,
        Act::InstallConfirm => {
            let Some(prepared) = all.install.pending.take() else {
                return Task::none();
            };
            all.install.busy = true;
            let root = data_dir().join("integrations");
            let put = async move {
                tokio::task::spawn_blocking(move || install::install(&prepared, &root))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
            };
            return Task::perform(put, |r| Message::Integrations(Act::Installed(r)));
        }
        Act::Installed(result) => {
            all.install.busy = false;
            match result {
                Ok(entry) => {
                    all.install.updates.remove(&entry.id);
                    let name = entry.id.clone();
                    all.add(entry);
                    all.install.link.clear();
                    all.install.note = Some((
                        format!("Installed {name}. It's starting; sign in from Accounts."),
                        false,
                    ));
                    let entries = all.entries.clone();
                    crate::persist(|c| c.integrations = entries);
                }
                Err(why) => all.install.note = Some((format!("Couldn't install it: {why}"), true)),
            }
        }
        Act::SettingDraft(id, key, text) => {
            let map = all
                .settings
                .entry(id)
                .or_insert_with_key(|id| load_settings(&dir(id)));
            map.insert(key, text.into());
        }
        Act::Setting(id, key, value) => {
            let map = all
                .settings
                .entry(id.clone())
                .or_insert_with_key(|id| load_settings(&dir(id)));
            map.insert(key.clone(), value.clone());
            let saved = save_settings(&dir(&id), map);
            if let Err(e) = &saved {
                tracing::warn!("saving {id}'s settings: {e}");
            }
            crate::saved(saved.is_ok());
            if let Some(network) = all.live.get(&id).and_then(|l| l.network) {
                all.send(network, Cmd::Setting { key, value });
            }
        }
        Act::Join(network) => {
            let link = std::mem::take(&mut all.join_link);
            if !link.trim().is_empty() {
                all.send(
                    network,
                    Cmd::JoinByLink {
                        link: link.trim().to_owned(),
                    },
                );
            }
        }
        Act::Submit(network) => {
            let step = all.by_network(network).and_then(|(_, l)| l.sign_in.clone());
            if let Some(cmd) = step.and_then(|s| sign_in_command(&s, &all.form, &all.code)) {
                all.send(network, cmd);
                all.code.clear();
            }
        }
        Act::Restart(id) => {
            *all.generation.entry(id.clone()).or_default() += 1;
            if let Some(live) = all.live.get_mut(&id) {
                live.trouble = None;
            }
        }
        Act::Off(id, off) => {
            all.set_off(&id, off);
            let entries = all.entries.clone();
            crate::persist(|c| c.integrations = entries);
        }
        Act::Remove(id) => {
            if all.confirm_remove.as_deref() != Some(id.as_str()) {
                all.confirm_remove = Some(id);
                return Task::none();
            }
            all.remove(&id);
            let entries = all.entries.clone();
            crate::persist(|c| c.integrations = entries);
            // Its folder and everything it kept go with it (spec T5).
            let _ = std::fs::remove_dir_all(dir(&id));
        }
    }
    Task::none()
}

impl Integrations {
    pub fn set_off(&mut self, id: &str, off: bool) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            e.off = off;
        }
        if off {
            self.live.remove(id);
        }
    }

    /// Adds an installed one, or replaces its older copy (restarting it).
    pub fn add(&mut self, entry: Entry) {
        match self.entries.iter_mut().find(|e| e.id == entry.id) {
            Some(old) => *old = entry.clone(),
            None => self.entries.push(entry.clone()),
        }
        *self.generation.entry(entry.id).or_default() += 1;
    }

    pub fn remove(&mut self, id: &str) {
        self.entries.retain(|e| e.id != id);
        self.live.remove(id);
        self.confirm_remove = None;
    }
}

/// Its stored settings (`settings.json` in its folder); none if there are
/// none or they can't be read.
pub(crate) fn load_settings(dir: &std::path::Path) -> BTreeMap<String, serde_json::Value> {
    std::fs::read(dir.join("settings.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub(crate) fn save_settings(
    dir: &std::path::Path,
    settings: &BTreeMap<String, serde_json::Value>,
) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let json = serde_json::to_vec_pretty(settings).map_err(std::io::Error::other)?;
    std::fs::write(dir.join("settings.json"), json)
}

/// A setting's value: the stored one, else its default.
pub(crate) fn setting_value(
    stored: Option<&BTreeMap<String, serde_json::Value>>,
    setting: &aflos_integration::Setting,
) -> serde_json::Value {
    use aflos_integration::SettingKind;
    if let Some(v) = stored.and_then(|m| m.get(&setting.key)) {
        return v.clone();
    }
    match &setting.kind {
        SettingKind::Switch { default } => (*default).into(),
        SettingKind::Choice { default, .. } | SettingKind::Text { default } => {
            default.clone().into()
        }
    }
}

/// The command a sign-in step's answer is: the form's fields (only the ones
/// it asked for), or the code. `None` for steps the person finishes
/// elsewhere (a QR code, a web page).
pub(crate) fn sign_in_command(
    step: &SignIn,
    form: &BTreeMap<String, String>,
    code: &str,
) -> Option<Cmd> {
    match step {
        SignIn::Form { fields } => Some(Cmd::SignIn {
            values: fields
                .iter()
                .map(|f| {
                    (
                        f.name.clone(),
                        form.get(&f.name).cloned().unwrap_or_default(),
                    )
                })
                .collect(),
        }),
        SignIn::Code { .. } if !code.trim().is_empty() => Some(Cmd::SignInCode {
            code: code.trim().to_owned(),
        }),
        _ => None,
    }
}

/// Unread messages in integrations' Home chats (muted and archived left
/// out), for Home's badge.
pub(crate) fn home_unread(state: &App) -> u64 {
    let mut unread = 0;
    for live in state
        .integrations
        .live
        .values()
        .filter(|l| l.state == Some(State::Online))
    {
        for chat in live
            .chats
            .sections
            .iter()
            .filter(|s| s.home)
            .flat_map(|s| &s.chats)
        {
            if !chat.muted && !chat.archived {
                unread += chat.unread;
            }
        }
    }
    unread
}

/// Each running integration and how it's linked, for the top bar's chips.
pub(crate) fn links(state: &App) -> Vec<(Network, crate::accounts::Link)> {
    state
        .integrations
        .ready()
        .map(|(_, _, n)| (n, crate::accounts::link(state, n)))
        .collect()
}

/// One of its chats, by id.
pub(crate) fn chat<'a>(
    state: &'a App,
    network: Network,
    id: &str,
) -> Option<&'a aflos_integration::Chat> {
    let (_, live) = state.integrations.by_network(network)?;
    live.chats
        .sections
        .iter()
        .flat_map(|s| &s.chats)
        .find(|c| c.id == id)
}

/// Unread messages across its chats, muted ones left out.
pub(crate) fn unread(live: &Live) -> u64 {
    live.chats
        .sections
        .iter()
        .flat_map(|s| &s.chats)
        .filter(|c| !c.muted && !c.archived)
        .map(|c| c.unread.max(c.mentions))
        .sum()
}

/// Its logo in its colour (or `color`, for an inactive tile).
/// An integration's state in one wording for every screen: its panel,
/// Accounts and the installed list.
pub(crate) fn status_label(entry: &Entry, live: Option<&Live>, p: &crate::theme::Palette) -> (&'static str, iced::Color) {
    use aflos_integration::State;
    match (entry.off, live.and_then(|l| l.trouble.as_ref()), live.and_then(|l| l.state)) {
        (true, _, _) => ("turned off", p.text_muted()),
        (_, Some(Trouble::Stopped(_)), _) => ("▲ stopped", p.danger()),
        (_, Some(_), _) => ("restarting…", p.warning()),
        (_, None, Some(State::Online)) => ("● connected", p.success()),
        (_, None, Some(State::SignedOut)) => ("▲ sign in needed", p.warning()),
        (_, None, Some(State::Offline)) => ("▲ offline", p.warning()),
        (_, None, Some(State::Connecting) | None) => ("connecting…", p.text_muted()),
    }
}

pub(crate) fn logo<'a>(live: &Live, size: f32, color: iced::Color) -> Element<'a, Message> {
    match &live.icon {
        Some(icon) => iced::widget::svg(icon.clone())
            .width(size)
            .height(size)
            .style(move |_, _| iced::widget::svg::Style { color: Some(color) })
            .into(),
        None => ui::icon(ui::Icon::Hash, size, color),
    }
}

/// Its folder's tiles: one per section that isn't Home's (a server, its
/// groups), or, until it's signed in, one tile to sign in from.
pub(crate) fn rail_tiles<'a>(
    session: &'a crate::Session,
    active: Option<(Network, &str)>,
    live: &'a Live,
    network: Network,
    p: &theme::Palette,
    l: &theme::Layout,
) -> Vec<Element<'a, Message>> {
    let color = p.network(network.spec());
    let name = live.hello.as_ref().map_or("", |h| h.name.as_str());
    if live.state != Some(State::Online) {
        let why = match &live.trouble {
            Some(Trouble::Stopped(why) | Trouble::Restarting(why)) => format!("{name}: {why}"),
            // UI-POLISH §10's words, so connecting doesn't read as signed out.
            None => match live.state {
                Some(State::SignedOut) => format!("{name}: sign in needed"),
                Some(State::Offline) => format!("{name}: offline"),
                _ => format!("{name}: connecting…"),
            },
        };
        let tile = crate::rail_tile(
            logo(live, 20.0, p.text_muted()),
            false,
            Some(Message::AccountsOpen(network.spec().id)),
            p,
            l,
        );
        return vec![
            ui::tip(tile, why, iced::widget::tooltip::Position::Right, p, l),
        ];
    }
    // Join a server by its invite, first under its logo.
    let joins = live
        .hello
        .as_ref()
        .is_some_and(|h| h.supports.actions.contains(&aflos_integration::Action::JoinByLink));
    let join = joins.then(|| {
        ui::tip(
            crate::rail_tile(
                ui::icon(ui::Icon::Plus, 18.0, color),
                false,
                Some(Message::OpenJoinServer(network)),
                p,
                l,
            ),
            format!("Join a {name} server"),
            iced::widget::tooltip::Position::Right,
            p,
            l,
        )
    });
    join.into_iter().chain(live.chats
        .sections
        .iter()
        .filter(|s| !s.home)
        .map(|section| {
            let active = active == Some((network, section.id.as_str()));
            let unread: u64 = section
                .chats
                .iter()
                .filter(|c| !c.muted)
                .map(|c| c.unread.max(c.mentions))
                .sum();
            // Its picture (a server's icon), else its initials.
            let url = section
                .icon
                .as_deref()
                .map(|k| chats::url(network, aflos_integration::FetchForm::Original, k));
            let face: Element<'a, Message> = match crate::web_picture(session, url.as_deref()) {
                Some(handle) => iced::widget::image(handle.clone())
                    .width(40)
                    .height(40)
                    .border_radius((l.rounding - 2.0).max(0.0))
                    .content_fit(iced::ContentFit::Cover)
                    .into(),
                None => ui::mono_bold(
                    crate::initials(&section.name),
                    ui::T_UI,
                    if active { color } else { p.text() },
                )
                .into(),
            };
            let tile = crate::rail_tile(
                face,
                active,
                Some(Message::IntegrationSection(network, section.id.clone())),
                p,
                l,
            );
            ui::tip(column![crate::rail_badge(tile, unread, p)].align_x(iced::Alignment::Center), section.name.clone(), iced::widget::tooltip::Position::Right, p, l)
        }))
        .collect()
}

pub(crate) mod calls;
pub(crate) mod chats;
pub(crate) mod install;
pub(crate) mod page;
mod panel;
pub(crate) mod panes;
pub(crate) mod rescue;
pub(crate) use panel::panel;

#[cfg(test)]
mod tests;
