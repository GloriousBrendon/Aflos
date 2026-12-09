//! An integration's chats in the channel pane (PLAN-integrations Task 6):
//! its Home chats beside everyone's direct messages, and a section's own
//! pane (a server, its groups) with its chats by category.

use super::{Act, chats, typing};
use crate::{App, Message, Session, WebChat, theme, ui, user_panel, web_chat_row};
use aflos_core::Network;
use aflos_integration::{Action, ChatKind, FetchForm, State};
use iced::font::Weight;
use iced::widget::{column, row, scrollable, text_input};
use iced::{Element, Length};

fn open(network: Network, chat: &aflos_integration::Chat) -> WebChat {
    WebChat {
        network,
        id: chat.id.clone(),
        name: chat.name.clone(),
        dm: chat.kind == ChatKind::Direct,
    }
}

fn row_for<'a>(
    session: &Session,
    network: Network,
    chat: &aflos_integration::Chat,
    tags: bool,
    p: &theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let picture = chat
        .avatar
        .as_deref()
        .map(|k| chats::url(network, FetchForm::Original, k));
    let count = chat.unread.max(chat.mentions);
    web_chat_row(
        session,
        open(network, chat),
        picture.as_deref(),
        (count > 0, count),
        tags,
        p,
        l,
    )
}

/// Its chats that belong in Home (archived ones left out), with when each
/// last moved, for sorting among everyone's.
pub(crate) fn home_rows<'a>(
    session: &'a Session,
    state: &'a App,
    shows: impl Fn(Network) -> bool,
    p: &theme::Palette,
    l: &theme::Layout,
) -> Vec<(u64, Element<'a, Message>)> {
    let mut rows = Vec::new();
    for (entry, live, network) in state.integrations.ready() {
        let _handling = super::rescue::handling(&entry.id);
        if live.state != Some(State::Online) || !shows(network) {
            continue;
        }
        for chat in live
            .chats
            .sections
            .iter()
            .filter(|s| s.home)
            .flat_map(|s| &s.chats)
        {
            if !chat.archived {
                rows.push((chat.last_ms, row_for(session, network, chat, state.extras.show_network_tags, p, l)));
            }
        }
    }
    rows
}

