//! PLAN-dm Checkpoint B, steps 1 to 6, PLAN-mailbox Task 17 (step 7:
//! the mailbox spec's test 1), PLAN-spaces Task 14 (step 8, with a fourth
//! copy) and PLAN-calls Task 8 (step 9), by machine: copies of the app,
//! each with a real `mesh-node`, a loopback relay and a seed, driven with the
//! messages Aflos's buttons send, and checked through the app's own state (the
//! chat list the sidebar draws, unread counts, timeline rows and their
//! marks). Nothing is drawn.
//!
//! It needs the Mesh-Node checkout beside this one (as `installer/build.ps1`
//! does), or `MESH_NODE` naming it; it builds `mesh-node` and the
//! `test_relay` example there. `cargo test -p aflos checkpoint -- --ignored`

use super::*;
use crate::mesh_dm::Click;
use crate::mesh_spaces::Msg as SpaceMsg;
use crate::mesh_ui::Msg;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PASSWORD: &str = "correct horse battery staple";
/// The longest any one step waits.
const STEP: Duration = Duration::from_secs(90);

/// The Mesh-Node checkout's built binaries: `mesh-node` and the test relay.
fn mesh_node_bins() -> (PathBuf, PathBuf) {
    let dir = std::env::var_os("MESH_NODE")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../Mesh-Node"));
    assert!(dir.join("Cargo.toml").is_file(), "no Mesh-Node checkout at {} (set MESH_NODE)", dir.display());
    let built = Command::new("cargo")
        .args(["build", "-q", "-p", "mesh-node", "--bin", "mesh-node", "--example", "test_relay"])
        .current_dir(&dir)
        .status()
        .unwrap();
    assert!(built.success(), "mesh-node didn't build");
    (dir.join("target/debug/mesh-node"), dir.join("target/debug/examples/test_relay"))
}

/// A child process that's killed when the test ends, however it ends.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// One copy of the app: its state, the helper's events, and the task that
/// runs the helper (aborting it closes the copy, as quitting Aflos does).
struct Copy {
    app: App,
    events: tokio::sync::mpsc::UnboundedReceiver<mesh::Event>,
    helper: tokio::task::JoinHandle<()>,
    name: &'static str,
    id: String,
}

struct World {
    rt: tokio::runtime::Runtime,
    exe: PathBuf,
    args: Vec<String>,
    root: PathBuf,
}

impl World {
    /// A copy's app on its own data, its helper started (Aflos opening).
    fn open(&self, name: &'static str) -> Copy {
        let (mut app, _) = boot();
        app.mesh_node = Some(self.exe.clone());
        app.sounds.enabled = false;
        app.window_focused = true;
        let (tx, events) = tokio::sync::mpsc::unbounded_channel();
        // Each copy's microphone is its own tone, and what it plays goes to
        // a file: step 9 checks calls by those.
        let mut args = self.args.clone();
        let tone = 300 + 110 * name.len();
        args.extend([
            "--tone".into(),
            tone.to_string(),
            "--heard".into(),
            heard(&self.root, name).display().to_string(),
        ]);
        let helper = self.rt.spawn(mesh::run_with(
            self.exe.clone(),
            move || args.clone(),
            self.root.join(name),
            tx,
        ));
        Copy {
            app,
            events,
            helper,
            name,
            id: String::new(),
        }
    }

    /// Takes the helper's events into the app until `done` holds.
    fn until(&self, copy: &mut Copy, what: &str, done: impl Fn(&App) -> bool) {
        let deadline = Instant::now() + STEP;
        while !done(&copy.app) {
            assert!(Instant::now() < deadline, "{}: {what} never came", copy.name);
            let next = self
                .rt
                .block_on(async { tokio::time::timeout(Duration::from_millis(200), copy.events.recv()).await });
            if let Ok(Some(event)) = next {
                let _ = update(&mut copy.app, Message::Mesh(event));
            }
        }
    }

    /// Keeps sending `msg` (a button pressed again, as a person would) until
    /// `done` holds: the forms wait on the helper's answers.
    fn press_until(&self, copy: &mut Copy, what: &str, msg: impl Fn() -> Message, done: impl Fn(&App) -> bool) {
        let deadline = Instant::now() + STEP;
        while !done(&copy.app) {
            assert!(Instant::now() < deadline, "{}: {what} never came", copy.name);
            let _ = update(&mut copy.app, msg());
            let pause = Instant::now() + Duration::from_millis(500);
            while Instant::now() < pause && !done(&copy.app) {
                let next = self
                    .rt
                    .block_on(async { tokio::time::timeout(Duration::from_millis(100), copy.events.recv()).await });
                if let Ok(Some(event)) = next {
                    let _ = update(&mut copy.app, Message::Mesh(event));
                }
            }
        }
    }

