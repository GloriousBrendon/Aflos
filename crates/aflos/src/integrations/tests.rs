use super::*;
use aflos_integration::{Chat, Section, Supports, Tile};

fn hello(name: &str, tag: &str, color: &str) -> HelloBack {
    HelloBack {
        protocol: PROTOCOL,
        name: name.into(),
        tile: Tile {
            icon_svg: "<svg/>".into(),
            tag: tag.into(),
            color: color.into(),
        },
        supports: Supports::default(),
    }
}

fn chats() -> Chats {
    let chat = |id: &str, unread| Chat {
        id: id.into(),
        name: id.into(),
        unread,
        ..Chat::default()
    };
    Chats {
        me: "me".into(),
        me_name: None,
        me_avatar: None,
        sections: vec![
            Section {
                id: "direct".into(),
                name: "Direct".into(),
                home: true,
                chats: vec![chat("ann", 2)],
                ..Section::default()
            },
            Section {
                id: "band".into(),
                name: "Band".into(),
                chats: vec![chat("general", 3)],
                ..Section::default()
            },
            Section {
                id: "work".into(),
                name: "Work".into(),
                chats: vec![chat("standup", 0)],
                ..Section::default()
            },
        ],
    }
}

fn event(e: Event) -> Update {
    Update::Report(Report::Event(e))
}

#[test]
fn hello_registers_its_network_with_its_tag_and_colour() {
    let mut all = Integrations::new(vec![]);
    all.apply(
        "test.int.tile".into(),
        Update::Report(Report::Ready(hello("Tiles", "ti", "#3fa7d6"))),
    );
    let live = &all.live["test.int.tile"];
    let network = live.network.expect("a network after hello");
    assert!(matches!(network, Network::Integration(_)));
    assert_eq!(network.tag(), "ti");
    assert_eq!(network.spec().name, "Tiles");
    assert_eq!(network.spec().color, "#3fa7d6");
    assert!(live.icon.is_some());
}

#[test]
fn signed_out_it_gets_one_tile_online_one_per_section_outside_home() {
    let (p, l) = (theme::Palette::default(), theme::Layout::default());
    let mut all = Integrations::new(vec![]);
    let id = "test.int.rail".to_string();
    all.apply(
        id.clone(),
        Update::Report(Report::Ready(hello("Rail", "ra", "#112233"))),
    );
    all.apply(
        id.clone(),
        event(Event::Status {
            state: State::SignedOut,
            error: None,
        }),
    );
    all.apply(id.clone(), event(Event::Chats(chats())));
    let live = &all.live[&id];
    let network = live.network.unwrap();
    assert_eq!(
        rail_tiles(&crate::Session::new(None), None, live, network, &p, &l).len(),
        1,
        "signed out: one tile to sign in from"
    );
    all.apply(
        id.clone(),
        event(Event::Status {
            state: State::Online,
            error: None,
        }),
    );
    let live = &all.live[&id];
    assert_eq!(
        rail_tiles(&crate::Session::new(None), None, live, network, &p, &l).len(),
        2,
        "Band and Work; Direct goes to Home"
    );
    assert_eq!(unread(live), 5);
}

#[test]
fn trouble_is_kept_and_cleared_by_the_next_hello() {
    let mut all = Integrations::new(vec![]);
    let id = "test.int.trouble".to_string();
    all.apply(
        id.clone(),
        Update::Report(Report::Restarting {
            attempt: 1,
            why: "it crashed".into(),
        }),
    );
    assert_eq!(
        all.live[&id].trouble,
        Some(Trouble::Restarting("it crashed".into()))
    );
    all.apply(
        id.clone(),
        Update::Report(Report::Ready(hello("Back", "bk", "#000000"))),
    );
    assert_eq!(all.live[&id].trouble, None);
    all.apply(
        id.clone(),
        Update::Report(Report::Stopped {
            why: "it crashed (restarted 3 times)".into(),
        }),
    );
    assert_eq!(
        all.live[&id].trouble,
        Some(Trouble::Stopped("it crashed (restarted 3 times)".into()))
    );
}

