//! The Aflos integration protocol (SPEC-integrations) at aflos-dc's edge.
//!
//! Protocol commands become this helper's own calls (`{fn, args}`), and its
//! reports (`emit(binding, payload)`) become protocol events. Discord's own
//! code stays as it was; this is the only place that knows the protocol.

use aflos_integration as ai;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Mutex;

/// What a protocol command turned into.
pub enum Turned {
    /// One of this helper's own calls.
    Call {
        func: String,
        args: Vec<String>,
    },
    /// Nothing to do beyond the reply already sent.
    Done,
    Quit,
}

#[derive(Default)]
struct Edge {
    me: String,
    files: PathBuf,
    /// Our voice state, so mute and deafen (toggles here) go the right way.
    muted: bool,
    deafened: bool,
    /// Attachments' file names, by fetch key, to write them under.
    names: HashMap<String, String>,
    /// Fetches waiting, by URL.
    fetches: HashMap<String, ai::FetchForm>,
    /// Commands waiting on a report: a DM being opened, invites, files.
    dm: Option<u64>,
    invites: VecDeque<u64>,
    files_sent: VecDeque<u64>,
    /// The section whose member list was asked for, and the last one sent.
    members: Option<String>,
    sent_members: Option<Value>,
    /// The video settings, as `videoQuality` takes them.
    video: BTreeMap<String, Value>,
    signed_in: bool,
    /// The sign-in form went out (once a sign-in, so its error stays up).
    form_sent: bool,
    /// Discord wanted a captcha for the password: sign-in is by QR code
    /// now, the latest one here, with the last error kept under it.
    qr: Option<String>,
    qr_mode: bool,
    qr_error: Option<String>,
}

static EDGE: Mutex<Option<Edge>> = Mutex::new(None);

fn edge<T>(f: impl FnOnce(&mut Edge) -> T) -> T {
    let mut guard = EDGE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(Edge::default))
}

pub fn send(event: &ai::Event) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", event.to_line());
    let _ = out.flush();
}

fn reply(id: u64, result: Result<(), String>) {
    send(&ai::Event::Reply {
        id,
        ok: result.is_ok(),
        error: result.err(),
    });
}

/// Its rail logo (the file starts with a credit comment, left out).
const ICON: &str = include_str!("../assets/discord.svg");

/// The camera and screen settings: (key, label, choices), choices as
/// (value, label). Kept to what Discord's tiers allow (SPEC-voice-quality).
/// A video setting: key, label, choices as (value, label).
type VideoSetting = (&'static str, &'static str, &'static [(u64, &'static str)]);

const VIDEO: [VideoSetting; 6] = [
    (
        "camera_height",
        "Camera resolution",
        &[(480, "480p"), (720, "720p"), (1080, "1080p")],
    ),
    (
        "camera_fps",
        "Camera frame rate",
        &[(15, "15 fps"), (30, "30 fps")],
    ),
    ("camera_bitrate", "Camera bitrate", BITRATES),
    (
        "screen_height",
        "Screen share resolution",
        &[(480, "480p"), (720, "720p"), (1080, "1080p"), (0, "Source")],
    ),
    (
        "screen_fps",
        "Screen share frame rate",
        &[(5, "5 fps"), (15, "15 fps"), (30, "30 fps"), (60, "60 fps")],
    ),
    ("screen_bitrate", "Screen share bitrate", BITRATES),
];
const BITRATES: &[(u64, &str)] = &[
    (0, "Auto"),
    (500_000, "0.5 Mb/s"),
    (1_000_000, "1 Mb/s"),
    (2_000_000, "2 Mb/s"),
    (2_500_000, "2.5 Mb/s"),
    (4_000_000, "4 Mb/s"),
    (8_000_000, "8 Mb/s"),
];
/// The defaults: 720p 30 fps camera at 2 Mb/s, 1080p 15 fps screen at 2.5.
const VIDEO_DEFAULTS: [u64; 6] = [720, 30, 2_000_000, 1080, 15, 2_500_000];