/// A section's pane: its chats under their categories, newest first within
/// each, and Join by link when it takes them.
pub(crate) fn section_pane<'a>(
    session: &'a Session,
    state: &'a App,
    network: Network,
    section: &str,
    p: &'a theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let _handling = state
        .integrations
        .id_of(network)
        .map(super::rescue::handling);
    let live = state.integrations.by_network(network).map(|(_, live)| live);
    // You on its network, once it says who that is.
    let own = live.and_then(|l| {
        let name = l.chats.me_name.as_deref()?;
        let url = l.chats.me_avatar.as_deref().map(|k| chats::url(network, FetchForm::Original, k));
        Some((network, name, crate::web_picture(session, url.as_deref())))
    });
    let footer = user_panel(session, super::calls::in_voice(state), own, p, l);
    let found = live.and_then(|live| live.chats.sections.iter().find(|s| s.id == section));
    let name = found.map_or("", |s| s.name.as_str());
    let count = found.map_or(0, |s| s.chats.len());
    let mut sub = row![].spacing(6);
    if state.extras.show_network_tags {
        sub = sub.push(ui::mono(network.tag(), 11.0, p.network(network.spec())));
    }
    let header = column![
        ui::sans(name, ui::T_LG, Weight::Semibold, p.text_bright()),
        sub.push(ui::mono(format!("{count} chats"), 11.0, p.text_muted())),
    ]
    .spacing(4)
    .padding(iced::Padding {
        top: 14.0,
        right: 14.0,
        bottom: 10.0,
        left: 14.0,
    });

    let mut list = column![].spacing(2).padding([10, 8]);
    if let Some(section) = found {
        // Categories in the order they first appear; uncategorised first.
        let mut categories: Vec<Option<&str>> = Vec::new();
        for chat in &section.chats {
            let c = chat.category.as_deref();
            if !categories.contains(&c) {
                categories.push(c);
            }
        }
        categories.sort_by_key(|c| c.is_some());
        for category in categories {
            let mut chats: Vec<_> = section
                .chats
                .iter()
                .filter(|c| c.category.as_deref() == category)
                .collect();
            // A server keeps its own order; groups go newest first.
            if category.is_none() && chats.iter().all(|c| c.kind != ChatKind::Channel) {
                chats.sort_by_key(|c| std::cmp::Reverse(c.last_ms));
            }
            if let Some(category) = category {
                list = list.push(ui::section(category, p));
            }
            for chat in chats {
                let typing = typing(state, network, &chat.id);
                list = list.push(row_for(session, network, chat, state.extras.show_network_tags, p, l));
                if !typing.is_empty() {
                    list = list.push(ui::mono(
                        format!("   {} typing…", typing.join(", ")),
                        11.0,
                        p.text_muted(),
                    ));
                }
            }
        }
    }
    if let (Some(section), Some(live)) = (found, live)
        && !section.rooms.is_empty()
    {
        let here = live.voice.room.as_deref().filter(|_| live.voice.connected);
        let may_join = super::calls::allowed(live).is_some();
        list = list.push(ui::section("voice", p)).push(super::calls::rooms(
            &section.rooms,
            network,
            here,
            may_join,
            p,
            l,
        ));
    }
    let joins = live
        .and_then(|l| l.hello.as_ref())
        .is_some_and(|h| h.supports.actions.contains(&Action::JoinByLink));
    if joins {
        list = list.push(ui::section("join by link", p)).push(
            text_input("paste an invite link", &state.integrations.join_link).style(ui::input_style(p, l))
                .on_input(|s| Message::Integrations(Act::JoinLink(s)))
                .on_submit(Message::Integrations(Act::Join(network)))
                .padding([8, 10])
                .size(ui::T_UI),
        );
    }
    column![
        header,
        ui::hline(p),
        scrollable(list).height(Length::Fill),
        ui::hline(p),
        footer
    ]
    .width(Length::Fill)
    .into()
}

/// Its archived Home chats: one row that opens them, then (open) the chats.
pub(crate) fn archived<'a>(
    session: &'a Session,
    state: &'a App,
    shows: impl Fn(Network) -> bool,
    p: &theme::Palette,
    l: &theme::Layout,
) -> Vec<Element<'a, Message>> {
    let mut chats = Vec::new();
    for (entry, live, network) in state.integrations.ready() {
        let _handling = super::rescue::handling(&entry.id);
        if live.state == Some(State::Online) && shows(network) {
            let home = live
                .chats
                .sections
                .iter()
                .filter(|s| s.home)
                .flat_map(|s| &s.chats);
            chats.extend(home.filter(|c| c.archived).map(|c| (network, c)));
        }
    }
    if chats.is_empty() {
        return Vec::new();
    }
    let unread: u64 = chats.iter().map(|(_, c)| c.unread).sum();
    let mut line = row![
        ui::sans(
            format!("Archived ({})", chats.len()),
            14.0,
            Weight::Normal,
            p.text()
        )
        .width(Length::Fill)
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center);
    if unread > 0 {
        line = line.push(ui::chip(unread.to_string(), p, l));
    }
    let line = line.push(ui::icon(ui::chevron(session.show_archived), ui::T_MD, p.text_muted()));
    let mut rows =
        vec![ui::row_button(line, Message::ToggleArchived, session.show_archived, p, l).into()];
    if session.show_archived {
        chats.sort_by_key(|(_, c)| std::cmp::Reverse(c.last_ms));
        rows.extend(
            chats
                .into_iter()
                .map(|(network, chat)| row_for(session, network, chat, state.extras.show_network_tags, p, l)),
        );
    }
    rows
}

