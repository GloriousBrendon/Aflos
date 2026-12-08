//! aflos-dc: Discord for Aflos, natively (no browser engine).
//!
//! An Aflos integration (SPEC-integrations): it speaks the integration
//! protocol on stdin and stdout (`proto`), its data in the folder Aflos's
//! hello names (or `--data <dir>`). Logs go to stderr.
//!
//! Login is remote-auth (QR) or a stored token; the gateway keeps the snapshot
//! current; songbird does voice (RTP/Opus, GCM, DAVE). Video/screen-share are
//! not implemented here (see the report); those commands are accepted and
//! no-op so Aflos never stalls on them.

mod audio;
mod gateway;
mod login;
mod proto;
mod rest;
// The vendored songbird's H264 reassembler (Discord video), tested here:
// a patched crate's own tests don't run outside its workspace.
#[cfg(test)]
#[path = "../vendor/songbird/src/driver/tasks/udp_rx/h264.rs"]
mod songbird_h264;
mod voice;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::{Mutex, mpsc};

use gateway::State;
use rest::Rest;
use voice::Voice;

/// One of this helper's own calls (`proto` turns protocol commands into these).
#[derive(Debug)]
struct Cmd {
    func: String,
    args: Vec<String>,
}

/// A protocol line from Aflos: one of this helper's calls, or `Err(())` to
/// quit; `Ok(None)` when there's nothing to do.
fn parse_cmd(line: &str) -> Result<Option<Cmd>, ()> {
    match proto::turn(line) {
        Some(proto::Turned::Call { func, args }) => Ok(Some(Cmd { func, args })),
        Some(proto::Turned::Quit) => Err(()),
        Some(proto::Turned::Done) | None => Ok(None),
    }
}

/// A report: `proto` sends it to Aflos as protocol events.
fn emit(binding: &str, payload: &Value) {
    proto::emit(binding, payload);
}

/// `--data <dir>` if given (Aflos 0.6's folder, kept while it's bundled),
/// else the folder Aflos's hello names.
fn data_dir(hello: Option<&aflos_integration::Hello>) -> PathBuf {
    let args: Vec<String> = std::env::args().collect();
    let dir = args.iter().position(|a| a == "--data").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    dir.or_else(|| hello.map(|h| h.data_dir.clone())).unwrap_or_else(|| PathBuf::from("."))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).target(env_logger::Target::Stderr).init();
    #[cfg(windows)]
    {
        // 1 ms timer resolution, so the audio drain's sleeps stay fine-grained.
        #[link(name = "winmm")]
        unsafe extern "system" {
            fn timeBeginPeriod(period: u32) -> u32;
        }
        unsafe { timeBeginPeriod(1) };
    }

    // Aflos says hello first; nothing else runs until it has.
    let hello = proto::handshake();
    let dir = data_dir(hello.as_ref());
    std::fs::create_dir_all(&dir)?;

    // stdin on a plain thread: a blocked async read would hold up shutdown.
    let (cmd_tx, mut cmds) = mpsc::unbounded_channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines() {
            let Ok(line) = line else { break };
            if cmd_tx.send(line).is_err() {
                break;
            }
        }
    });

    loop {
        let token = match login::load_token(&dir) {
            Some(t) => t,
            None => {
                if !show_qr_until_linked(&dir, &mut cmds).await {
                    return Ok(()); // stdin closed: Aflos is gone
                }
                // Couldn't store it (logged): link again rather than crash.
                let Some(t) = login::load_token(&dir) else { continue };
                t
            }
        };
        match run_session(&dir, token, &mut cmds).await {
            SessionEnd::StdinClosed => return Ok(()),
            SessionEnd::SignedOut => {
                login::forget_token(&dir);
                // Loop back to the QR flow.
            }
        }
    }
}

enum SessionEnd {
    StdinClosed,
    SignedOut,
}