#[test]
fn signing_in_clears_the_sign_in_step() {
    let mut all = Integrations::new(vec![]);
    let id = "test.int.signin".to_string();
    all.apply(
        id.clone(),
        event(Event::SignIn(SignIn::Code {
            prompt: "Code?".into(),
        })),
    );
    assert!(all.live[&id].sign_in.is_some());
    all.apply(
        id.clone(),
        event(Event::Status {
            state: State::Online,
            error: None,
        }),
    );
    assert!(all.live[&id].sign_in.is_none());
}

#[test]
fn each_sign_in_step_sends_its_answer() {
    use aflos_integration::Field;
    let form: BTreeMap<String, String> = [
        ("login".to_string(), "ann@example.com".to_string()),
        ("password".to_string(), "pw".to_string()),
        ("stray".to_string(), "not asked for".to_string()),
    ]
    .into();
    let fields = vec![
        Field {
            name: "login".into(),
            label: "Email".into(),
            secret: false,
        },
        Field {
            name: "password".into(),
            label: "Password".into(),
            secret: true,
        },
        Field {
            name: "otp".into(),
            label: "One-time code".into(),
            secret: false,
        },
    ];
    let Some(Cmd::SignIn { values }) = sign_in_command(&SignIn::Form { fields }, &form, "") else {
        panic!("a form sends sign_in")
    };
    // Only what it asked for; an empty field is sent empty, for it to judge.
    let want: BTreeMap<String, String> = [
        ("login", "ann@example.com"),
        ("password", "pw"),
        ("otp", ""),
    ]
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .into();
    assert_eq!(values, want);

    let code = SignIn::Code {
        prompt: "Code?".into(),
    };
    assert_eq!(
        sign_in_command(&code, &form, " 123456 "),
        Some(Cmd::SignInCode {
            code: "123456".into()
        })
    );
    assert_eq!(
        sign_in_command(&code, &form, "  "),
        None,
        "no code typed: nothing sent"
    );
    assert_eq!(
        sign_in_command(
            &SignIn::Qr {
                png: None,
                svg: None
            },
            &form,
            ""
        ),
        None
    );
    assert_eq!(
        sign_in_command(
            &SignIn::Web {
                url: "https://x".into()
            },
            &form,
            ""
        ),
        None
    );
}

#[test]
fn a_failed_sign_in_keeps_the_step_and_says_why() {
    let mut all = Integrations::new(vec![]);
    let id = "test.int.failed".to_string();
    let form = SignIn::Form { fields: vec![] };
    all.apply(id.clone(), event(Event::SignIn(form.clone())));
    all.apply(
        id.clone(),
        event(Event::SignIn(SignIn::Failed {
            error: "Wrong password".into(),
        })),
    );
    assert_eq!(all.live[&id].sign_in, Some(form.clone()));
    assert_eq!(
        all.live[&id].sign_in_error.as_deref(),
        Some("Wrong password")
    );
    // A new step clears the old error.
    all.apply(
        id.clone(),
        event(Event::SignIn(SignIn::Code {
            prompt: "Code?".into(),
        })),
    );
    assert_eq!(all.live[&id].sign_in_error, None);
}

#[test]
fn turning_off_and_removing() {
    let entry = |id: &str| Entry {
        id: id.into(),
        program: "/bin/true".into(),
        args: vec![],
        off: false,
    };
    let mut all = Integrations::new(vec![entry("a"), entry("b")]);
    all.apply(
        "a".into(),
        Update::Report(Report::Ready(hello("A", "aa", "#000000"))),
    );
    all.set_off("a", true);
    assert!(all.entries[0].off);
    assert!(
        !all.live.contains_key("a"),
        "what it said goes when it's off"
    );
    all.set_off("a", false);
    assert!(!all.entries[0].off);
    all.confirm_remove = Some("b".into());
    all.remove("b");
    assert_eq!(
        all.entries
            .iter()
            .map(|e| e.id.as_str())
            .collect::<Vec<_>>(),
        ["a"]
    );
    assert_eq!(all.confirm_remove, None);
}