/// A "Friends" row for each integration with a friends view.
pub(crate) fn friends_rows<'a>(
    session: &'a Session,
    state: &'a App,
    shows: impl Fn(Network) -> bool,
    p: &theme::Palette,
    l: &theme::Layout,
) -> Vec<Element<'a, Message>> {
    let mut rows = Vec::new();
    for (_, live, network) in state.integrations.ready() {
        let has = live.hello.as_ref().is_some_and(|h| h.supports.actions.contains(&Action::Friends));
        if live.state == Some(State::Online) && has && shows(network) {
            let line = row![ui::icon(ui::Icon::Users, 16.0, p.text()), ui::sans(format!("{} friends", network.spec().name), 14.0, Weight::Normal, p.text())]
                .spacing(8)
                .align_y(iced::Alignment::Center);
            let open = session.int_friends.as_ref().is_some_and(|f| f.network == network);
            rows.push(ui::row_button(line, Message::IntFriendsOpen(network), open, p, l).into());
        }
    }
    rows
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum FriendTab {
    #[default]
    Online,
    All,
    Pending,
    Blocked,
}

/// An integration's friends view (its own friends, never Aflos's).
#[derive(Debug, Clone, Default)]
pub(crate) struct Friends {
    pub network: Network,
    pub tab: FriendTab,
    /// A name being typed to add.
    pub add: String,
}

pub(crate) fn friends<'a>(f: &'a Friends, session: &'a Session, state: &'a App, p: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    use aflos_integration::{FriendAct, FriendKind};
    let network = f.network;
    let all: &[aflos_integration::Friend] = state.integrations.by_network(network).map(|(_, live)| live.friends.as_slice()).unwrap_or_default();
    let pending = all.iter().filter(|x| matches!(x.kind, FriendKind::Incoming | FriendKind::Outgoing)).count();
    let mut tabs = row![ui::sans(format!("{} friends", network.spec().name), ui::T_LG, Weight::Semibold, p.text_bright())].spacing(6).align_y(iced::Alignment::Center);
    for (tab, label) in [(FriendTab::Online, "Online".to_string()), (FriendTab::All, "All".to_string()), (FriendTab::Pending, format!("Pending ({pending})")), (FriendTab::Blocked, "Blocked".to_string())] {
        let color = if f.tab == tab { p.text_bright() } else { p.text_muted() };
        tabs = tabs.push(iced::widget::button(iced::widget::text(label).size(ui::T_UI).color(color)).on_press(Message::IntFriendsTab(tab)).padding([4, 10]).style(crate::flat_button_style(p, l)));
    }
    let add = row![
        text_input("Add a friend by their username", &f.add).style(ui::input_style(p, l)).on_input(Message::IntFriendName).on_submit(Message::IntFriendAct(f.add.clone(), FriendAct::Add)).size(ui::T_UI).padding([6, 10]),
        ui::primary_button(ui::sans("Send request", ui::T_UI, Weight::Semibold, p.accent_text()), (!f.add.trim().is_empty()).then(|| Message::IntFriendAct(f.add.clone(), FriendAct::Add)), p, l),
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center);
    let shown = all.iter().filter(|x| match f.tab {
        FriendTab::Online => x.kind == FriendKind::Friend && x.status.as_deref().is_some_and(|s| s != "offline"),
        FriendTab::All => x.kind == FriendKind::Friend,
        FriendTab::Pending => matches!(x.kind, FriendKind::Incoming | FriendKind::Outgoing),
        FriendTab::Blocked => x.kind == FriendKind::Blocked,
    });
    let small = |label: &'static str, color: iced::Color, press: Message| -> Element<'a, Message> {
        iced::widget::button(iced::widget::text(label).size(12).color(color)).on_press(press).padding([4, 10]).style(crate::flat_button_style(p, l)).into()
    };
    let mut list = column![].spacing(2);
    for x in shown {
        let url = x.avatar.as_deref().map(|k| chats::url(network, FetchForm::Original, k));
        let state_line = match x.kind {
            FriendKind::Incoming => "wants to be friends".to_string(),
            FriendKind::Outgoing => "request sent".to_string(),
            FriendKind::Blocked => "blocked".to_string(),
            FriendKind::Friend => x.status.clone().unwrap_or_else(|| "offline".to_string()),
        };
        let mut line = row![
            ui::avatar(&x.name, crate::web_picture(session, url.as_deref()), 32.0, p.network(network.spec()), p, None),
            column![ui::sans(x.name.clone(), 14.0, Weight::Semibold, p.text_bright()), ui::mono(format!("{} · {state_line}", x.username), 11.0, p.text_muted())].width(Length::Fill),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        let id = x.id.clone();
        match x.kind {
            FriendKind::Friend => {
                line = line
                    .push(small("Message", p.text(), Message::NewChatStartWith(network, id.clone())))
                    .push(small("Remove", p.text_muted(), Message::IntFriendAct(id.clone(), FriendAct::Remove)))
                    .push(small("Block", p.danger(), Message::IntFriendAct(id, FriendAct::Block)));
            }
            FriendKind::Incoming => {
                line = line.push(small("Accept", p.success(), Message::IntFriendAct(id.clone(), FriendAct::Accept))).push(small("Ignore", p.text_muted(), Message::IntFriendAct(id, FriendAct::Remove)));
            }
            FriendKind::Outgoing => line = line.push(small("Cancel", p.text_muted(), Message::IntFriendAct(id, FriendAct::Remove))),
            FriendKind::Blocked => line = line.push(small("Unblock", p.text(), Message::IntFriendAct(id, FriendAct::Remove))),
        }
        let who = crate::people::Person::Integration { network, id: x.id.clone(), name: x.name.clone() };
        list = list.push(crate::people::on_right(iced::widget::container(line).padding([6, 8]), who, l));
    }
    column![
        iced::widget::container(tabs).padding([10, 16]),
        ui::hline(p),
        iced::widget::container(add).padding([10, 16]),
        scrollable(list.padding([4, 8])).height(Length::Fill),
    ]
    .into()
}