/// Reads Aflos's hello (the first line), answers it, and returns it.
pub fn handshake() -> Option<ai::Hello> {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).ok()?;
    let ai::Command {
        body: ai::Cmd::Hello(hello),
        ..
    } = ai::Command::from_line(&line)?
    else {
        return None;
    };
    if let Err(e) = ai::check_version(hello.protocol) {
        log::warn!("Aflos speaks another protocol: {e}");
    }
    edge(|e| {
        e.files = hello.files_dir.clone();
        e.video = hello.settings.clone();
    });
    let _ = std::fs::create_dir_all(&hello.files_dir);
    send(&ai::Event::Hello(hello_back()));
    send(&ai::Event::Status {
        state: ai::State::Connecting,
        error: None,
    });
    Some(hello)
}

pub fn hello_back() -> ai::HelloBack {
    use ai::Action::*;
    let settings = VIDEO
        .iter()
        .zip(VIDEO_DEFAULTS)
        .map(|((key, label, choices), default)| ai::Setting {
            key: (*key).into(),
            label: (*label).into(),
            help: None,
            kind: ai::SettingKind::Choice {
                choices: choices
                    .iter()
                    .map(|(v, l)| (v.to_string(), (*l).into()))
                    .collect(),
                default: default.to_string(),
            },
        })
        .collect();
    ai::HelloBack {
        protocol: ai::PROTOCOL,
        name: "Discord".into(),
        tile: ai::Tile {
            icon_svg: ICON[ICON.find("<svg").unwrap_or(0)..].into(),
            tag: "dc".into(),
            color: "#9aa6f5".into(),
        },
        supports: ai::Supports {
            sign_in: vec![ai::SignInKind::Form, ai::SignInKind::Code],
            actions: vec![Send, SendFiles, StartChat, JoinByLink, Members],
            calls: Some(ai::Calls {
                video: true,
                screen: true,
                voice_rooms: true,
                streams: true,
            }),
            settings,
        },
    }
}

/// The video settings as `videoQuality` takes them (a setting not set yet
/// has its default).
pub fn video_quality() -> String {
    let video = edge(|e| e.video.clone());
    let value = |i: usize| {
        let key = VIDEO[i].0;
        video
            .get(key)
            .and_then(|v| v.as_str()?.parse::<u64>().ok())
            .unwrap_or(VIDEO_DEFAULTS[i])
    };
    json!({
        "camera": { "height": value(0), "fps": value(1), "bitrate": value(2) },
        "screen": { "height": value(3), "fps": value(4), "bitrate": value(5) },
    })
    .to_string()
}

fn flag(on: bool) -> String {
    if on { "true" } else { "false" }.into()
}

fn call(func: &str, args: impl IntoIterator<Item = String>) -> Turned {
    Turned::Call {
        func: func.into(),
        args: args.into_iter().collect(),
    }
}