    /// Onboarding: a username and a password, then Continue and Create.
    fn create(&self, copy: &mut Copy) {
        self.until(copy, "the helper", |a| a.mesh.node.is_some() && a.mesh.identity.is_some());
        for msg in [Msg::Username(copy.name.into()), Msg::Password(PASSWORD.into()), Msg::Confirm(PASSWORD.into())] {
            let _ = update(&mut copy.app, Message::MeshForm(msg));
        }
        self.press_until(copy, "the identity", || Message::MeshForm(Msg::Submit), unlocked);
        copy.id = copy.app.mesh.my_id().unwrap();
    }

    /// Unlocking a copy that was closed.
    fn unlock(&self, copy: &mut Copy) {
        self.until(copy, "the helper", |a| a.mesh.node.is_some() && a.mesh.identity.is_some());
        for msg in [Msg::Username(copy.name.into()), Msg::Password(PASSWORD.into())] {
            let _ = update(&mut copy.app, Message::MeshForm(msg));
        }
        self.press_until(copy, "unlocking", || Message::MeshForm(Msg::Submit), unlocked);
    }

    /// Log out (locks it).
    fn lock(&self, copy: &mut Copy) {
        let _ = update(&mut copy.app, Message::MeshForm(Msg::LogOut));
        let locked = |a: &App| a.mesh.identity.as_ref().is_some_and(|i| i.state == mesh::State::Locked);
        self.until(copy, "locked", locked);
    }

    /// Check an ID, then Add by ID.
    fn add(&self, copy: &mut Copy, other: &str) {
        let _ = update(&mut copy.app, Message::MeshForm(Msg::CheckInput(other.into())));
        let _ = update(&mut copy.app, Message::MeshForm(Msg::Check));
        let known = |a: &App| (a.mesh.social.outgoing.iter()).chain(&a.mesh.social.blocked).any(|k| k.id == other) || is_friend(a, other);
        self.press_until(copy, "the add", || Message::MeshForm(Msg::AddById), known);
    }
}

/// Where a copy's helper writes what it plays (`--heard`).
fn heard(root: &Path, name: &str) -> PathBuf {
    root.join(format!("{name}-heard.raw"))
}

/// How much a copy has played, in bytes.
fn played(root: &Path, name: &str) -> u64 {
    std::fs::metadata(heard(root, name)).map_or(0, |m| m.len())
}

fn unlocked(app: &App) -> bool {
    app.mesh.identity.as_ref().is_some_and(|i| i.state == mesh::State::Unlocked) && matches!(app.screen, Screen::LoggedIn(_))
}

fn is_friend(app: &App, id: &str) -> bool {
    app.mesh.social.friends.iter().any(|f| f.id == id)
}

fn session(app: &App) -> &Session {
    match &app.screen {
        Screen::LoggedIn(session) => session,
        _ => panic!("not in the app yet"),
    }
}

/// The chat list's row for `id` (what the sidebar draws).
fn chat<'a>(app: &'a App, id: &str) -> Option<&'a mesh::Chat> {
    app.mesh.chats.iter().find(|c| c.id == id)
}

/// The open chat's rows, as (body, mark).
fn rows(app: &App) -> Vec<(String, String)> {
    let s = session(app);
    (s.timeline.iter())
        .map(|m| {
            let mark = m.web_id.as_ref().and_then(|id| s.web_marks.get(id)).cloned().unwrap_or_default();
            (m.body.clone(), mark)
        })
        .collect()
}

fn has_row(app: &App, body: &str) -> bool {
    rows(app).iter().any(|(b, _)| b == body)
}

fn row<'a>(app: &'a App, body: &str) -> &'a TimelineMessage {
    session(app)
        .timeline
        .iter()
        .find(|m| m.body == body)
        .unwrap_or_else(|| panic!("no row {body:?}"))
}

fn mark(app: &App, body: &str) -> String {
    rows(app).into_iter().find(|(b, _)| b == body).map(|(_, m)| m).unwrap_or_default()
}

/// Opens a chat, as clicking its sidebar row (or Message on a friend row) does.
fn open(copy: &mut Copy, id: &str, dm: bool) {
    let name = copy.app.mesh.name_of(id);
    let _ = update(
        &mut copy.app,
        Message::WebChatSelected(WebChat {
            network: Network::Mesh,
            id: id.into(),
            name,
            dm,
        }),
    );
}