/// The open chat's Archive and Delete, when its integration takes them.
pub(crate) fn chat_actions<'a>(
    session: &Session,
    state: &App,
    channel: &WebChat,
    p: &'a theme::Palette,
) -> Vec<Element<'a, Message>> {
    let l = &state.layout;
    let network = channel.network;
    let flat_mesh = |label: &'static str, press: Message| -> Element<'a, Message> {
        iced::widget::button(iced::widget::text(label).size(12).color(p.text()))
            .on_press(press)
            .padding([4, 10])
            .style(crate::flat_button_style(p, l))
            .into()
    };
    // An Aflos chat's panes: its pins.
    if network == Network::Mesh {
        let mut actions = vec![flat_mesh("Poll", Message::MeshPollNew), flat_mesh("Pins", Message::PinsOpen), flat_mesh("Search", Message::SearchOpen)];
        // A Space channel (not a thread): its threads (SPEC-threads).
        if crate::mesh_spaces::split(&channel.id).is_some_and(|(_, c)| !c.contains('/')) {
            actions.push(flat_mesh("Threads", Message::ThreadsOpen));
        }
        return actions;
    }
    let Some((_, live)) = state.integrations.by_network(network) else {
        return Vec::new();
    };
    let can = |a: Action| {
        live.hello
            .as_ref()
            .is_some_and(|h| h.supports.actions.contains(&a))
    };
    let flat = |label: &'static str, color: iced::Color, press: Message| -> Element<'a, Message> {
        iced::widget::button(iced::widget::text(label).size(12).color(color))
            .on_press(press)
            .padding([4, 10])
            .style(crate::flat_button_style(p, l))
            .into()
    };
    // An integration's chat is closed (one person) or left (a group), not
    // deleted: it's still there for the others, and on their side.
    let kind = super::chat(state, network, &channel.id).map_or(if channel.dm { ChatKind::Direct } else { ChatKind::Group }, |c| c.kind);
    let (word, ask) = match kind {
        ChatKind::Direct => ("Close", "close this chat?"),
        ChatKind::Group | ChatKind::Channel => ("Leave", "leave this chat?"),
    };
    if session.confirm_delete.as_deref() == Some(channel.id.as_str()) {
        return vec![
            ui::mono(ask, 11.0, p.danger()).into(),
            flat(word, p.danger(), Message::ChatDeleteConfirm),
            flat("Cancel", p.text(), Message::ChatDeleteCancel),
        ];
    }
    let mut actions = Vec::new();
    if can(Action::Archive) {
        let archived = super::chat(state, network, &channel.id).is_some_and(|c| c.archived);
        let press = Message::ChatArchive(network, channel.id.clone(), !archived);
        actions.push(flat(
            if archived { "Unarchive" } else { "Archive" },
            p.text(),
            press,
        ));
    }
    if can(Action::Pins) {
        actions.push(flat("Pins", p.text(), Message::PinsOpen));
    }
    if can(Action::FindMessages) {
        actions.push(flat("Search", p.text(), Message::SearchOpen));
    }
    if can(Action::Threads) {
        actions.push(flat("Threads", p.text(), Message::ThreadsOpen));
    }
    // A section's channel isn't ours to leave alone.
    if can(Action::DeleteChat) && kind != ChatKind::Channel {
        actions.push(flat(
            word,
            p.text_muted(),
            Message::ChatDeleteAsk(channel.id.clone()),
        ));
    }
    actions
}