/// A protocol line from Aflos, as this helper's own call. Commands that
/// get no report of their own are answered here.
pub fn turn(line: &str) -> Option<Turned> {
    let ai::Command { id, body } = ai::Command::from_line(line)?;
    use ai::Cmd as C;
    let ok = |t: Turned| {
        reply(id, Ok(()));
        t
    };
    Some(match body {
        // Discord marks nothing read on its own: nothing to hold while away.
        C::Hello(_) | C::Ping | C::AudioDevices { .. } | C::Away { .. } => ok(Turned::Done),
        C::Quit => Turned::Quit,
        C::SignIn { values } => {
            let field = |k: &str| values.get(k).cloned().unwrap_or_default();
            ok(call("login", [field("email"), field("password")]))
        }
        C::SignInCode { code } => ok(call("loginCode", [code])),
        C::SignOut => ok(call("signOut", [])),
        C::Open { chat } => ok(call("open", chat)),
        C::Send { chat, text, .. } => ok(call("send", [chat, text])),
        // Answered on `dcFileSent`.
        C::SendFile { chat, path, caption } => match std::fs::read(&path) {
            Ok(data) => {
                edge(|e| e.files_sent.push_back(id));
                let name = ai::sent_name(&path);
                let mime = ai::mime_of(&name).to_owned();
                call("sendFile", [chat, name, mime, B64.encode(data), caption])
            }
            Err(e) => {
                reply(id, Err(format!("couldn't read the file: {e}")));
                Turned::Done
            }
        },
        C::Fetch { key, form } => {
            reply(id, Ok(()));
            edge(|e| e.fetches.insert(key.clone(), form));
            call("fetchMedia", [key])
        }
        C::Members { section } => {
            edge(|e| {
                e.members = Some(section.clone());
                e.sent_members = None;
            });
            ok(call("members", [section]))
        }
        C::StartChat { who } => {
            edge(|e| e.dm = Some(id));
            call("openDm", [who])
        }
        C::JoinByLink { link } => {
            edge(|e| e.invites.push_back(id));
            call("acceptInvite", [link])
        }
        // A DM call is its voice channel; answering a ring is joining it.
        C::Join { room } | C::CallStart { chat: room, .. } => ok(call("join", [room])),
        C::Leave | C::CallEnd | C::CallDecline => ok(call("leave", [])),
        C::Mute { on } => ok(if edge(|e| e.muted) != on {
            call("toggleMute", [])
        } else {
            Turned::Done
        }),
        C::Deafen { on } => ok(if edge(|e| e.deafened) != on {
            call("toggleDeaf", [])
        } else {
            Turned::Done
        }),
        C::Camera { on } => ok(call("setVideo", [flag(on)])),
        C::Screen { on, .. } => ok(call("shareScreen", [flag(on)])),
        // Discord shares the whole screen: one choice.
        C::Sources => {
            reply(id, Ok(()));
            let screen = ai::Source {
                id: "screen".into(),
                name: "Your screen".into(),
                thumbnail: None,
            };
            send(&ai::Event::Sources {
                cameras: Vec::new(),
                screens: vec![screen],
            });
            Turned::Done
        }
        C::Watch { stream, on } => ok(call(
            if on { "watchStream" } else { "stopWatching" },
            [stream],
        )),
        C::Setting { key, value } => {
            edge(|e| e.video.insert(key, value));
            ok(call("videoQuality", [video_quality()]))
        }
        _ => {
            reply(id, Err("Discord doesn't do that".into()));
            Turned::Done
        }
    })
}