/// Runs the QR flow, emitting `meshQr`, and takes `login`/`loginCode`
/// (email + password, then a 2FA code), until a token is stored. Returns false
/// if stdin closes first (Aflos quit).
async fn show_qr_until_linked(dir: &Path, cmds: &mut mpsc::UnboundedReceiver<String>) -> bool {
    // The 2FA ticket from a password sign-in, while one is pending.
    let mut ticket: Option<String> = None;
    loop {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let auth = tokio::spawn(login::remote_auth(tx));
        loop {
            tokio::select! {
                update = rx.recv() => match update {
                    Some(login::Update::Qr(svg)) => emit("meshQr", &json!({ "svg": svg })),
                    Some(login::Update::Token(token)) => {
                        login::save_token(dir, &token);
                        auth.abort();
                        return true;
                    }
                    Some(login::Update::Failed(error)) => emit("meshLogin", &json!({ "state": "failed", "error": error })),
                    None => break, // auth task ended (error / socket drop)
                },
                line = cmds.recv() => match line {
                    None => { auth.abort(); return false; }
                    // Signing in by password; nothing else applies while logged out.
                    Some(line) => {
                        let step = match parse_cmd(&line) {
                            Err(()) => { auth.abort(); return false; }
                            Ok(Some(Cmd { func, args })) if func == "login" && args.len() == 2 => login::password(&args[0], &args[1]).await,
                            Ok(Some(Cmd { func, args })) if func == "loginCode" && args.len() == 1 => match &ticket {
                                Some(t) => login::code(t, &args[0]).await,
                                None => login::Password::Failed("Sign in with your email and password first.".into()),
                            },
                            _ => continue,
                        };
                        match step {
                            login::Password::Token(token) => {
                                login::save_token(dir, &token);
                                auth.abort();
                                return true;
                            }
                            login::Password::Code { ticket: t } => {
                                ticket = Some(t);
                                emit("meshLogin", &json!({ "state": "code" }));
                            }
                            login::Password::Failed(error) => emit("meshLogin", &json!({ "state": "failed", "error": error })),
                        }
                    }
                },
            }
        }
        let _ = auth.await;
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    }
}

/// Connected session: gateway + commands + voice, until signed out or stdin
/// closes.
async fn run_session(
    dir: &Path,
    token: String,
    cmds: &mut mpsc::UnboundedReceiver<String>,
) -> SessionEnd {
    let _ = dir;
    let state = Arc::new(Mutex::new(State::default()));
    let rest = Rest::new(token.clone());
    let (events_tx, mut events) = mpsc::unbounded_channel::<gateway::Event>();
    let (gw_cmd_tx, gw_cmd_rx) = mpsc::unbounded_channel::<gateway::Cmd>();
    let (notify_tx, mut notify_rx) = mpsc::unbounded_channel::<()>();

    let gw_state = state.clone();
    let gw = tokio::spawn(async move {
        let mut rx = gw_cmd_rx;
        gateway::run(token, &gw_state, events_tx, &mut rx).await;
    });

    let mut voice: Option<Voice> = None;
    // Go Live streams' own connections: ours, and those we watch.
    let mut streams: Vec<voice::Stream> = Vec::new();
    let mut ready_sent = false;
    let mut snapshot_due = false;
    let mut tick = tokio::time::interval(std::time::Duration::from_millis(150));

    let result = loop {
        tokio::select! {
            ev = events.recv() => match ev {
                None => break SessionEnd::SignedOut, // gateway stopped
                Some(ev) => match ev {
                    gateway::Event::Snapshot => {
                        if !ready_sent && state.lock().await.me.is_some() {
                            ready_sent = true;
                            emit("dcReady", &json!({}));
                            // The video settings Aflos keeps, now there's a session to take them.
                            let quality = Cmd { func: "videoQuality".into(), args: vec![proto::video_quality()] };
                            handle(&quality, &state, &rest, &gw_cmd_tx, &mut voice, &notify_tx).await;
                        }
                        snapshot_due = true;
                    }
                    gateway::Event::Notify { channel_id, title, body } => {
                        emit("meshNotify", &json!({ "channel_id": channel_id, "title": title, "body": body }));
                    }
                    gateway::Event::ChannelDirty(cid) => {
                        tokio::spawn(show_channel(rest.clone(), state.clone(), cid, notify_tx.clone()));
                    }
                    gateway::Event::VoiceServer { guild_id, channel_id, endpoint, token, session_id } => {
                        if let Some(v) = voice.take() {
                            v.leave().await;
                        }
                        match Voice::connect(state.clone(), guild_id, channel_id, endpoint, token, session_id, notify_tx.clone()).await {
                            Ok(v) => voice = Some(v),
                            Err(e) => log::warn!("voice: {e}"),
                        }
                        snapshot_due = true;
                    }
                    gateway::Event::StreamServer { key, rtc_server_id, endpoint, token, session_id } => {
                        let me = state.lock().await.me_id().unwrap_or_default();
                        let share = key.ends_with(&format!(":{me}"));
                        if let Some(i) = streams.iter().position(|s| s.key == key) {
                            streams.remove(i).leave();
                        }
                        match voice::Stream::connect(&me, key.clone(), &rtc_server_id, endpoint, token, session_id, share).await {
                            Ok(s) => {
                                if share {
                                    let _ = gw_cmd_tx.send(gateway::Cmd::StreamLive { key });
                                }
                                streams.push(s);
                            }
                            Err(e) => log::warn!("stream: {e}"),
                        }
                        snapshot_due = true;
                    }
                    gateway::Event::StreamGone(key) => {
                        if let Some(i) = streams.iter().position(|s| s.key == key) {
                            streams.remove(i).leave();
                        }
                        snapshot_due = true;
                    }
                    gateway::Event::VoiceLeft => {
                        if let Some(v) = voice.take() {
                            v.leave().await;
                        }
                        for s in streams.drain(..) {
                            s.leave();
                        }
                        snapshot_due = true;
                    }
                    gateway::Event::InvalidSession => break SessionEnd::SignedOut,
                },
            },
            _ = notify_rx.recv() => { snapshot_due = true; }
            line = cmds.recv() => match line {
                None => break SessionEnd::StdinClosed,
                Some(line) => {
                    let cmd = match parse_cmd(&line) {
                        Ok(Some(cmd)) => cmd,
                        Ok(None) => continue,
                        Err(()) => break SessionEnd::StdinClosed,
                    };
                    if handle(&cmd, &state, &rest, &gw_cmd_tx, &mut voice, &notify_tx).await {
                        rest.logout().await;
                        break SessionEnd::SignedOut;
                    }
                    snapshot_due = true;
                }
            },
            _ = tick.tick() => {
                if snapshot_due {
                    snapshot_due = false;
                    let payload = rest::snapshot(&*state.lock().await);
                    emit("meshEmit", &payload);
                }
            }
        }
    };

    if let Some(v) = voice.take() {
        v.leave().await;
    }
    gw.abort();
    result
}