/// The pins pane beside a chat.
#[derive(Debug, Clone, Default)]
pub(crate) struct Pins {
    pub network: Network,
    pub chat: String,
    pub list: Vec<aflos_integration::Message>,
    pub loaded: bool,
}

pub(crate) fn pins<'a>(s: &'a Pins, p: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let mut list = column![row![
        ui::sans("Pinned", 14.0, Weight::Semibold, p.text_bright()).width(Length::Fill),
        ui::icon_button(ui::Icon::Close, Some(Message::PinsClose), false, p, l),
    ]
    .align_y(iced::Alignment::Center)]
    .spacing(6);
    if !s.loaded {
        list = list.push(ui::mono("loading…", 11.0, p.text_muted()));
    } else if s.list.is_empty() {
        list = list.push(ui::mono("Nothing pinned.", 11.0, p.text_muted()));
    }
    for m in &s.list {
        let when = chrono::DateTime::from_timestamp_millis(m.at_ms as i64).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default();
        let body: String = if m.text.is_empty() { m.media.first().map(|x| x.name.clone()).unwrap_or_default() } else { m.text.chars().take(240).collect() };
        let unpin = iced::widget::button(iced::widget::text("Unpin").size(11).color(p.text_muted())).on_press(Message::Pin(m.id.clone(), false)).padding([2, 8]).style(crate::flat_button_style(p, l));
        list = list.push(
            iced::widget::container(
                column![
                    row![ui::sans(m.author.clone(), ui::T_UI, Weight::Semibold, p.text_bright()), ui::mono(when, 10.0, p.text_muted()).width(Length::Fill), unpin].spacing(6).align_y(iced::Alignment::Center),
                    iced::widget::text(body).size(ui::T_UI).color(p.text()),
                ]
                .spacing(2),
            )
            .padding([6, 8]),
        );
    }
    scrollable(list.padding([10, 8])).height(Length::Fill).into()
}

/// Text input id of the search pane, to focus it on open.
pub(crate) const SEARCH_INPUT: &str = "int-search";

