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
        count > 0,
        count,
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
                rows.push((chat.last_ms, row_for(session, network, chat, p, l)));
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
    let footer = user_panel(session, super::calls::in_voice(state), p, l);
    let live = state.integrations.by_network(network).map(|(_, live)| live);
    let found = live.and_then(|live| live.chats.sections.iter().find(|s| s.id == section));
    let name = found.map_or("", |s| s.name.as_str());
    let count = found.map_or(0, |s| s.chats.len());
    let header = column![
        ui::sans(name, 15.0, Weight::Semibold, p.text_bright()),
        row![
            ui::mono(network.tag(), 11.0, p.network(network.spec())),
            ui::mono(format!("{count} chats"), 11.0, p.text_muted()),
        ]
        .spacing(6),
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
                list = list.push(row_for(session, network, chat, p, l));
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
            text_input("paste an invite link", &state.integrations.join_link)
                .on_input(|s| Message::Integrations(Act::JoinLink(s)))
                .on_submit(Message::Integrations(Act::Join(network)))
                .padding([8, 10])
                .size(13),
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
    let arrow = if session.show_archived { "▾" } else { "▸" };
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
        line = line.push(ui::chip(unread.to_string(), p));
    }
    let line = line.push(ui::mono(arrow, 12.0, p.text_muted()));
    let mut rows =
        vec![ui::row_button(line, Message::ToggleArchived, session.show_archived, p, l).into()];
    if session.show_archived {
        chats.sort_by_key(|(_, c)| std::cmp::Reverse(c.last_ms));
        rows.extend(
            chats
                .into_iter()
                .map(|(network, chat)| row_for(session, network, chat, p, l)),
        );
    }
    rows
}

/// The open chat's Archive and Delete, when its integration takes them.
pub(crate) fn chat_actions<'a>(
    session: &Session,
    state: &App,
    channel: &WebChat,
    p: &'a theme::Palette,
) -> Vec<Element<'a, Message>> {
    let network = channel.network;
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
            .style(crate::flat_button_style(p))
            .into()
    };
    if session.confirm_delete.as_deref() == Some(channel.id.as_str()) {
        return vec![
            ui::mono("delete this chat?", 11.0, p.danger()).into(),
            flat("Delete", p.danger(), Message::ChatDeleteConfirm),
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
    if can(Action::Threads) {
        actions.push(flat("Threads", p.text(), Message::ThreadsOpen));
    }
    if can(Action::DeleteChat) {
        actions.push(flat(
            "Delete",
            p.text_muted(),
            Message::ChatDeleteAsk(channel.id.clone()),
        ));
    }
    actions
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
    // Start one: a name, and a first message (a forum post needs one).
    let ready = !t.name.trim().is_empty() && !(t.forum && t.text.trim().is_empty());
    list = list
        .push(text_input(if t.forum { "New post's title" } else { "New thread's name" }, &t.name).on_input(Message::ThreadName).size(13).padding([5, 8]))
        .push(text_input(if t.forum { "Its first message" } else { "First message (optional)" }, &t.text).on_input(Message::ThreadText).on_submit_maybe(ready.then_some(Message::ThreadCreate)).size(13).padding([5, 8]))
        .push(ui::primary_button(ui::sans("Start", 13.0, Weight::Semibold, p.accent_text()), ready.then_some(Message::ThreadCreate), p, l));
    if !t.loaded {
        list = list.push(ui::mono("loading…", 11.0, p.text_muted()));
    } else if t.list.is_empty() {
        list = list.push(ui::mono(if t.forum { "No posts yet." } else { "No threads yet." }, 11.0, p.text_muted()));
    }
    let open = session.web_chat.as_ref().map(|c| c.id.as_str());
    for th in &t.list {
        let color = if th.archived { p.text_muted() } else { p.text_bright() };
        let mut line = column![ui::sans(th.name.clone(), 13.0, Weight::Normal, color)];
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
                    Some("idle" | "dnd") => p.warning(),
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
                    ui::sans(name.clone(), 13.0, Weight::Normal, p.text()).width(Length::Fill),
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
                }, who));
            }
        }
    }
    Some(
        scrollable(list.padding([10, 8]))
            .height(Length::Fill)
            .into(),
    )
}