#[test]
fn an_entry_round_trips_through_the_config() {
    let on = Entry {
        id: "org.example.chat".into(),
        program: "/opt/chat".into(),
        args: vec!["--quiet".into()],
        off: false,
    };
    let off = Entry {
        off: true,
        ..on.clone()
    };
    let text = toml::to_string(&Wrap {
        integrations: vec![on.clone(), off.clone()],
    })
    .unwrap();
    assert!(
        !text.contains("off = false"),
        "on is the default and isn't written: {text}"
    );
    let back: Wrap = toml::from_str(&text).unwrap();
    assert_eq!(back.integrations, [on, off]);

    #[derive(serde::Serialize, serde::Deserialize)]
    struct Wrap {
        integrations: Vec<Entry>,
    }
}

#[test]
fn calls_ring_and_ringback() {
    use crate::sounds::Sound;
    use aflos_integration::{Call, Phase, Ring, Voice};
    let entry = Entry {
        id: "test.int.calls".into(),
        program: "/bin/true".into(),
        args: vec![],
        off: false,
    };
    let mut all = Integrations::new(vec![entry]);
    let id = "test.int.calls".to_string();
    all.apply(
        id.clone(),
        Update::Report(Report::Ready(hello("Calls", "cl", "#123456"))),
    );
    let network = all.live[&id].network.unwrap();
    assert_eq!(calls::ring(&all), None);
    let call = |phase| Call {
        id: "k".into(),
        chat: "c".into(),
        name: "Ann".into(),
        phase,
        ..Call::default()
    };
    all.apply(
        id.clone(),
        event(Event::Call {
            call: Some(call(Phase::Outgoing)),
        }),
    );
    assert_eq!(calls::ring(&all), Some(Sound::Ringback));
    all.apply(
        id.clone(),
        event(Event::Call {
            call: Some(call(Phase::Incoming)),
        }),
    );
    assert_eq!(calls::ring(&all), Some(Sound::Ring(network)));
    // An ended call is gone, not kept.
    all.apply(
        id.clone(),
        event(Event::Call {
            call: Some(call(Phase::Ended)),
        }),
    );
    assert_eq!(all.live[&id].call, None);
    assert_eq!(calls::ring(&all), None);
    // A room ringing us rings until it's dismissed here.
    let ringing = |rooms: &[&str]| Voice {
        ringing: rooms
            .iter()
            .map(|r| Ring {
                room: r.to_string(),
                name: "Bob".into(),
            })
            .collect(),
        ..Voice::default()
    };
    all.apply(id.clone(), event(Event::Voice(ringing(&["r1"]))));
    assert_eq!(calls::ring(&all), Some(Sound::Ring(network)));
    all.live_mut(network).unwrap().dismissed.push("r1".into());
    assert_eq!(calls::ring(&all), None);
    // Once it stops ringing there, the dismissal is forgotten.
    all.apply(id.clone(), event(Event::Voice(ringing(&[]))));
    assert!(all.live[&id].dismissed.is_empty());
}

#[test]
fn screens_reach_the_picker_only_while_it_is_open() {
    use aflos_integration::Source;
    let mut all = Integrations::new(vec![]);
    let id = "test.int.share".to_string();
    let screens = vec![
        Source {
            id: "s0".into(),
            name: "Screen 1".into(),
            thumbnail: None,
        },
        Source {
            id: "w1".into(),
            name: "Firefox".into(),
            thumbnail: Some("not base64!".into()),
        },
    ];
    let sources = || {
        event(Event::Sources {
            cameras: vec![],
            screens: screens.clone(),
        })
    };
    all.apply(id.clone(), sources());
    assert!(
        all.live[&id].sources.is_none(),
        "a late answer after Cancel is dropped"
    );
    all.live.get_mut(&id).unwrap().sources = Some(Vec::new());
    all.apply(id.clone(), sources());
    let picked = all.live[&id].sources.as_ref().unwrap();
    assert_eq!(
        picked.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
        ["Screen 1", "Firefox"]
    );
    assert!(
        picked[1].thumbnail.is_none(),
        "a bad thumbnail is left out, not fatal"
    );
}

