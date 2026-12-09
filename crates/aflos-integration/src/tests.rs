use super::*;

fn hello() -> Hello {
    Hello {
        protocol: PROTOCOL,
        aflos: "0.6.5".into(),
        data_dir: "/data/echo".into(),
        files_dir: "/data/echo/files".into(),
        granted: vec![Permission::Microphone, Permission::Camera],
        settings: BTreeMap::from([("hd".into(), serde_json::json!(true))]),
    }
}

fn every_cmd() -> Vec<Cmd> {
    let s = String::from;
    vec![
        Cmd::Hello(hello()),
        Cmd::Ping,
        Cmd::Quit,
        Cmd::SignIn {
            values: BTreeMap::from([(s("login"), s("me")), (s("password"), s("pw"))]),
        },
        Cmd::SignInCode { code: s("123456") },
        Cmd::SignOut,
        Cmd::Open {
            chat: Some(s("c1")),
        },
        Cmd::Open { chat: None },
        Cmd::Away { on: true },
        Cmd::Send {
            chat: s("c1"),
            text: s("hi **there**"),
            reply_to: Some(s("m1")),
        },
        Cmd::Send {
            chat: s("c1"),
            text: s("hi"),
            reply_to: None,
        },
        Cmd::SendFile {
            chat: s("c1"),
            path: "/files/a.png".into(),
            caption: s("look"),
        },
        Cmd::React {
            message: s("m1"),
            emoji: s("👍"),
        },
        Cmd::Edit {
            message: s("m1"),
            text: s("fixed"),
        },
        Cmd::Delete {
            message: s("m1"),
            everyone: true,
        },
        Cmd::Forward {
            message: s("m1"),
            to: s("c2"),
        },
        Cmd::Typing {
            chat: s("c1"),
            on: true,
        },
        Cmd::Fetch {
            key: s("img:m1"),
            form: FetchForm::Original,
        },
        Cmd::Fetch {
            key: s("voice:m2"),
            form: FetchForm::Pcm,
        },
        Cmd::Fetch {
            key: s("gif:m3"),
            form: FetchForm::Frames,
        },
        Cmd::Search { query: s("ann") },
        Cmd::StartChat {
            who: s("+27821234567"),
        },
        Cmd::Archive {
            chat: s("c1"),
            archived: true,
        },
        Cmd::DeleteChat { chat: s("c1") },
        Cmd::JoinByLink {
            link: s("https://discord.gg/abc"),
        },
        Cmd::Members { section: s("g1") },
        Cmd::CallStart {
            chat: s("c1"),
            video: true,
        },
        Cmd::CallAccept { video: false },
        Cmd::CallDecline,
        Cmd::CallEnd,
        Cmd::Join { room: s("v1") },
        Cmd::Leave,
        Cmd::Mute { on: true },
        Cmd::Deafen { on: false },
        Cmd::Camera { on: true },
        Cmd::Screen {
            on: true,
            source: Some(s("screen:0")),
        },
        Cmd::Screen {
            on: false,
            source: None,
        },
        Cmd::Sources,
        Cmd::Watch {
            stream: s("u9"),
            on: true,
        },
        Cmd::AudioDevices {
            input: Some(s("USB mic")),
            output: None,
        },
        Cmd::PersonVolume { who: s("u1"), percent: 50, stream: true },
        Cmd::Profile { who: s("u1"), section: Some(s("g1")) },
        Cmd::Note { who: s("u1"), note: s("met at the meetup") },
        Cmd::Older { chat: s("c1"), before: s("m1") },
        Cmd::Emojis { chat: s("c1") },
        Cmd::SendSticker { chat: s("c1"), sticker: s("st1") },
        Cmd::Suggest { chat: s("c1"), query: s("@an") },
        Cmd::Threads { chat: s("c1") },
        Cmd::CreateThread { chat: s("c1"), name: s("Plans"), text: s("first") },
        Cmd::Friends,
        Cmd::Friend { who: s("u2"), act: FriendAct::Block },
        Cmd::FindMessages { chat: s("c1"), query: s("plans"), everywhere: true },
        Cmd::Pins { chat: s("c1") },
        Cmd::Pin { chat: s("c1"), message: s("m1"), on: true },
        Cmd::Vote { chat: s("c1"), message: s("m1"), answers: vec![s("1")] },
        Cmd::SendVoice { chat: s("c1"), path: "/tmp/v.ogg".into(), duration_ms: 1500, waveform: vec![0, 128, 255] },
        Cmd::Press { chat: s("c1"), message: s("m1"), component: s("ok"), values: vec![s("a")] },
        Cmd::Commands { chat: s("c1") },
        Cmd::RunCommand { chat: s("c1"), command: s("99"), options: vec![(s("sides"), s("6"))] },
        Cmd::SubmitForm { form: s("f1"), values: vec![(s("why"), s("because"))] },
        Cmd::Unreact { message: s("m1"), emoji: s(":wave:") },
        Cmd::Setting {
            key: s("hd"),
            value: serde_json::json!(false),
        },
    ]
}