/// One of this helper's reports, as protocol events.
pub fn emit(binding: &str, payload: &Value) {
    let s = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let error = || payload["error"].as_str().map(str::to_owned);
    match binding {
        "meshQr" => {
            // Signing in is by password, until Discord wants a captcha for it:
            // then by QR code (`qr_mode`), each new code replacing the last.
            let svg = s(&payload["svg"]);
            let (qr_mode, first) = edge(|e| {
                e.qr = Some(svg);
                (e.qr_mode, !e.signed_in && !std::mem::replace(&mut e.form_sent, true))
            });
            if qr_mode {
                send_qr();
            } else if first {
                send(&ai::Event::Status { state: ai::State::SignedOut, error: None });
                send(&ai::Event::SignIn(sign_in_form()));
            }
        }
        "meshLogin" => match payload["state"].as_str() {
            Some("code") => send(&ai::Event::SignIn(ai::SignIn::Code {
                prompt: "Discord sent you a code (your authenticator app or a text). Type it here.".into(),
            })),
            _ => {
                let error = error().unwrap_or_else(|| "That didn't work.".into());
                // ponytail: matches login.rs's own wording; a variant if more reasons switch to QR.
                let qr_mode = edge(|e| {
                    e.qr_mode |= error.contains("captcha");
                    e.qr_error = Some(error.clone());
                    e.qr_mode
                });
                if qr_mode {
                    send_qr();
                } else {
                    send(&ai::Event::SignIn(ai::SignIn::Failed { error }));
                }
            }
        },
        "dcReady" => {
            edge(|e| {
                (e.signed_in, e.form_sent, e.qr_mode) = (true, false, false);
                e.qr_error = None;
            });
            send(&ai::Event::Status { state: ai::State::Online, error: None });
        }
        "meshEmit" => {
            let me = payload["me"]["id"].as_str().unwrap_or_default().to_owned();
            let voice = &payload["voice"];
            edge(|e| {
                e.me = me;
                e.muted = voice["self_mute"].as_bool().unwrap_or(false);
                e.deafened = voice["self_deaf"].as_bool().unwrap_or(false);
            });
            send(&ai::Event::Chats(chats(payload)));
            send(&ai::Event::Voice(voice_of(payload)));
            members(payload);
        }
        "meshMessages" => {
            let me = edge(|e| e.me.clone());
            let messages = payload["messages"].as_array().map(|m| m.iter().map(|m| message(m, &me)).collect()).unwrap_or_default();
            send(&ai::Event::Messages { chat: s(&payload["channel_id"]), messages });
        }
        "meshNotify" => send(&ai::Event::Notify {
            chat: s(&payload["channel_id"]),
            title: s(&payload["title"]),
            body: s(&payload["body"]),
        }),
        "meshMedia" => {
            let key = s(&payload["url"]);
            let Some(form) = edge(|e| e.fetches.remove(&key)) else { return };
            let result = match payload["data"].as_str().and_then(|b| B64.decode(b).ok()) {
                Some(bytes) => write(&key, &bytes),
                None => Err(error().unwrap_or_else(|| "couldn't get it".into())),
            };
            let result = match result {
                Ok(path) => ai::Fetched::Done { path, delay_ms: None },
                Err(error) => ai::Fetched::Failed { error },
            };
            send(&ai::Event::Fetched { key, form, result });
        }
        "meshDmOpened" => {
            let id = edge(|e| e.dm.take()).unwrap_or(0);
            reply(id, Ok(()));
            send(&ai::Event::Show { chat: s(&payload["id"]) });
        }
        "dcFileSent" => reply(edge(|e| e.files_sent.pop_front()).unwrap_or(0), error().map_or(Ok(()), Err)),
        "meshInvite" => match payload["state"].as_str() {
            Some("joined") => reply(edge(|e| e.invites.pop_front()).unwrap_or(0), Ok(())),
            Some("failed") => reply(edge(|e| e.invites.pop_front()).unwrap_or(0), Err(error().unwrap_or_default())),
            _ => {}
        },
        "meshVideo" => {
            // The protocol names tracks by member: `<id>`, `<id>:screen`.
            let raw = s(&payload["id"]);
            let track = match (raw.strip_prefix("stream-"), raw.strip_prefix("dc-")) {
                (Some(id), _) => format!("{id}:screen"),
                (_, Some(id)) => id.to_owned(),
                _ => raw,
            };
            if payload["ended"].as_bool() == Some(true) {
                send(&ai::Event::VideoEnded { track });
            } else {
                send(&ai::Event::Video { track, local: payload["local"].as_bool().unwrap_or(false), jpeg: s(&payload["jpeg"]) });
            }
        }
        "dcVideoQuality" if payload["capped"].as_bool() == Some(true) => reply(
            0,
            Err("Your Discord plan caps these settings (without Nitro, screen share stays at 720p 30 fps)".into()),
        ),
        other => log::debug!("not passed on: {other}"),
    }
}

/// The QR sign-in step: the latest code, the last error under it (a new
/// step clears the one shown).
fn send_qr() {
    let (svg, error) = edge(|e| (e.qr.clone(), e.qr_error.clone()));
    send(&ai::Event::SignIn(ai::SignIn::Qr { png: None, svg }));
    if let Some(error) = error {
        send(&ai::Event::SignIn(ai::SignIn::Failed { error }));
    }
}

fn sign_in_form() -> ai::SignIn {
    ai::SignIn::Form {
        fields: vec![
            ai::Field {
                name: "email".into(),
                label: "Email or phone".into(),
                secret: false,
            },
            ai::Field {
                name: "password".into(),
                label: "Password".into(),
                secret: true,
            },
        ],
    }
}