#[test]
fn video_tracks_are_kept_per_integration() {
    assert_eq!(calls::track_prefix(Network::Integration(7)), "int-7-");
    assert_eq!(calls::track_prefix(Network::Matrix), "");
}

#[test]
fn settings_survive_a_restart_and_fall_back_to_their_defaults() {
    use aflos_integration::{Setting, SettingKind};
    let dir = std::env::temp_dir().join(format!("aflos-int-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(load_settings(&dir).is_empty(), "none stored: none loaded");
    let mut stored = BTreeMap::new();
    stored.insert("hd".to_string(), serde_json::json!(false));
    stored.insert("nick".to_string(), serde_json::json!("ann"));
    save_settings(&dir, &stored).unwrap();
    // What the next start's hello carries.
    let back = load_settings(&dir);
    assert_eq!(back, stored);
    let switch = |key: &str, default| Setting {
        key: key.into(),
        label: key.into(),
        help: None,
        kind: SettingKind::Switch { default },
    };
    assert_eq!(
        setting_value(Some(&back), &switch("hd", true)),
        serde_json::json!(false),
        "stored wins"
    );
    assert_eq!(
        setting_value(Some(&back), &switch("loud", true)),
        serde_json::json!(true),
        "else its default"
    );
    let choice = Setting {
        key: "fps".into(),
        label: "Frame rate".into(),
        help: None,
        kind: SettingKind::Choice {
            choices: vec![("30".into(), "30".into())],
            default: "30".into(),
        },
    };
    assert_eq!(setting_value(None, &choice), serde_json::json!("30"));
    // A damaged file is ignored, not fatal.
    std::fs::write(dir.join("settings.json"), b"{not json").unwrap();
    assert!(load_settings(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn voice_room_sounds_and_tile_labels() {
    use crate::sounds::Sound;
    use aflos_integration::{Member, Stream, Voice};
    let member = |id: &str, name: &str| Member {
        id: id.into(),
        name: name.into(),
        ..Member::default()
    };
    let room = |members: Vec<Member>| Voice {
        room: Some("v1".into()),
        connected: true,
        members,
        ..Voice::default()
    };
    let (me, ann, bob) = (member("1", "Me"), member("2", "Ann"), member("3", "Bob"));
    let before = room(vec![me.clone(), ann.clone()]);
    assert_eq!(
        calls::room_sound(
            &before,
            &room(vec![me.clone(), ann.clone(), bob.clone()]),
            "1"
        ),
        Some(Sound::VoiceJoin)
    );
    assert_eq!(
        calls::room_sound(&before, &room(vec![me.clone()]), "1"),
        Some(Sound::VoiceLeave)
    );
    assert_eq!(calls::room_sound(&before, &before, "1"), None);
    // Our own joining is quiet: we weren't connected before.
    assert_eq!(calls::room_sound(&Voice::default(), &before, "1"), None);
    let mut v = room(vec![ann.clone()]);
    v.streams.push(Stream {
        id: "3".into(),
        name: "Bob".into(),
        watching: true,
    });
    assert_eq!(calls::label(&v, "2").as_deref(), Some("Ann"));
    assert_eq!(
        calls::label(&v, "2:screen").as_deref(),
        Some("Ann's screen")
    );
    assert_eq!(
        calls::label(&v, "3:screen").as_deref(),
        Some("Bob's screen")
    );
    assert_eq!(calls::label(&v, "self"), None);
}

#[test]
fn the_moved_notice_shows_once_for_06_users_only() {
    let data = std::env::temp_dir().join(format!("aflos-moved-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    assert!(!moved_notice_due(&data, true), "a new user had nothing");
    std::fs::create_dir_all(data.join("whatsapp")).unwrap();
    assert!(moved_notice_due(&data, true));
    assert!(
        !moved_notice_due(&data, false),
        "something's installed already"
    );
    std::fs::create_dir_all(data.join("integrations")).unwrap();
    std::fs::write(data.join("integrations").join(MOVED_SEEN), "").unwrap();
    assert!(!moved_notice_due(&data, true), "said once");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn what_it_was_not_granted_stays_hidden() {
    use aflos_integration::{Calls, Permission};
    let mut all = Integrations::new(vec![]);
    let id = "test.int.perms".to_string();
    let mut back = hello("Perms", "pm", "#123123");
    back.supports.calls = Some(Calls {
        video: true,
        screen: true,
        voice_rooms: true,
        streams: true,
    });
    all.apply(id.clone(), Update::Report(Report::Ready(back)));
    let network = all.live[&id].network.unwrap();
    // Not installed through a consent card: everything, as declared.
    let full = calls::allowed(&all.live[&id]).unwrap();
    assert!(full.video && full.screen);
    assert!(all.allows(network, Permission::Notifications));
    // Granted the microphone only: calls, but no camera or screen.
    all.live.get_mut(&id).unwrap().granted = vec![Permission::Microphone];
    let voice = calls::allowed(&all.live[&id]).unwrap();
    assert!(!voice.video && !voice.screen && voice.voice_rooms);
    assert!(!all.allows(network, Permission::Notifications));
    assert!(!all.allows(network, Permission::Files));
    // No microphone: no calls at all.
    all.live.get_mut(&id).unwrap().granted = vec![Permission::Camera, Permission::Files];
    assert_eq!(calls::allowed(&all.live[&id]), None);
    assert!(all.allows(network, Permission::Files));
}

#[test]
fn an_installed_one_gets_what_its_card_listed() {
    use aflos_integration::Permission;
    // Nothing installed under this id: a bundled or configured one gets everything.
    assert_eq!(granted_for("test.int.not-installed").len(), 5);
    assert!(granted_for("test.int.not-installed").contains(&Permission::Screen));
}

#[test]
fn a_start_after_trouble_pauses_and_asks() {
    let entry = |id: &str| Entry {
        id: id.into(),
        program: "/bin/true".into(),
        args: vec![],
        off: false,
    };
    // The one Aflos crashed handling is paused and asked about; the rest run.
    let mut all = Integrations::new(vec![entry("org.a"), entry("org.b")]);
    all.start_up(rescue::StartUp {
        crashed: Some("org.b".into()),
        safe: false,
    });
    assert_eq!(all.crashed.as_deref(), Some("org.b"));
    assert_eq!(
        all.paused,
        std::collections::HashSet::from(["org.b".to_string()])
    );
    // A safe start pauses them all, and says so.
    let mut all = Integrations::new(vec![entry("org.a"), entry("org.b")]);
    all.start_up(rescue::StartUp {
        crashed: None,
        safe: true,
    });
    assert!(all.safe && all.paused.len() == 2 && all.crashed.is_none());
    // A name that's no longer installed isn't asked about.
    let mut all = Integrations::new(vec![entry("org.a")]);
    all.start_up(rescue::StartUp {
        crashed: Some("org.gone".into()),
        safe: false,
    });
    assert!(all.crashed.is_none() && all.paused.is_empty());
}

#[test]
fn answers_to_away_hints_are_not_shown() {
    // An integration that doesn't know `away` answers that it can't: that
    // mustn't reach the status line on every change of focus.
    let mut live = Live::default();
    live.away_sent.insert(7);
    let reply = |id| Event::Reply { id, ok: false, error: Some("Echo doesn't do that.".into()) };
    assert!(live.away_answer(&reply(7)));
    assert!(!live.away_answer(&reply(7)), "answered once");
    assert!(!live.away_answer(&reply(8)), "other commands' answers still show");
}