fn every_event() -> Vec<Event> {
    let s = String::from;
    let member = Member {
        id: s("u1"),
        name: s("Ann"),
        avatar: Some(s("av:u1")),
        speaking: true,
        muted: false,
        deafened: false,
    };
    vec![
        Event::Hello(HelloBack {
            protocol: PROTOCOL,
            name: s("Echo"),
            tile: Tile {
                icon_svg: s("<svg/>"),
                tag: s("ec"),
                color: s("#3fa7d6"),
            },
            supports: Supports {
                sign_in: vec![
                    SignInKind::Qr,
                    SignInKind::Code,
                    SignInKind::Form,
                    SignInKind::Web,
                ],
                actions: vec![
                    Action::Send,
                    Action::Reply,
                    Action::React,
                    Action::DeleteForEveryone,
                    Action::JoinByLink,
                    Action::Members,
                ],
                calls: Some(Calls {
                    video: true,
                    screen: true,
                    voice_rooms: true,
                    streams: true,
                }),
                settings: vec![
                    Setting {
                        key: s("hd"),
                        label: s("HD video"),
                        help: Some(s("Uses more data")),
                        kind: SettingKind::Switch { default: true },
                    },
                    Setting {
                        key: s("fps"),
                        label: s("Frame rate"),
                        help: None,
                        kind: SettingKind::Choice {
                            choices: vec![(s("30"), s("30 fps")), (s("60"), s("60 fps"))],
                            default: s("30"),
                        },
                    },
                    Setting {
                        key: s("nick"),
                        label: s("Nickname"),
                        help: None,
                        kind: SettingKind::Text { default: s("") },
                    },
                ],
            },
        }),
        Event::Reply {
            id: 7,
            ok: true,
            error: None,
        },
        Event::Reply {
            id: 8,
            ok: false,
            error: Some(s("No such chat")),
        },
        Event::Status {
            state: State::Online,
            error: None,
        },
        Event::Status {
            state: State::Offline,
            error: Some(s("no network")),
        },
        Event::SignIn(SignIn::Qr {
            png: Some(s("iVBOR")),
            svg: None,
        }),
        Event::SignIn(SignIn::Code {
            prompt: s("The code from your app"),
        }),
        Event::SignIn(SignIn::Form {
            fields: vec![
                Field {
                    name: s("login"),
                    label: s("Email"),
                    secret: false,
                },
                Field {
                    name: s("password"),
                    label: s("Password"),
                    secret: true,
                },
            ],
        }),
        Event::SignIn(SignIn::Web {
            url: s("https://example.com/login"),
        }),
        Event::SignIn(SignIn::Failed {
            error: s("Wrong password"),
        }),
        Event::Chats(Chats {
            me: s("u0"),
            me_name: Some(s("Me")),
            me_avatar: Some(s("av:u0")),
            sections: vec![
                Section {
                    id: s("direct"),
                    name: s("Direct"),
                    home: true,
                    icon: None,
                    chats: vec![Chat {
                        id: s("c1"),
                        name: s("Ann"),
                        kind: ChatKind::Direct,
                        avatar: Some(s("av:u1")),
                        unread: 2,
                        last_ms: 1_700_000_000_000,
                        typing: vec![s("Ann")],
                        status: Some(s("online")),
                        ..Chat::default()
                    }],
                    rooms: vec![],
                },
                Section {
                    id: s("g1"),
                    name: s("Band"),
                    home: false,
                    icon: Some(s("icon:g1")),
                    chats: vec![Chat {
                        id: s("t1"),
                        name: s("general"),
                        kind: ChatKind::Channel,
                        category: Some(s("Text")),
                        mentions: 1,
                        locked: false,
                        ..Chat::default()
                    }],
                    rooms: vec![Room {
                        id: s("v1"),
                        name: s("Lounge"),
                        category: None,
                        members: vec![member.clone()],
                        locked: false,
                    }],
                },
            ],
        }),
        Event::Messages {
            chat: s("c1"),
            messages: vec![Message {
                id: s("m1"),
                author_id: s("u1"),
                author: s("Ann"),
                avatar: Some(s("av:u1")),
                author_color: Some(s("#e91e63")),
                emoji: vec![InlineEmoji { name: s(":wave:"), key: s("emoji:1") }],
                poll: Some(Poll { question: s("Lunch?"), answers: vec![PollAnswer { id: s("1"), text: s("Yes"), votes: 2, mine: true }], multi: false, ends_ms: Some(9), closed: false }),
                components: vec![vec![Component { kind: ComponentKind::Select, id: s("pick"), placeholder: s("Choose"), options: vec![Choice { value: s("a"), label: s("A"), description: String::new() }], ..Component::default() }]],
                text: s("look"),
                system: false,
                mine: false,
                at_ms: 1_700_000_000_000,
                media: vec![
                    Media {
                        key: s("img:m1"),
                        kind: MediaKind::Image,
                        name: s("a.jpg"),
                        width: Some(640),
                        height: Some(480),
                        ..Media::default()
                    },
                    Media {
                        key: s("voice:m1"),
                        kind: MediaKind::Voice,
                        duration: Some(4.5),
                        waveform: vec![0, 50, 100],
                        ..Media::default()
                    },
                ],
                quote: Some(Quote {
                    id: Some(s("m0")),
                    author: s("You"),
                    text: s("Photo"),
                }),
                forwarded: true,
                edited: true,
                embeds: vec![Embed { title: s("A link"), url: Some(s("https://example.org")), text: s("What it says"), color: Some(s("#5865f2")), fields: vec![EmbedField { name: s("Score"), value: s("3") }], ..Embed::default() }],
                reactions: vec![Reaction {
                    emoji: s("❤️"),
                    count: 2,
                    mine: true,
                }],
                ticks: 3,
            }],
        },
        Event::Notify {
            chat: s("c1"),
            title: s("Ann"),
            body: s("hi"),
        },
        Event::Typing {
            chat: s("c1"),
            who: s("Ann"),
            on: true,
        },
        Event::Presence {
            who: s("u1"),
            online: false,
            last_seen: Some(1_700_000_000_000),
        },
        Event::Fetched {
            key: s("img:m1"),
            form: FetchForm::Original,
            result: Fetched::Done {
                path: "/files/m1.jpg".into(),
                delay_ms: None,
            },
        },
        Event::Fetched {
            key: s("gif:m3"),
            form: FetchForm::Frames,
            result: Fetched::Done {
                path: "/files/m3".into(),
                delay_ms: Some(40),
            },
        },
        Event::Fetched {
            key: s("img:m9"),
            form: FetchForm::Original,
            result: Fetched::Failed { error: s("gone") },
        },
        Event::Contacts {
            query: s("ann"),
            contacts: vec![Contact {
                id: s("u1"),
                name: s("Ann"),
                detail: s("+27 82 123 4567"),
            }],
        },
        Event::Members {
            section: s("g1"),
            rows: vec![
                MemberRow::Group {
                    name: s("Online"),
                    count: 1,
                },
                MemberRow::Person {
                    id: s("u1"),
                    name: s("Ann"),
                    avatar: None,
                    status: Some(s("idle")),
                },
            ],
        },
        Event::Call {
            call: Some(Call {
                id: s("k1"),
                chat: s("c1"),
                name: s("Ann"),
                phase: Phase::Active,
                video: true,
                group: false,
                muted: true,
                camera: true,
                screen: false,
            }),
        },
        Event::Call { call: None },
        Event::Voice(Voice {
            room: Some(s("v1")),
            room_name: s("Lounge"),
            connected: true,
            muted: false,
            deafened: false,
            camera: false,
            screen: true,
            members: vec![member],
            streams: vec![Stream {
                id: s("u1"),
                name: s("Ann"),
                watching: true,
            }],
            ringing: vec![Ring {
                room: s("dm9"),
                name: s("Bob"),
            }],
        }),
        Event::Video {
            track: s("u1"),
            local: false,
            jpeg: s("/9j/"),
        },
        Event::VideoEnded { track: s("u1") },
        Event::Profile(Profile { who: s("u1"), name: s("Ann"), roles: vec![Role { name: s("Mods"), color: Some(s("#ff0000")) }], note: Some(String::new()), ..Profile::default() }),
        Event::Older { chat: s("c1"), messages: vec![], more: true },
        Event::Emojis { chat: s("c1"), emoji: vec![Pickable { id: s(":wave:"), name: s("wave"), key: s("e1"), section: s("Home"), usable: true }], stickers: vec![Pickable { id: s("st1"), name: s("hi"), key: s("k1"), section: String::new(), usable: false }] },
        Event::Suggestions { chat: s("c1"), query: s("@an"), items: vec![Suggestion { insert: s("@ann"), label: s("Ann"), detail: s("ann") }] },
        Event::Threads { chat: s("c1"), threads: vec![ThreadInfo { id: s("t1"), name: s("Plans"), detail: s("3 messages"), archived: false }], forum: true },
        Event::Friends { friends: vec![Friend { id: s("u2"), name: s("Ann"), username: s("ann"), avatar: None, status: Some(s("online")), kind: FriendKind::Incoming }] },
        Event::Found { chat: s("c1"), query: s("plans"), hits: vec![Hit { chat: s("c2"), chat_name: s("general"), message: Message { id: s("m9"), author_id: s("u2"), author: s("Ann"), text: s("our plans"), at_ms: 5, ..Message::default() } }], total: 1 },
        Event::Pins { chat: s("c1"), messages: vec![Message { id: s("m1"), author_id: s("u2"), author: s("Ann"), text: s("pinned"), at_ms: 5, ..Message::default() }] },
        Event::Commands { chat: s("c1"), commands: vec![SlashCommand { id: s("99"), name: s("roll"), description: s("Roll a die"), app: s("Dice"), options: vec![CommandOption { name: s("sides"), description: String::new(), kind: s("integer"), required: true, choices: Vec::new() }] }] },
        Event::Form(Form { id: s("f1"), title: s("Why?"), fields: vec![FormField { id: s("why"), label: s("Reason"), kind: s("paragraph"), required: true, ..FormField::default() }] }),
        Event::Show { chat: s("c9") },
        Event::Sources {
            cameras: vec![Source {
                id: s("cam0"),
                name: s("Webcam"),
                thumbnail: None,
            }],
            screens: vec![Source {
                id: s("screen:0"),
                name: s("Screen 1"),
                thumbnail: Some(s("/9j/")),
            }],
        },
    ]
}