/// The search pane beside a chat.
#[derive(Debug, Clone, Default)]
pub(crate) struct Search {
    pub network: Network,
    /// The chat it was opened from.
    pub chat: String,
    pub query: String,
    /// Every chat of its section, not just this one.
    pub everywhere: bool,
    /// The query last sent, and its answer.
    pub asked: String,
    pub busy: bool,
    pub hits: Vec<aflos_integration::Hit>,
    pub total: u64,
}

pub(crate) fn search<'a>(s: &'a Search, p: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let mut list = column![
        row![
            ui::sans("Search", 14.0, Weight::Semibold, p.text_bright()).width(Length::Fill),
            ui::icon_button(ui::Icon::Close, Some(Message::SearchClose), false, p, l),
        ]
        .align_y(iced::Alignment::Center),
        text_input("Search messages", &s.query).style(ui::input_style(p, l)).id(iced::widget::Id::new(SEARCH_INPUT)).on_input(Message::SearchQuery).on_submit(Message::SearchRun).size(ui::T_UI).padding([5, 8]),
    ]
    .spacing(6);
    // An Aflos chat is searched on this device alone (SPEC-search SR2, SR4).
    list = list.push(if s.network == Network::Mesh {
        Element::from(ui::mono("Only finds what this device has synced.", 11.0, p.text_muted()))
    } else {
        ui::toggle("Every chat here", s.everywhere, Some(Message::SearchEverywhere(!s.everywhere)), p, l)
    });
    if s.busy {
        list = list.push(ui::mono("searching…", 11.0, p.text_muted()));
    } else if !s.asked.is_empty() {
        list = list.push(ui::mono(format!("{} found", s.total), 11.0, p.text_muted()));
    }
    for hit in &s.hits {
        let m = &hit.message;
        let when = chrono::DateTime::from_timestamp_millis(m.at_ms as i64).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default();
        let excerpt: String = m.text.chars().take(240).collect();
        let line = column![
            row![ui::sans(m.author.clone(), ui::T_UI, Weight::Semibold, p.text_bright()), ui::mono(when, 10.0, p.text_muted())].spacing(6).align_y(iced::Alignment::Center),
            ui::mono(hit.chat_name.clone(), 10.0, p.text_muted()),
            iced::widget::text(excerpt).size(ui::T_UI).color(p.text()),
        ]
        .spacing(2);
        let chat = WebChat { network: s.network, id: hit.chat.clone(), name: hit.chat_name.clone(), dm: false };
        list = list.push(ui::row_button(line, Message::WebChatSelected(chat), false, p, l).padding([6, 8]));
    }
    scrollable(list.padding([10, 8])).height(Length::Fill).into()
}

/// The threads pane beside a chat: its threads (or a forum's posts) and a
/// form to start one.
#[derive(Debug, Clone, Default)]
pub(crate) struct Threads {
    pub network: Network,
    /// The chat they're in, and its name.
    pub chat: String,
    pub parent: String,
    pub list: Vec<aflos_integration::ThreadInfo>,
    pub forum: bool,
    /// Whether the list has come.
    pub loaded: bool,
    pub name: String,
    pub text: String,
}