/// Writes a fetched file into the files folder: an attachment under its own
/// name, anything else under its key.
fn write(key: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let safe = |s: &str| -> String {
        s.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '-' | '.') {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    };
    let (files, name) = edge(|e| (e.files.clone(), e.names.get(key).cloned()));
    let path = match name {
        Some(name) => {
            let dir = files.join(format!("file-{:x}", hash(key)));
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            dir.join(safe(&name))
        }
        None => files.join(format!("{:x}.img", hash(key))),
    };
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

fn hash(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

/// DMs (Aflos's Home) and a section per server: its text channels under
/// their categories, its voice channels as rooms.
fn chats(snap: &Value) -> ai::Chats {
    let str_of = |v: &Value| v.as_str().map(str::to_owned);
    let names = |v: &Value| -> Vec<String> {
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| n.as_str().map(str::to_owned))
            .collect()
    };
    let dms = snap["dms"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|d| ai::Chat {
            id: d["id"].as_str().unwrap_or_default().to_owned(),
            name: d["name"].as_str().unwrap_or_default().to_owned(),
            kind: if d["recipient_id"].is_string() {
                ai::ChatKind::Direct
            } else {
                ai::ChatKind::Group
            },
            avatar: str_of(&d["avatar"]),
            unread: u64::from(d["unread"].as_bool().unwrap_or(false)),
            mentions: d["mentions"].as_u64().unwrap_or(0),
            last_ms: d["last_ms"].as_u64().unwrap_or(0),
            typing: names(&d["typing"]),
            status: str_of(&d["status"]),
            ..ai::Chat::default()
        })
        .collect();
    let mut sections = vec![ai::Section {
        id: "dms".into(),
        name: "Direct messages".into(),
        home: true,
        chats: dms,
        ..ai::Section::default()
    }];
    for g in snap["guilds"].as_array().into_iter().flatten() {
        let chats = g["text_channels"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| ai::Chat {
                id: c["id"].as_str().unwrap_or_default().to_owned(),
                name: c["name"].as_str().unwrap_or_default().to_owned(),
                kind: ai::ChatKind::Channel,
                category: str_of(&c["category"]),
                unread: u64::from(c["unread"].as_bool().unwrap_or(false)),
                mentions: c["mentions"].as_u64().unwrap_or(0),
                locked: c["locked"].as_bool().unwrap_or(false),
                typing: names(&c["typing"]),
                ..ai::Chat::default()
            })
            .collect();
        let rooms = g["voice_channels"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| ai::Room {
                id: c["id"].as_str().unwrap_or_default().to_owned(),
                name: c["name"].as_str().unwrap_or_default().to_owned(),
                category: str_of(&c["category"]),
                members: c["members"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(member)
                    .collect(),
                locked: c["locked"].as_bool().unwrap_or(false),
            })
            .collect();
        sections.push(ai::Section {
            id: g["id"].as_str().unwrap_or_default().to_owned(),
            name: g["name"].as_str().unwrap_or_default().to_owned(),
            home: false,
            icon: str_of(&g["icon"]),
            chats,
            rooms,
        });
    }
    ai::Chats {
        me: snap["me"]["id"].as_str().unwrap_or_default().to_owned(),
        sections,
    }
}

fn member(m: &Value) -> ai::Member {
    ai::Member {
        id: m["id"].as_str().unwrap_or_default().to_owned(),
        name: m["name"].as_str().unwrap_or_default().to_owned(),
        avatar: m["avatar"].as_str().map(str::to_owned),
        speaking: m["speaking"].as_bool().unwrap_or(false),
        muted: m["mute"].as_bool().unwrap_or(false),
        deafened: m["deaf"].as_bool().unwrap_or(false),
    }
}

fn voice_of(snap: &Value) -> ai::Voice {
    let v = &snap["voice"];
    let b = |k: &str| v[k].as_bool().unwrap_or(false);
    ai::Voice {
        room: v["channel_id"].as_str().map(str::to_owned),
        room_name: v["channel_name"].as_str().unwrap_or_default().to_owned(),
        connected: v["channel_id"].is_string(),
        muted: b("self_mute"),
        deafened: b("self_deaf"),
        camera: b("self_video"),
        screen: b("self_stream"),
        members: v["members"]
            .as_array()
            .into_iter()
            .flatten()
            .map(member)
            .collect(),
        streams: v["streams"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|s| ai::Stream {
                id: s["owner_id"].as_str().unwrap_or_default().to_owned(),
                name: s["name"].as_str().unwrap_or_default().to_owned(),
                watching: s["watching"].as_bool().unwrap_or(false),
            })
            .collect(),
        ringing: snap["ringing"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| ai::Ring {
                room: r["channel_id"].as_str().unwrap_or_default().to_owned(),
                name: r["name"].as_str().unwrap_or_default().to_owned(),
            })
            .collect(),
    }
}

/// The member list asked for, once it's in the snapshot (and when it changes).
fn members(snap: &Value) {
    let Some(section) = edge(|e| e.members.clone()) else {
        return;
    };
    let Some(guild) = snap["guilds"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|g| g["id"].as_str() == Some(section.as_str()))
    else {
        return;
    };
    let list = &guild["member_list"];
    if list.as_array().is_none_or(Vec::is_empty) || edge(|e| e.sent_members.as_ref() == Some(list))
    {
        return;
    }
    edge(|e| e.sent_members = Some(list.clone()));
    let rows = list
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| match r["group"].as_str() {
            Some(name) => ai::MemberRow::Group {
                name: name.to_owned(),
                count: r["count"].as_u64().unwrap_or(0),
            },
            None => ai::MemberRow::Person {
                id: r["id"].as_str().unwrap_or_default().to_owned(),
                name: r["name"].as_str().unwrap_or_default().to_owned(),
                avatar: r["avatar"].as_str().map(str::to_owned),
                status: r["status"].as_str().map(str::to_owned),
            },
        })
        .collect();
    send(&ai::Event::Members { section, rows });
}

/// A channel message, as the protocol's: pictures (shown from Discord's
/// smaller copy) and files from its attachments.
fn message(m: &Value, me: &str) -> ai::Message {
    let s = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let media = m["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| {
            let (url, name) = (s(&a["url"]), s(&a["filename"]));
            let picture = a["width"].is_u64() || a["preview"].is_string();
            let key = if picture {
                a["preview"]
                    .as_str()
                    .map_or_else(|| url.clone(), str::to_owned)
            } else {
                url
            };
            if !picture {
                edge(|e| e.names.insert(key.clone(), name.clone()));
            }
            ai::Media {
                key,
                kind: if picture {
                    ai::MediaKind::Image
                } else {
                    ai::MediaKind::File
                },
                name,
                size: a["size"].as_u64(),
                width: a["width"].as_u64(),
                height: a["height"].as_u64(),
                ..ai::Media::default()
            }
        })
        .collect();
    let author_id = s(&m["author_id"]);
    ai::Message {
        mine: !me.is_empty() && author_id == me,
        id: s(&m["id"]),
        author: s(&m["author"]),
        author_id,
        avatar: m["avatar"].as_str().map(str::to_owned),
        text: s(&m["content"]),
        system: m["system"].as_bool().unwrap_or(false),
        at_ms: m["timestamp_ms"].as_u64().unwrap_or(0),
        media,
        ..ai::Message::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> Value {
        json!({
            "me": { "id": "1", "name": "Me" },
            "voice": {
                "channel_id": "v1", "guild_id": "g1", "channel_name": "Lounge", "connection": "RTC_CONNECTED",
                "self_mute": true, "self_deaf": false, "self_video": false, "self_stream": false,
                "streams": [ { "owner_id": "2", "name": "Ann", "watching": false } ],
                "members": [ { "id": "2", "name": "Ann", "avatar": null, "speaking": true, "mute": false, "deaf": false } ]
            },
            "guilds": [ {
                "id": "g1", "name": "Band", "icon": "https://cdn.discordapp.com/icons/g1/x.png?size=64",
                "text_channels": [ { "id": "t1", "name": "general", "category": "Text", "locked": false, "unread": true, "mentions": 2, "typing": ["Ann"] } ],
                "voice_channels": [ { "id": "v1", "name": "Lounge", "category": null, "members": [], "locked": false } ],
                "member_list": [ { "group": "Online", "count": 1 }, { "id": "2", "name": "Ann", "avatar": null, "status": "online" } ]
            } ],
            "dms": [
                { "id": "d1", "name": "Ann", "recipient_id": "2", "avatar": null, "last_ms": 9, "unread": true, "mentions": 1, "status": "idle", "typing": [] },
                { "id": "d2", "name": "Group", "recipient_id": null, "last_ms": 3, "unread": false, "mentions": 0, "typing": [] }
            ],
            "ringing": [ { "channel_id": "d1", "name": "Ann" } ]
        })
    }

    #[test]
    fn a_snapshot_becomes_dms_at_home_and_a_section_per_server() {
        let c = chats(&snapshot());
        assert_eq!(c.me, "1");
        let (dms, band) = (&c.sections[0], &c.sections[1]);
        assert!(dms.home && !band.home);
        assert_eq!(dms.chats[0].kind, ai::ChatKind::Direct);
        assert_eq!(dms.chats[1].kind, ai::ChatKind::Group);
        assert_eq!(
            (dms.chats[0].unread, dms.chats[0].status.as_deref()),
            (1, Some("idle"))
        );
        assert_eq!(band.chats[0].category.as_deref(), Some("Text"));
        assert_eq!(
            (band.chats[0].mentions, band.chats[0].typing.as_slice()),
            (2, &["Ann".to_string()][..])
        );
        assert_eq!(band.rooms[0].id, "v1");
        assert!(
            band.icon
                .as_deref()
                .is_some_and(|i| i.contains("/icons/g1/"))
        );
    }

    #[test]
    fn voice_state_streams_and_rings() {
        let v = voice_of(&snapshot());
        assert!(v.connected && v.muted && !v.deafened);
        assert_eq!(v.room.as_deref(), Some("v1"));
        assert_eq!(v.streams[0].id, "2");
        assert!(v.members[0].speaking);
        assert_eq!(v.ringing[0].room, "d1");
    }

    #[test]
    fn pictures_show_from_the_smaller_copy_and_files_keep_their_names() {
        let m = json!({
            "id": "m1", "author_id": "1", "author": "Me", "content": "hi", "system": false, "timestamp_ms": 5,
            "attachments": [
                { "filename": "a.png", "url": "https://cdn/a.png", "preview": "https://media/a.png?w=400", "width": 800, "height": 600, "size": 10 },
                { "filename": "notes.pdf", "url": "https://cdn/notes.pdf", "size": 99 }
            ]
        });
        let got = message(&m, "1");
        assert!(got.mine);
        assert_eq!(
            (got.media[0].key.as_str(), got.media[0].kind),
            ("https://media/a.png?w=400", ai::MediaKind::Image)
        );
        assert_eq!(
            (got.media[1].key.as_str(), got.media[1].kind),
            ("https://cdn/notes.pdf", ai::MediaKind::File)
        );
        assert_eq!(
            edge(|e| e.names.get("https://cdn/notes.pdf").cloned()).as_deref(),
            Some("notes.pdf")
        );
    }

    #[test]
    fn video_settings_fill_in_their_defaults() {
        edge(|e| e.video.clear());
        let v: Value = serde_json::from_str(&video_quality()).unwrap();
        assert_eq!(
            v["camera"],
            json!({ "height": 720, "fps": 30, "bitrate": 2_000_000 })
        );
        edge(|e| e.video.insert("screen_fps".into(), json!("60")));
        let v: Value = serde_json::from_str(&video_quality()).unwrap();
        assert_eq!(v["screen"]["fps"], 60);
        assert_eq!(hello_back().supports.settings.len(), 6);
    }

    #[test]
    fn files_go_out_under_their_own_name() {
        let path = std::env::temp_dir().join(format!("out-{}-0-cat pic.png", std::process::id()));
        std::fs::write(&path, b"png").unwrap();
        let line = ai::Command {
            id: 7,
            body: ai::Cmd::SendFile { chat: "t1".into(), path: path.clone(), caption: "look".into() },
        }
        .to_line();
        let Some(Turned::Call { func, args }) = turn(&line) else { panic!("not a call") };
        let _ = std::fs::remove_file(&path);
        assert_eq!(func, "sendFile");
        assert_eq!(args, ["t1", "cat pic.png", "image/png", &B64.encode(b"png"), "look"]);
        assert_eq!(edge(|e| e.files_sent.pop_back()), Some(7));
        assert!(hello_back().supports.actions.contains(&ai::Action::SendFiles));
    }

    #[test]
    fn a_captcha_turns_sign_in_to_the_qr_code() {
        let qr_mode = || edge(|e| e.qr_mode);
        emit("meshQr", &json!({ "svg": "<svg>a</svg>" }));
        emit("meshLogin", &json!({ "state": "failed", "error": "Login or password is invalid." }));
        assert!(!qr_mode(), "a wrong password keeps the form");
        emit("meshLogin", &json!({ "state": "failed", "error": "Discord wants a captcha for this sign-in" }));
        assert!(qr_mode());
        emit("meshQr", &json!({ "svg": "<svg>b</svg>" }));
        assert_eq!(edge(|e| e.qr.clone()).as_deref(), Some("<svg>b</svg>"));
        assert!(edge(|e| e.qr_error.clone()).is_some_and(|e| e.contains("captcha")), "the reason stays under a new code");
        emit("dcReady", &json!({}));
        assert!(!qr_mode() && edge(|e| e.qr_error.is_none()));
    }
}