#[test]
fn every_command_round_trips() {
    for (n, body) in every_cmd().into_iter().enumerate() {
        let cmd = Command { id: n as u64, body };
        let line = cmd.to_line();
        assert!(!line.contains('\n'), "{line}");
        assert_eq!(Command::from_line(&line).as_ref(), Some(&cmd), "{line}");
    }
}

#[test]
fn every_event_round_trips() {
    for event in every_event() {
        let line = event.to_line();
        assert!(!line.contains('\n'), "{line}");
        assert_eq!(Event::from_line(&line).as_ref(), Some(&event), "{line}");
    }
}

#[test]
fn lines_look_like_the_spec() {
    let cmd = Command {
        id: 7,
        body: Cmd::Send {
            chat: "c1".into(),
            text: "hi".into(),
            reply_to: None,
        },
    };
    assert_eq!(
        cmd.to_line(),
        r#"{"id":7,"cmd":"send","chat":"c1","text":"hi"}"#
    );
    assert_eq!(
        Command {
            id: 1,
            body: Cmd::Ping
        }
        .to_line(),
        r#"{"id":1,"cmd":"ping"}"#
    );
    let reply = Event::Reply {
        id: 7,
        ok: true,
        error: None,
    };
    assert_eq!(reply.to_line(), r#"{"event":"reply","id":7,"ok":true}"#);
}

#[test]
fn unknown_fields_are_ignored() {
    let line = r#"{"event":"notify","chat":"c1","title":"Ann","body":"hi","priority":"high","sound":"ding"}"#;
    assert_eq!(
        Event::from_line(line),
        Some(Event::Notify {
            chat: "c1".into(),
            title: "Ann".into(),
            body: "hi".into()
        })
    );
    let line = r#"{"id":3,"cmd":"typing","chat":"c1","on":true,"until_ms":5000}"#;
    assert_eq!(
        Command::from_line(line).map(|c| c.body),
        Some(Cmd::Typing {
            chat: "c1".into(),
            on: true
        })
    );
}

#[test]
fn what_it_doesnt_understand_is_none_not_a_panic() {
    for line in [
        r#"{"event":"hologram","depth":3}"#,
        r#"{"event":"reply"}"#,
        r#"{"cmd":"teleport","id":1}"#,
        "not json at all",
        "",
        "{",
        r#"[1,2,3]"#,
        r#"{"event":"messages","chat":"c1","messages":"nope"}"#,
    ] {
        assert_eq!(Event::from_line(line), None, "{line}");
    }
    assert_eq!(Command::from_line(r#"{"cmd":"teleport","id":1}"#), None);
    // A command without its id is refused: replies couldn't find it.
    assert_eq!(Command::from_line(r#"{"cmd":"ping"}"#), None);
}

#[test]
fn defaults_fill_what_an_integration_leaves_out() {
    let line = r##"{"event":"hello","protocol":1,"name":"Tiny","tile":{"icon_svg":"<svg/>","tag":"ti","color":"#000000"}}"##;
    let Some(Event::Hello(back)) = Event::from_line(line) else {
        panic!("{line}")
    };
    assert_eq!(back.supports, Supports::default());
    let line = r#"{"event":"messages","chat":"c1","messages":[{"id":"m1","author_id":"u1","author":"Ann","at_ms":5}]}"#;
    let Some(Event::Messages { messages, .. }) = Event::from_line(line) else {
        panic!("{line}")
    };
    assert_eq!(messages[0].ticks, 0);
    assert!(messages[0].media.is_empty() && !messages[0].mine);
}

#[test]
fn versions() {
    assert_eq!(check_version(PROTOCOL), Ok(()));
    let newer = check_version(PROTOCOL + 1).unwrap_err();
    assert_eq!(
        newer,
        VersionError::Newer {
            theirs: PROTOCOL + 1,
            ours: PROTOCOL
        }
    );
    assert!(newer.to_string().contains("needs a newer Aflos"), "{newer}");
    let older = check_version(0).unwrap_err();
    assert!(older.to_string().contains("too old"), "{older}");
}

/// Each variant's place in `every_cmd`/`every_event`. No wildcard: a new
/// variant doesn't compile until it's listed here, and the tests below fail
/// until it's in the round-trip lists too.
fn cmd_variant(c: &Cmd) -> usize {
    match c {
        Cmd::Hello(_) => 0,
        Cmd::Ping => 1,
        Cmd::Quit => 2,
        Cmd::SignIn { .. } => 3,
        Cmd::SignInCode { .. } => 4,
        Cmd::SignOut => 5,
        Cmd::Open { .. } => 6,
        Cmd::Away { .. } => 7,
        Cmd::Send { .. } => 8,
        Cmd::SendFile { .. } => 9,
        Cmd::React { .. } => 10,
        Cmd::Edit { .. } => 11,
        Cmd::Delete { .. } => 12,
        Cmd::Forward { .. } => 13,
        Cmd::Typing { .. } => 14,
        Cmd::Fetch { .. } => 15,
        Cmd::Search { .. } => 16,
        Cmd::StartChat { .. } => 17,
        Cmd::Archive { .. } => 18,
        Cmd::DeleteChat { .. } => 19,
        Cmd::JoinByLink { .. } => 20,
        Cmd::Members { .. } => 21,
        Cmd::CallStart { .. } => 22,
        Cmd::CallAccept { .. } => 23,
        Cmd::CallDecline => 24,
        Cmd::CallEnd => 25,
        Cmd::Join { .. } => 26,
        Cmd::Leave => 27,
        Cmd::Mute { .. } => 28,
        Cmd::Deafen { .. } => 29,
        Cmd::Camera { .. } => 30,
        Cmd::Screen { .. } => 31,
        Cmd::Sources => 32,
        Cmd::Watch { .. } => 33,
        Cmd::AudioDevices { .. } => 34,
        Cmd::Setting { .. } => 35,
        Cmd::PersonVolume { .. } => 36,
        Cmd::Profile { .. } => 37,
        Cmd::Note { .. } => 38,
        Cmd::Older { .. } => 39,
        Cmd::Emojis { .. } => 40,
        Cmd::SendSticker { .. } => 41,
        Cmd::Suggest { .. } => 42,
        Cmd::Threads { .. } => 43,
        Cmd::CreateThread { .. } => 44,
        Cmd::Friends => 45,
        Cmd::Friend { .. } => 46,
        Cmd::FindMessages { .. } => 47,
        Cmd::Pins { .. } => 48,
        Cmd::Pin { .. } => 49,
        Cmd::Vote { .. } => 50,
        Cmd::SendVoice { .. } => 51,
        Cmd::Press { .. } => 52,
        Cmd::Commands { .. } => 53,
        Cmd::RunCommand { .. } => 54,
        Cmd::SubmitForm { .. } => 55,
        Cmd::Unreact { .. } => 56,
    }
}
const CMD_VARIANTS: usize = 57;

fn event_variant(e: &Event) -> usize {
    match e {
        Event::Hello(_) => 0,
        Event::Reply { .. } => 1,
        Event::Status { .. } => 2,
        Event::SignIn(_) => 3,
        Event::Chats(_) => 4,
        Event::Messages { .. } => 5,
        Event::Notify { .. } => 6,
        Event::Typing { .. } => 7,
        Event::Presence { .. } => 8,
        Event::Fetched { .. } => 9,
        Event::Contacts { .. } => 10,
        Event::Members { .. } => 11,
        Event::Call { .. } => 12,
        Event::Voice(_) => 13,
        Event::Video { .. } => 14,
        Event::VideoEnded { .. } => 15,
        Event::Sources { .. } => 16,
        Event::Show { .. } => 17,
        Event::Profile(_) => 18,
        Event::Older { .. } => 19,
        Event::Emojis { .. } => 20,
        Event::Suggestions { .. } => 21,
        Event::Threads { .. } => 22,
        Event::Friends { .. } => 23,
        Event::Found { .. } => 24,
        Event::Pins { .. } => 25,
        Event::Commands { .. } => 26,
        Event::Form(_) => 27,
    }
}
const EVENT_VARIANTS: usize = 28;

#[test]
fn the_round_trip_lists_have_every_variant() {
    let cmds: std::collections::BTreeSet<usize> = every_cmd().iter().map(cmd_variant).collect();
    assert_eq!(
        cmds.len(),
        CMD_VARIANTS,
        "missing commands: {:?}",
        (0..CMD_VARIANTS)
            .filter(|i| !cmds.contains(i))
            .collect::<Vec<_>>()
    );
    let events: std::collections::BTreeSet<usize> =
        every_event().iter().map(event_variant).collect();
    assert_eq!(
        events.len(),
        EVENT_VARIANTS,
        "missing events: {:?}",
        (0..EVENT_VARIANTS)
            .filter(|i| !events.contains(i))
            .collect::<Vec<_>>()
    );
}

#[test]
fn files_aflos_hands_over_keep_their_names() {
    assert_eq!(
        sent_name(std::path::Path::new("/f/out-1234-0-holiday photo.jpg")),
        "holiday photo.jpg"
    );
    assert_eq!(sent_name(std::path::Path::new("/f/out-1234-2-a-b-c.pdf")), "a-b-c.pdf");
    assert_eq!(sent_name(std::path::Path::new("/f/plain.png")), "plain.png");
    assert_eq!(mime_of("x.JPG"), "image/jpeg");
    assert_eq!(mime_of("x.bin"), "application/octet-stream");
}