pub(crate) fn threads<'a>(t: &'a Threads, session: &'a Session, p: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let mut list = column![
        row![
            ui::sans(if t.forum { "Posts" } else { "Threads" }, 14.0, Weight::Semibold, p.text_bright()).width(Length::Fill),
            ui::icon_button(ui::Icon::Close, Some(Message::ThreadsClose), false, p, l),
        ]
        .align_y(iced::Alignment::Center),
        ui::mono(format!("in {}", t.parent), 11.0, p.text_muted()),
    ]
    .spacing(4);
    // Start one: a name, and a first message (a forum post needs one). An
    // Aflos thread starts from a line instead (SPEC-threads).
    if t.network == Network::Mesh {
        list = list.push(ui::mono("Start one from a line's 🧵 button.", 11.0, p.text_muted()));
    } else {
        let ready = !t.name.trim().is_empty() && !(t.forum && t.text.trim().is_empty());
        list = list
            .push(text_input(if t.forum { "New post's title" } else { "New thread's name" }, &t.name).style(ui::input_style(p, l)).on_input(Message::ThreadName).size(ui::T_UI).padding([5, 8]))
            .push(text_input(if t.forum { "Its first message" } else { "First message (optional)" }, &t.text).style(ui::input_style(p, l)).on_input(Message::ThreadText).on_submit_maybe(ready.then_some(Message::ThreadCreate)).size(ui::T_UI).padding([5, 8]))
            .push(ui::primary_button(ui::sans("Start", ui::T_UI, Weight::Semibold, p.accent_text()), ready.then_some(Message::ThreadCreate), p, l));
    }
    if !t.loaded {
        list = list.push(ui::mono("loading…", 11.0, p.text_muted()));
    } else if t.list.is_empty() {
        list = list.push(ui::mono(if t.forum { "No posts yet." } else { "No threads yet." }, 11.0, p.text_muted()));
    }
    let open = session.web_chat.as_ref().map(|c| c.id.as_str());
    for th in &t.list {
        let color = if th.archived { p.text_muted() } else { p.text_bright() };
        let mut line = column![ui::sans(th.name.clone(), ui::T_UI, Weight::Normal, color)];
        let detail = if th.archived { format!("archived · {}", th.detail) } else { th.detail.clone() };
        if !detail.is_empty() {
            line = line.push(ui::mono(detail, 10.0, p.text_muted()));
        }
        let chat = WebChat { network: t.network, id: th.id.clone(), name: th.name.clone(), dm: false };
        list = list.push(ui::row_button(line, Message::WebChatSelected(chat), open == Some(th.id.as_str()), p, l).padding([4, 8]));
    }
    scrollable(list.padding([10, 8])).height(Length::Fill).into()
}

/// A section's member list beside its chats: groups and people, each
/// person a press away from a chat with them.
pub(crate) fn members<'a>(
    session: &'a Session,
    state: &'a App,
    network: Network,
    section: &str,
    p: &'a theme::Palette,
    l: &theme::Layout,
) -> Option<Element<'a, Message>> {
    use aflos_integration::MemberRow;
    let (_, live) = state.integrations.by_network(network)?;
    let rows = live.members.get(section).filter(|r| !r.is_empty())?;
    let starts = live
        .hello
        .as_ref()
        .is_some_and(|h| h.supports.actions.contains(&Action::StartChat));
    let mut list = column![].spacing(2);
    for r in rows {
        match r {
            MemberRow::Group { name, count } => {
                list = list.push(ui::section(&format!("{name} — {count}"), p))
            }
            MemberRow::Person {
                id,
                name,
                avatar,
                status,
            } => {
                let dot = match status.as_deref() {
                    Some("online") => p.success(),
                    Some("idle") => p.warning(),
                    Some("dnd") => p.danger(),
                    _ => p.text_muted(),
                };
                let url = avatar
                    .as_deref()
                    .map(|k| chats::url(network, FetchForm::Original, k));
                let line = row![
                    ui::avatar(
                        name,
                        crate::web_picture(session, url.as_deref()),
                        22.0,
                        p.network(network.spec()),
                        p,
                        None
                    ),
                    ui::sans(name.clone(), ui::T_UI, Weight::Normal, p.text()).width(Length::Fill),
                    ui::swatch(dot, 8.0, 8.0, 4.0),
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center);
                let who = crate::people::Person::Integration { network, id: id.clone(), name: name.clone() };
                list = list.push(crate::people::on_right(match starts {
                    true => ui::row_button(
                        line,
                        Message::NewChatStartWith(network, id.clone()),
                        false,
                        p,
                        l,
                    )
                    .padding([4, 8])
                    .into(),
                    false => Element::from(iced::widget::container(line).padding([4, 8])),
                }, who, l));
            }
        }
    }
    Some(
        scrollable(list.padding([10, 8]))
            .height(Length::Fill)
            .into(),
    )
}