/// Runs one command. Returns true for signOut (the caller tears down).
/// Network calls run as their own tasks: awaited here, one slow download
/// (avatars of everyone in a call, say) held up every command and snapshot.
async fn handle(
    cmd: &Cmd,
    state: &Arc<Mutex<State>>,
    rest: &Rest,
    gw: &mpsc::UnboundedSender<gateway::Cmd>,
    voice: &mut Option<Voice>,
    notify: &mpsc::UnboundedSender<()>,
) -> bool {
    let arg = |i: usize| cmd.args.get(i).map(String::as_str);
    match cmd.func.as_str() {
        "join" => {
            if let Some(cid) = arg(0) {
                let guild = state
                    .lock()
                    .await
                    .channels
                    .get(cid)
                    .and_then(|c| c.get("guild_id"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let _ = gw.send(gateway::Cmd::JoinVoice {
                    guild_id: guild,
                    channel_id: cid.to_owned(),
                });
            }
        }
        "leave" => {
            let _ = gw.send(gateway::Cmd::LeaveVoice);
            if let Some(v) = voice.take() {
                v.leave().await;
            }
        }
        "toggleMute" => {
            let (m, d, vid) = {
                let mut s = state.lock().await;
                s.self_mute = !s.self_mute;
                (s.self_mute, s.self_deaf, s.self_video)
            };
            if let Some(v) = voice.as_mut() {
                v.set_mute(m);
            }
            let _ = gw.send(gateway::Cmd::VoiceFlags {
                self_mute: m,
                self_deaf: d,
                self_video: vid,
            });
        }
        "toggleDeaf" => {
            let (m, d, vid) = {
                let mut s = state.lock().await;
                s.self_deaf = !s.self_deaf;
                if s.self_deaf {
                    s.self_mute = true; // deafen implies mute, as the client does
                }
                (s.self_mute, s.self_deaf, s.self_video)
            };
            if let Some(v) = voice.as_mut() {
                v.set_mute(m);
            }
            let _ = gw.send(gateway::Cmd::VoiceFlags {
                self_mute: m,
                self_deaf: d,
                self_video: vid,
            });
        }
        // Discord video (design/DISCORD-VIDEO.md); nothing while it's off.
        "setVideo" | "watchStream" | "stopWatching" | "shareScreen" if !voice::video_on() => {
            log::info!("{}: video is off (AFLOS_DC_VIDEO=1 turns it on)", cmd.func);
        }
        // Camera and screen share settings (SPEC-voice-quality Q-d), within
        // the account's tier (Q-e); `dcVideoQuality` says what's in use.
        "videoQuality" => {
            let asked: Value = arg(0)
                .and_then(|j| serde_json::from_str(j).ok())
                .unwrap_or_default();
            let premium = {
                let s = state.lock().await;
                s.me.as_ref()
                    .and_then(|m| m["premium_type"].as_u64())
                    .unwrap_or(0)
            };
            let wanted = voice::VideoQuality::default().with(&asked);
            let q = wanted.for_tier(premium);
            *voice::QUALITY.lock().unwrap() = q;
            let part = |v: voice::Video| serde_json::json!({ "height": v.height, "fps": v.fps, "bitrate": v.bitrate });
            emit(
                "dcVideoQuality",
                &serde_json::json!({ "camera": part(q.camera), "screen": part(q.screen), "capped": q != wanted, "premium": premium }),
            );
        }
        "setVideo" => {
            let on = arg(0) == Some("true");
            let (m, d) = {
                let mut s = state.lock().await;
                s.self_video = on;
                (s.self_mute, s.self_deaf)
            };
            if let Some(v) = voice.as_mut() {
                v.set_video(on);
            }
            let _ = gw.send(gateway::Cmd::VoiceFlags {
                self_mute: m,
                self_deaf: d,
                self_video: on,
            });
        }
        "shareScreen" => {
            let s = state.lock().await;
            let (guild, channel, me) = (s.voice_guild.clone(), s.voice_channel.clone(), s.me_id());
            drop(s);
            if let (Some(channel_id), Some(me)) = (channel, me) {
                if arg(0) == Some("true") {
                    let _ = gw.send(gateway::Cmd::StreamCreate {
                        guild_id: guild,
                        channel_id,
                    });
                } else {
                    let key = gateway::stream_key(guild.as_deref(), &channel_id, &me);
                    let _ = gw.send(gateway::Cmd::StreamDelete { key });
                }
            }
        }
        "watchStream" | "stopWatching" => {
            let s = state.lock().await;
            let (guild, channel) = (s.voice_guild.clone(), s.voice_channel.clone());
            drop(s);
            if let (Some(channel_id), Some(owner)) = (channel, arg(0)) {
                let key = gateway::stream_key(guild.as_deref(), &channel_id, owner);
                let _ = gw.send(if cmd.func == "watchStream" {
                    gateway::Cmd::StreamWatch { key }
                } else {
                    gateway::Cmd::StreamDelete { key }
                });
            }
        }
        "open" => match arg(0) {
            Some(cid) => {
                state.lock().await.open_channel = Some(cid.to_owned());
                tokio::spawn(show_channel(
                    rest.clone(),
                    state.clone(),
                    cid.to_owned(),
                    notify.clone(),
                ));
            }
            None => state.lock().await.open_channel = None,
        },
        "send" => {
            if let (Some(cid), Some(content)) = (arg(0), arg(1)) {
                let (rest, cid, content) = (rest.clone(), cid.to_owned(), content.to_owned());
                tokio::spawn(async move {
                    if let Err(e) = rest.send(&cid, &content).await {
                        log::warn!("send: {e}");
                    }
                });
            }
        }
        // (channel, file name, kind, base64 bytes, caption): answers dcFileSent.
        "sendFile" => {
            if let (Some(cid), Some(name), Some(mime), Some(data)) = (arg(0), arg(1), arg(2), arg(3)) {
                let caption = arg(4).unwrap_or_default().to_owned();
                let (rest, cid, name, mime, data) = (rest.clone(), cid.to_owned(), name.to_owned(), mime.to_owned(), data.to_owned());
                tokio::spawn(async move {
                    use base64::Engine as _;
                    let sent = match base64::engine::general_purpose::STANDARD.decode(&data) {
                        Ok(bytes) => rest.send_file(&cid, &name, &mime, bytes, &caption).await,
                        Err(e) => Err(format!("the file didn't arrive whole: {e}")),
                    };
                    match sent {
                        Ok(()) => emit("dcFileSent", &json!({})),
                        Err(e) => {
                            log::warn!("sendFile: {e}");
                            emit("dcFileSent", &json!({ "error": e }));
                        }
                    }
                });
            }
        }
        "fetchMedia" => {
            if let Some(url) = arg(0) {
                let (rest, url) = (rest.clone(), url.to_owned());
                tokio::spawn(async move {
                    let payload = match rest.fetch_media(&url).await {
                        Ok(bytes) => {
                            use base64::Engine as _;
                            json!({ "url": url, "data": base64::engine::general_purpose::STANDARD.encode(bytes) })
                        }
                        Err(e) => json!({ "url": url, "error": e }),
                    };
                    emit("meshMedia", &payload);
                });
            }
        }
        // The member list of a guild (shown beside its channels).
        "members" => {
            if let Some(gid) = arg(0) {
                let channel = rest::visible_text_channel(&*state.lock().await, gid);
                if let Some(channel_id) = channel {
                    let _ = gw.send(gateway::Cmd::Members {
                        guild_id: gid.to_owned(),
                        channel_id,
                    });
                }
            }
        }
        // Our DM with a user, made if need be; answers with `meshDmOpened`.
        "openDm" => {
            if let Some(uid) = arg(0) {
                let (rest, state, notify, uid) =
                    (rest.clone(), state.clone(), notify.clone(), uid.to_owned());
                tokio::spawn(async move {
                    match rest.open_dm(&uid).await {
                        Ok(ch) => {
                            let id = ch
                                .get("id")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned();
                            {
                                let mut s = state.lock().await;
                                if !s.dm_channels.iter().any(|c| {
                                    c.get("id").and_then(Value::as_str) == Some(id.as_str())
                                }) {
                                    s.dm_channels.push(ch.clone());
                                }
                                s.channels.insert(id.clone(), ch);
                            }
                            let _ = notify.send(());
                            emit("meshDmOpened", &json!({ "id": id, "user": uid }));
                        }
                        Err(e) => log::warn!("{e}"),
                    }
                });
            }
        }
        "acceptInvite" => {
            if let Some(link) = arg(0) {
                emit("meshInvite", &json!({ "state": "waiting" }));
                let (rest, link) = (rest.clone(), link.to_owned());
                tokio::spawn(async move {
                    let payload = match rest.accept_invite(&link).await {
                        Ok(guild) => json!({ "state": "joined", "guild": guild }),
                        Err(e) => json!({ "state": "failed", "error": e }),
                    };
                    emit("meshInvite", &payload);
                });
            }
        }
        "signOut" => return true,
        other => log::warn!("unknown command: {other}"),
    }
    false
}

/// Sends Aflos `cid`'s messages, then marks them read (on Discord too) while
/// it's still the open channel, so its unread mark and count clear.
async fn show_channel(rest: Rest, state: Arc<Mutex<State>>, cid: String, notify: mpsc::UnboundedSender<()>) {
    let payload = match rest.messages(&cid, &state).await {
        Ok(payload) => payload,
        Err(e) => return log::warn!("open {cid}: {e}"),
    };
    emit("meshMessages", &payload);
    let Some(newest) = payload["messages"].as_array().and_then(|m| m.last()).and_then(|m| m["id"].as_str()) else { return };
    {
        let mut s = state.lock().await;
        if s.open_channel.as_deref() != Some(cid.as_str()) || s.read_state.get(&cid).is_some_and(|(read, n)| read == newest && *n == 0) {
            return;
        }
        s.read_state.insert(cid.clone(), (newest.to_owned(), 0));
    }
    let _ = notify.send(());
    if let Err(e) = rest.ack(&cid, newest).await {
        log::warn!("ack {cid}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_lines_become_its_calls() {
        let send = r#"{"id":4,"cmd":"send","chat":"5","text":"hi"}"#;
        let Ok(Some(c)) = parse_cmd(send) else { panic!("send") };
        assert_eq!((c.func.as_str(), c.args.as_slice()), ("send", &["5".to_string(), "hi".to_string()][..]));
        let Ok(Some(c)) = parse_cmd(r#"{"id":5,"cmd":"leave"}"#) else { panic!("leave") };
        assert!(c.args.is_empty());
        assert!(matches!(parse_cmd("not json"), Ok(None)));
        assert!(matches!(parse_cmd(r#"{"id":6,"cmd":"quit"}"#), Err(())));
    }
}