/// Types `text` into the composer, then Enter.
fn send(copy: &mut Copy, text: &str) {
    for action in [
        text_editor::Action::SelectAll,
        text_editor::Action::Edit(text_editor::Edit::Paste(Arc::new(text.to_owned()))),
    ] {
        let _ = update(&mut copy.app, Message::ComposerEdit(action));
    }
    let _ = update(&mut copy.app, Message::SendMessage);
}

/// The paperclip with a file picked, then Enter.
fn send_file(copy: &mut Copy, path: &Path) {
    let filename = path.file_name().unwrap().to_string_lossy().into_owned();
    let mime = mime_guess_from(&filename);
    let attachment = Attachment::new(filename, mime, std::fs::read(path).unwrap(), Some(path.to_owned()));
    let _ = update(&mut copy.app, Message::AttachmentPicked(Some(attachment)));
    let _ = update(&mut copy.app, Message::SendMessage);
}

#[test]
#[ignore = "needs the Mesh-Node checkout beside this one: cargo test -p aflos checkpoint -- --ignored"]
fn checkpoint_b_steps_1_to_6() {
    let (exe, relay_exe) = mesh_node_bins();
    let root = std::env::temp_dir().join(format!("aflos-checkpoint-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    // boot() reads its settings from here; each copy's helper gets its own folder.
    unsafe { std::env::set_var("AFLOS_DATA", &root) };

    let mut relay = Command::new(&relay_exe).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut url = String::new();
    BufReader::new(relay.stdout.take().unwrap()).read_line(&mut url).unwrap();
    let url = url.trim().to_owned();
    let _relay = Running(relay);
    let mut seed = Command::new(&exe)
        .args(["seed", "--data"])
        .arg(root.join("seed"))
        .args(["--relay", &url, "--mail"])
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let ticket = (BufReader::new(seed.stderr.take().unwrap()).lines().map_while(Result::ok))
        .find_map(|l| l.strip_prefix("mesh-node seed: ticket ").map(str::to_owned))
        .expect("the seed's ticket");
    let _seed = Running(seed);
    let world = World {
        rt: tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap(),
        exe,
        args: ["--relay", &url, "--seed", &ticket, "--record-ttl", "8"].map(String::from).to_vec(),
        root: root.clone(),
    };

    // 1. Friends: three identities, each adds the other two by ID.
    let (mut a, mut b, mut c) = (world.open("alice"), world.open("bob"), world.open("carol"));
    for copy in [&mut a, &mut b, &mut c] {
        world.create(copy);
    }
    let ids = [a.id.clone(), b.id.clone(), c.id.clone()];
    for copy in [&mut a, &mut b, &mut c] {
        let me = copy.id.clone();
        for other in ids.iter().filter(|id| **id != me) {
            world.add(copy, other);
        }
    }
    for copy in [&mut a, &mut b, &mut c] {
        let others: Vec<String> = ids.iter().filter(|id| **id != copy.id).cloned().collect();
        world.until(copy, "both friends", |app| others.iter().all(|o| is_friend(app, o)));
    }
    let [id_a, id_b, id_c] = ids;

    // 2. Message on B's friend row; send. It shows on B with an unread count
    // that opening clears, and A's "sending" mark goes once B has it.
    open(&mut a, &id_b, true);
    send(&mut a, "one");
    world.until(&mut a, "A's own row", |app| has_row(app, "one"));
    world.until(&mut b, "A's chat in B's list, unread", |app| {
        chat(app, &id_a).is_some_and(|c| c.unread == 1 && c.kind == mesh::ChatKind::Direct)
    });
    world.until(&mut a, "\"sent\"", |app| has_row(app, "one") && mark(app, "one").is_empty());
    open(&mut b, &id_a, true);
    world.until(&mut b, "the chat open on B", |app| has_row(app, "one"));
    world.until(&mut b, "unread cleared", |app| chat(app, &id_a).is_some_and(|c| c.unread == 0));

    // Reply, react, edit, delete for everyone.
    let one = row(&b.app, "one").web_id.clone().unwrap();
    let quote = aflos_core::Quote {
        author: "alice".into(),
        text: "one".into(),
    };
    let _ = update(&mut b.app, Message::ReplyTo(one.clone(), quote));
    send(&mut b, "two");
    world.until(&mut a, "B's reply on A", |app| has_row(app, "two"));
    assert_eq!(row(&a.app, "two").reply_to.as_ref().map(|q| q.text.as_str()), Some("one"), "it quotes one");
    let two = row(&a.app, "two").web_id.clone().unwrap();
    let _ = update(
        &mut a.app,
        Message::React {
            id: two.clone(),
            emoji: "👍".into(),
        },
    );
    world.until(&mut b, "A's reaction on B", |app| {
        has_row(app, "two") && row(app, "two").reactions.iter().any(|r| r.key == "👍" && !r.by_me)
    });
    // Esc leaves an edit, as it leaves a reply.
    let _ = update(&mut b.app, Message::MeshEdit(two.clone(), "two".into()));
    assert!(session(&b.app).editing.is_some());
    let _ = update(&mut b.app, Message::Escape);
    assert!(session(&b.app).editing.is_none() && draft(session(&b.app)).is_empty(), "Esc leaves the edit");
    let _ = update(&mut b.app, Message::MeshEdit(two.clone(), "two".into()));
    send(&mut b, "two, edited");
    world.until(&mut a, "the edit on A", |app| {
        has_row(app, "two, edited") && mark(app, "two, edited") == "edited"
    });
    world.until(&mut b, "the edit on B", |app| {
        has_row(app, "two, edited") && mark(app, "two, edited").contains("edited")
    });
    let _ = update(&mut a.app, Message::MeshDelete(one.clone(), true));
    world.until(&mut b, "the delete on B", |app| !has_row(app, "one") && has_row(app, "two, edited"));
    world.until(&mut a, "the delete on A", |app| !has_row(app, "one"));

    // 3. A picture: its preview at once on B, the full one when opened.
    let picture = root.join("map.png");
    let pixels = image::RgbImage::from_fn(64, 48, |x, y| image::Rgb([(x * 4) as u8, (y * 5) as u8, 128]));
    image::DynamicImage::ImageRgb8(pixels).save(&picture).unwrap();
    send_file(&mut a, &picture);
    world.until(&mut b, "the picture's row", |app| has_row(app, "map.png"));
    let MessageKind::Image(info) = row(&b.app, "map.png").kind.clone() else {
        panic!("not a picture: {:?}", row(&b.app, "map.png").kind)
    };
    assert!(
        matches!(session(&b.app).images.get(&info.media.key()), Some(Some(_))),
        "the preview shows without a click"
    );
    let full = info.full.as_ref().map(MediaRef::key).unwrap();
    let _ = update(&mut b.app, Message::OpenImage(info.media.key(), Some(full.clone())));
    world.until(&mut b, "the full picture", |app| matches!(session(app).images.get(&full), Some(Some(_))));
    assert!(!cache::file(&full).is_some_and(|p| p.exists()), "never in the media cache");

    // 4. run.sh is shown in its folder; a PDF opens.
    let script = root.join("run.sh");
    std::fs::write(&script, "#!/bin/sh\necho hi\n").unwrap();
    let pdf = root.join("trail.pdf");
    std::fs::write(&pdf, "%PDF-1.4\n%%EOF\n").unwrap();
    for (path, click) in [(&script, Click::ShowInFolder), (&pdf, Click::Open)] {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        send_file(&mut a, path);
        world.until(&mut b, "the file's row", |app| has_row(app, &name));
        let MessageKind::File(file) = row(&b.app, &name).kind.clone() else {
            panic!("not a file")
        };
        let _ = update(&mut b.app, Message::OpenMedia(file.media.web_url().unwrap().to_owned()));
        world.until(&mut b, "the click", |app| app.mesh.last_click.as_ref().is_some_and(|(n, _)| *n == name));
        assert_eq!(b.app.mesh.last_click.as_ref().map(|(_, c)| *c), Some(click), "{name}");
    }

    // 5. New group of three: in all three lists, messages both ways.
    for msg in [
        Msg::NewGroup(true),
        Msg::GroupPick(id_b.clone()),
        Msg::GroupPick(id_c.clone()),
        Msg::GroupName("trail crew".into()),
        Msg::GroupCreate,
    ] {
        let _ = update(&mut a.app, Message::MeshForm(msg));
    }
    let group = |app: &App| {
        app.mesh
            .chats
            .iter()
            .find(|c| c.kind == mesh::ChatKind::Group && c.name == "trail crew")
            .cloned()
    };
    for copy in [&mut a, &mut b, &mut c] {
        world.until(copy, "the group with three", |app| group(app).is_some_and(|g| g.members.len() == 3));
    }
    let g = group(&a.app).unwrap().id;
    open(&mut a, &g, false);
    send(&mut a, "g1");
    world.until(&mut c, "g1 unread on C", |app| group(app).is_some_and(|g| g.unread == 1));
    open(&mut b, &g, false);
    world.until(&mut b, "g1 on B", |app| has_row(app, "g1"));
    send(&mut b, "g2 from bob");
    world.until(&mut a, "B's line on A", |app| has_row(app, "g2 from bob"));

    // 6. C is closed: two lines in the group and one to C alone wait, then
    // arrive in order when C opens again; A's "sending" clears then.
    c.helper.abort();
    drop(c);
    send(&mut a, "while away 1");
    send(&mut a, "while away 2");
    world.until(&mut b, "the lines on B", |app| has_row(app, "while away 2"));
    open(&mut a, &id_c, true);
    send(&mut a, "c1");
    world.until(&mut a, "c1, sending", |app| has_row(app, "c1"));
    std::thread::sleep(Duration::from_secs(3));
    for _ in 0..20 {
        if let Ok(Some(event)) = world
            .rt
            .block_on(async { tokio::time::timeout(Duration::from_millis(100), a.events.recv()).await })
        {
            let _ = update(&mut a.app, Message::Mesh(event));
        }
    }
    assert_eq!(mark(&a.app, "c1"), "sending", "C is away");
    let mut c = world.open("carol");
    c.id = id_c.clone();
    world.unlock(&mut c);
    world.until(&mut c, "A's 1:1 and the group, unread", |app| {
        chat(app, &id_a).is_some_and(|ch| ch.unread == 1) && group(app).is_some_and(|g| g.unread == 4)
    });
    open(&mut c, &g, false);
    world.until(&mut c, "the group's lines", |app| has_row(app, "while away 2"));
    let lines: Vec<String> = rows(&c.app).into_iter().map(|(body, _)| body).collect();
    assert_eq!(lines, ["g1", "g2 from bob", "while away 1", "while away 2"], "in order");
    world.until(&mut a, "c1 sent", |app| mark(app, "c1").is_empty());

    // 7. PLAN-mailbox Task 17, the spec's test 1 through the app: B locks; A
    // sends and locks; B unlocks while A is away and the line shows; A's
    // "sending" mark clears when A unlocks (B's receipt, by mail).
    world.lock(&mut b);
    open(&mut a, &id_b, true);
    send(&mut a, "by mail");
    world.until(&mut a, "A's own row", |app| has_row(app, "by mail"));
    assert_eq!(mark(&a.app, "by mail"), "sending", "B is away");
    world.lock(&mut a);
    world.unlock(&mut b);
    open(&mut b, &id_a, true);
    world.until(&mut b, "the mailed line on B", |app| has_row(app, "by mail"));
    world.unlock(&mut a);
    open(&mut a, &id_b, true);
    world.until(&mut a, "\"by mail\" sent", |app| has_row(app, "by mail") && mark(app, "by mail").is_empty());

    // 8. PLAN-spaces Task 14: A makes a Space with #general and an
    // admins-only #news, and adds B and D, who aren't friends. They post,
    // reply and react; D locks and gets B's line by mail on unlock; A, the
    // owner, deletes B's line; B can't post in #news.
    let mut d = world.open("dave");
    world.create(&mut d);
    let id_d = d.id.clone();
    world.add(&mut a, &id_d);
    world.add(&mut d, &id_a);
    world.until(&mut a, "D a friend", |app| is_friend(app, &id_d));
    let space = |m: SpaceMsg| Message::MeshSpace(m);
    for msg in [
        SpaceMsg::NewSpace(true),
        SpaceMsg::NewSpaceName("club".into()),
        SpaceMsg::NewSpaceCreate,
    ] {
        let _ = update(&mut a.app, space(msg));
    }
    world.until(&mut a, "the Space on A's rail", |app| {
        app.mesh.spaces.iter().any(|s| s.name == "club")
    });
    let s = a
        .app
        .mesh
        .spaces
        .iter()
        .find(|s| s.name == "club")
        .unwrap()
        .id
        .clone();
    let _ = update(&mut a.app, Message::MeshSpaceSelected(s.clone()));
    let _ = update(&mut a.app, space(SpaceMsg::Settings(Some(s.clone()))));
    assert!(
        mesh_spaces::settings(session(&a.app), &a.app).is_some(),
        "settings in the chat pane"
    );
    for msg in [
        SpaceMsg::ChannelName("general".into()),
        SpaceMsg::ChannelCreate,
        SpaceMsg::ChannelName("news".into()),
        SpaceMsg::ChannelAdmins(true),
        SpaceMsg::ChannelCreate,
    ] {
        let _ = update(&mut a.app, space(msg));
    }
    let club = |app: &App| app.mesh.spaces.iter().find(|x| x.name == "club").cloned();
    let channel = |app: &App, name: &str| {
        club(app).and_then(|x| x.channels.into_iter().find(|c| c.name == name))
    };
    world.until(&mut a, "two channels", |app| {
        channel(app, "general").is_some() && channel(app, "news").is_some_and(|c| c.admins_post)
    });
    for who in [&id_b, &id_d] {
        let pick = mesh_spaces::Pick {
            id: Some(who.clone()),
            label: String::new(),
        };
        let _ = update(&mut a.app, space(SpaceMsg::AddPick(pick)));
        let _ = update(&mut a.app, space(SpaceMsg::Add));
        world.until(&mut a, "the member in", |app| {
            club(app).is_some_and(|x| x.members.iter().any(|m| m.id == *who))
        });
    }
    for copy in [&mut b, &mut d] {
        world.until(copy, "the club with three and two channels", |app| {
            club(app).is_some_and(|x| x.members.len() == 3 && x.channels.len() == 2)
        });
    }
    assert!(!is_friend(&b.app, &id_d), "B and D aren't friends");
    let general = mesh_spaces::chat_id(&s, &channel(&a.app, "general").unwrap().id);
    let news = mesh_spaces::chat_id(&s, &channel(&a.app, "news").unwrap().id);
    let _ = update(&mut a.app, space(SpaceMsg::Settings(None)));

    open(&mut b, &general, false);
    send(&mut b, "hi club");
    world.until(&mut d, "B's line unread on D", |app| {
        channel(app, "general").is_some_and(|c| c.unread == 1)
    });
    open(&mut d, &general, false);
    world.until(&mut d, "B's line on D", |app| has_row(app, "hi club"));
    let hi = row(&d.app, "hi club").web_id.clone().unwrap();
    let quote = aflos_core::Quote {
        author: "bob".into(),
        text: "hi club".into(),
    };
    let _ = update(&mut d.app, Message::ReplyTo(hi.clone(), quote));
    send(&mut d, "hi bob");
    world.until(&mut b, "D's reply on B", |app| has_row(app, "hi bob"));
    assert_eq!(
        row(&b.app, "hi bob")
            .reply_to
            .as_ref()
            .map(|q| q.text.as_str()),
        Some("hi club"),
        "it quotes B"
    );
    open(&mut a, &general, false);
    world.until(&mut a, "the lines on A", |app| has_row(app, "hi bob"));
    let reply = row(&a.app, "hi bob").web_id.clone().unwrap();
    let _ = update(
        &mut a.app,
        Message::React {
            id: reply,
            emoji: "👍".into(),
        },
    );
    world.until(&mut b, "A's reaction on B", |app| {
        has_row(app, "hi bob")
            && row(app, "hi bob")
                .reactions
                .iter()
                .any(|r| r.key == "👍" && !r.by_me)
    });

    world.lock(&mut d);
    send(&mut b, "while dave is away");
    world.until(&mut a, "B's line on A", |app| {
        has_row(app, "while dave is away")
    });
    world.unlock(&mut d);
    open(&mut d, &general, false);
    world.until(&mut d, "the mailed line on D", |app| {
        has_row(app, "while dave is away")
    });

    let _ = update(&mut a.app, Message::MeshDelete(hi, true));
    world.until(&mut b, "the delete on B", |app| {
        !has_row(app, "hi club") && has_row(app, "hi bob")
    });

    open(&mut b, &news, false);
    send(&mut b, "not mine to post");
    world.until(&mut b, "refused", |app| !session(app).toasts.is_empty());
    assert!(
        !has_row(&b.app, "not mine to post"),
        "nothing posted in #news"
    );

    // 9. PLAN-calls Task 8: A calls B from their DM's call button; B's bar
    // rings and B accepts; each plays the other's voice; A hangs up and the
    // DM has the call's line. Then A, B and D join a voice channel in the
    // club made in Settings, and each sees all three in it.
    open(&mut a, &id_b, true);
    let _ = update(
        &mut a.app,
        Message::MeshCall(mesh_calls::Msg::Start(id_b.clone())),
    );
    world.until(&mut b, "the call ringing on B", |app| {
        app.mesh.call.as_ref().is_some_and(|c| c.state == "ringing")
            && mesh_calls::ring(app).is_some()
    });
    assert!(mesh_calls::bar(&b.app).is_some(), "the call bar");
    let _ = update(&mut b.app, Message::MeshCall(mesh_calls::Msg::Answer));
    let live = |app: &App| app.mesh.call.as_ref().is_some_and(|c| c.state == "live");
    world.until(&mut a, "live on A", live);
    world.until(&mut b, "live on B", live);
    let (a0, b0) = (played(&root, "alice"), played(&root, "bob"));
    std::thread::sleep(Duration::from_secs(2));
    assert!(
        played(&root, "alice") > a0 + 96_000 && played(&root, "bob") > b0 + 96_000,
        "both hear the other"
    );
    let _ = update(&mut a.app, Message::MeshCall(mesh_calls::Msg::Hangup));
    world.until(&mut b, "the call over on B", |app| app.mesh.call.is_none());
    open(&mut b, &id_a, true);
    world.until(&mut b, "the call's line on B", |app| {
        rows(app)
            .iter()
            .any(|(body, _)| body.starts_with("📞 Call, 0:"))
    });

    let _ = update(&mut a.app, Message::MeshSpaceSelected(s.clone()));
    let _ = update(&mut a.app, space(SpaceMsg::Settings(Some(s.clone()))));
    for msg in [
        SpaceMsg::ChannelName("lounge".into()),
        SpaceMsg::ChannelVoice(true),
        SpaceMsg::ChannelCreate,
    ] {
        let _ = update(&mut a.app, space(msg));
    }
    let lounge = |app: &App| channel(app, "lounge").filter(|c| c.voice).map(|c| c.id);
    world.until(&mut a, "the voice channel", |app| lounge(app).is_some());
    let v = lounge(&a.app).unwrap();
    for copy in [&mut b, &mut d] {
        world.until(copy, "the voice channel", |app| lounge(app).is_some());
    }
    let mut three = vec![id_a.clone(), id_b.clone(), id_d.clone()];
    three.sort();
    let all_in = |app: &App| {
        app.mesh
            .voice
            .get(&(s.clone(), v.clone()))
            .is_some_and(|p| *p == three)
    };
    for copy in [&mut a, &mut b, &mut d] {
        let _ = update(
            &mut copy.app,
            Message::MeshCall(mesh_calls::Msg::Join(s.clone(), v.clone())),
        );
        world.until(copy, "in the voice channel", live);
    }
    for copy in [&mut a, &mut b, &mut d] {
        world.until(copy, "all three in it", all_in);
    }

    // 10. PLAN-connection-privacy Task 13: friends are direct; with Hide my
    // IP on, A's path to B is relayed and says why; off, direct again.
    let path = |app: &App| app.mesh.path_to(&id_b);
    world.until(&mut a, "A direct with B", |app| path(app) == Some("Direct"));
    let _ = update(&mut a.app, Message::MeshHideIp(true));
    world.until(&mut a, "relayed with Hide my IP", |app| {
        path(app) == Some("Relayed: Hide my IP is on")
    });
    let _ = update(&mut a.app, Message::MeshHideIp(false));
    world.until(&mut a, "direct again", |app| path(app) == Some("Direct"));

    // 11. PLAN-audio Task 9: the mic test's meter moves (A's tone goes out);
    // a manual sensitivity above it reaches mesh-node (not sending); the
    // test stops; a person's volume is kept.
    let _ = update(
        &mut a.app,
        Message::MeshCall(mesh_calls::Msg::MicTest(Some(false))),
    );
    world.until(&mut a, "the meter, sending", |app| {
        app.mesh.level.is_some_and(|(_, open)| open)
    });
    let mut strict = a.app.mesh.audio;
    strict.threshold = Some(0.0);
    let _ = update(
        &mut a.app,
        Message::MeshCall(mesh_calls::Msg::Audio(strict, true)),
    );
    world.until(&mut a, "not sending above 0 dBFS", |app| {
        app.mesh.level.is_some_and(|(_, open)| !open)
    });
    let _ = update(
        &mut a.app,
        Message::MeshCall(mesh_calls::Msg::MicTest(None)),
    );
    assert!(a.app.mesh.level.is_none(), "the meter stops with the test");
    let _ = update(
        &mut a.app,
        Message::MeshCall(mesh_calls::Msg::PersonVolume(id_b.clone(), 50)),
    );
    assert_eq!(a.app.mesh.person_volumes.get(&id_b), Some(&50));

    // 13. PLAN-profile (SPEC-profile): A publishes a profile from the
    // editor; B, a friend, gets it, opens it, and has A's avatar for faces.
    // B asks A for B's Top 8 and shows A once A says yes. In the club, A
    // sets a card and D, a member but not B's friend, sets one too; the
    // owner hides D's line, and B never gets D's profile.
    use crate::profile_ui::Msg as Pmsg;
    let profile = |m: Pmsg| Message::Profile(m);
    let avatar = root.join("alice-avatar.png");
    image::RgbaImage::from_pixel(32, 32, image::Rgba([200, 60, 90, 255])).save(&avatar).unwrap();
    let _ = update(&mut a.app, profile(Pmsg::Edit));
    let bio = text_editor::Action::Edit(text_editor::Edit::Paste(Arc::new("Frontman of Nagbreek.".to_owned())));
    let _ = update(&mut a.app, profile(Pmsg::Bio(bio)));
    let _ = update(&mut a.app, profile(Pmsg::Picked(crate::profile_ui::Slot::Avatar, vec![avatar])));
    let _ = update(&mut a.app, profile(Pmsg::Publish));
    let has_bio = |app: &App, id: &str| {
        (app.mesh.profile.held.get(id)).is_some_and(|p| p.toml.as_deref().is_some_and(|t| t.contains("Frontman of Nagbreek.")))
    };
    world.until(&mut a, "A's own profile published", |app| has_bio(app, &id_a));
    world.until(&mut b, "A's profile with its avatar", |app| {
        has_bio(app, &id_a) && session(app).avatars.get(&crate::profile_ui::avatar_key(&id_a)).is_some_and(Option::is_some)
    });
    let _ = update(&mut b.app, profile(Pmsg::Open(id_a.clone())));
    assert!(crate::profile_ui::page(session(&b.app), &b.app).is_some(), "the profile in the chat pane");
    let _ = update(&mut b.app, profile(Pmsg::Ask(id_a.clone())));
    world.until(&mut a, "B's Top 8 ask", |app| app.mesh.profile.top8.asks.contains(&id_b));
    let _ = update(&mut a.app, profile(Pmsg::Answer(id_b.clone(), true)));
    world.until(&mut b, "A's yes", |app| app.mesh.profile.top8.may_show.iter().any(|m| m.id == id_a));
    let _ = update(&mut b.app, profile(Pmsg::Show(id_a.clone(), true)));
    world.until(&mut b, "A shown", |app| app.mesh.profile.top8.shown == [id_a.clone()]);
    let _ = update(&mut b.app, profile(Pmsg::Close));

    for (copy, name, line) in [(&mut a, "Al", "owner here"), (&mut d, "Dee", "rude words")] {
        let _ = update(&mut copy.app, profile(Pmsg::CardOpen(s.clone())));
        let _ = update(&mut copy.app, profile(Pmsg::CardName(name.into())));
        let _ = update(&mut copy.app, profile(Pmsg::CardLine(line.into())));
        let _ = update(&mut copy.app, profile(Pmsg::CardSave));
    }
    let member_line = |app: &App, who: &str| {
        club(app).and_then(|x| x.members.into_iter().find(|m| m.id == who)).and_then(|m| m.line)
    };
    world.until(&mut b, "both cards", |app| {
        member_line(app, &id_a).as_deref() == Some("owner here") && member_line(app, &id_d).as_deref() == Some("rude words")
    });
    let _ = update(&mut a.app, profile(Pmsg::Hide(s.clone(), id_d.clone(), "line")));
    world.until(&mut b, "D's line hidden", |app| member_line(app, &id_d).is_none());
    assert!(!b.app.mesh.profile.held.contains_key(&id_d), "B isn't D's friend: no profile");

    // 12. Remove from this device: the password, two presses; the helper
    // restarts with no identity, and its keystore is gone.
    let _ = update(
        &mut a.app,
        Message::MeshForm(Msg::RemovePassword(PASSWORD.into())),
    );
    let _ = update(&mut a.app, Message::MeshForm(Msg::RemoveIdentity));
    assert!(
        a.app
            .mesh
            .identity
            .as_ref()
            .is_some_and(|i| i.state == mesh::State::Unlocked),
        "one press only arms it"
    );
    let _ = update(&mut a.app, Message::MeshForm(Msg::RemoveIdentity));
    world.until(&mut a, "no identity", |app| {
        app.mesh
            .identity
            .as_ref()
            .is_some_and(|i| i.state == mesh::State::None)
    });
    assert!(
        !root.join(a.name).join("identity.mks").exists(),
        "the keystore is deleted"
    );

    for copy in [a, b, c, d] {
        copy.helper.abort();
    }
    drop(world);
    let _ = std::fs::remove_dir_all(root);
}
