//! The person menu (N2): right-click someone, wherever they're shown, for
//! what can be done with them in one place. No ID or name is logged.

use super::*;
use iced::widget::{column, row};

/// Someone the menu is about.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Person {
    /// An Aflos ID.
    Mesh(String),
    /// Someone on an integration's network: their id there, and name.
    Integration { network: Network, id: String, name: String },
}

#[derive(Debug, Clone)]
pub(crate) enum Msg {
    Open(Person),
    /// Closes the menu, then does these.
    Do(Vec<Message>),
    Copy(String),
    /// Someone's volume on an integration (their voice, or `stream`) moved;
    /// let go: save it.
    Volume { network: Network, who: String, stream: bool, percent: u32 },
    VolumeSaved,
    /// Mutes or unmutes them for us.
    Mute { network: Network, who: String },
    /// Opens someone's profile card (P2): an integration's, or an Aflos
    /// friend's profile.
    Card(Person),
    /// The card's note, typed; Enter saves it.
    Note(String),
    NoteSave,
}

/// Makes a name open the person's card on a click, and their menu on a right-click.
pub(crate) fn name<'a>(content: impl Into<Element<'a, Message>>, who: Person) -> Element<'a, Message> {
    mouse_area(content)
        .on_press(Message::People(Msg::Card(who.clone())))
        .on_right_press(Message::People(Msg::Open(who)))
        .interaction(iced::mouse::Interaction::Pointer)
        .into()
}

/// Who a timeline message is from, for its name.
pub(crate) fn sender(m: &TimelineMessage) -> Option<Person> {
    let id = m.sender_id.clone()?;
    match m.sender_network {
        Network::Mesh => Some(Person::Mesh(id)),
        network @ Network::Integration(_) => Some(Person::Integration { network, id, name: m.sender_name.clone() }),
        _ => None,
    }
}

/// Makes `content` open `who`'s menu on a right-click.
/// Lit with a faint bar while the pointer is on them, so it's plain whose
/// volume or menu you're about to reach (a voice room's people, say).
pub(crate) fn on_right<'a>(content: impl Into<Element<'a, Message>>, who: Person, l: &theme::Layout) -> Element<'a, Message> {
    // Drawn over the row (`hover` passes clicks through), so it's see-through.
    let radius = l.control_radius();
    let bar = container(Space::new()).width(Length::Fill).height(Length::Fill).style(move |t: &IcedTheme| {
        let ink = t.palette().text;
        container::Style {
            background: Some(iced::Color { a: 0.08, ..ink }.into()),
            border: iced::border::rounded(radius),
            ..container::Style::default()
        }
    });
    mouse_area(iced::widget::hover(content, bar)).on_right_press(Message::People(Msg::Open(who))).into()
}

pub(crate) fn update(state: &mut App, msg: Msg) -> Task<Message> {
    let Screen::LoggedIn(session) = &mut state.screen else {
        return Task::none();
    };
    match msg {
        Msg::Open(who) => {
            // From a card's More… too: the card made way, or it hid the menu.
            session.close_overlays();
            session.person_menu = Some(who);
            Task::none()
        }
        Msg::Do(then) => {
            session.person_menu = None;
            Task::batch(then.into_iter().map(|m| super::update(state, m)).collect::<Vec<_>>())
        }
        Msg::Copy(text) => {
            session.person_menu = None;
            session.status = Some("Copied.".to_string());
            iced::clipboard::write(text)
        }
        Msg::Volume { network, who, stream, percent } => {
            let all = &mut state.integrations;
            if let Some(id) = all.id_of(network).map(str::to_owned) {
                let entry = all.volumes.entry(integrations::volume_key(&id, &who, stream)).or_insert((100, false));
                entry.0 = percent.min(200);
                all.send_volume(network, &who, stream);
            }
            Task::none()
        }
        Msg::VolumeSaved => {
            let volumes = state.integrations.volumes.clone();
            persist(|c| c.integration_volumes = volumes);
            Task::none()
        }
        Msg::Card(Person::Mesh(id)) => {
            session.person_menu = None;
            let friend = state.mesh.social.friends.iter().any(|f| f.id == id) || state.mesh.my_id().as_deref() == Some(id.as_str());
            match friend {
                true => super::update(state, Message::Profile(crate::profile_ui::Msg::Open(id))),
                false => {
                    session.person_menu = Some(Person::Mesh(id));
                    Task::none()
                }
            }
        }
        Msg::Card(Person::Integration { network, id, name }) => {
            session.person_menu = None;
            let can = state.integrations.by_network(network).and_then(|(_, l)| l.hello.as_ref()).is_some_and(|h| h.supports.actions.contains(&aflos_integration::Action::Profile));
            if !can {
                session.person_menu = Some(Person::Integration { network, id, name });
                return Task::none();
            }
            let section = session.active_section.as_ref().filter(|(n, _)| *n == network).map(|(_, s)| s.clone());
            session.close_overlays();
            session.card = Some((network, id.clone()));
            session.card_note.clear();
            state.integrations.send(network, aflos_integration::Cmd::Profile { who: id, section });
            Task::none()
        }
        Msg::Note(text) => {
            session.card_note = text;
            Task::none()
        }
        Msg::NoteSave => {
            if let Some((network, who)) = session.card.clone() {
                let note = session.card_note.clone();
                state.integrations.send(network, aflos_integration::Cmd::Note { who, note: note.clone() });
                if let Some(p) = state.integrations.live_mut(network).and_then(|l| l.profile.as_mut()) {
                    p.note = Some(note);
                }
                session.status = Some("Note saved.".to_string());
            }
            Task::none()
        }
        Msg::Mute { network, who } => {
            let all = &mut state.integrations;
            if let Some(id) = all.id_of(network).map(str::to_owned) {
                let entry = all.volumes.entry(integrations::volume_key(&id, &who, false)).or_insert((100, false));
                entry.1 = !entry.1;
                all.send_volume(network, &who, false);
                let volumes = all.volumes.clone();
                persist(|c| c.integration_volumes = volumes);
            }
            Task::none()
        }
    }
}

/// Someone's volume (or their stream's) on an integration, 0 to 200%.
fn integration_volume<'a>(state: &App, network: Network, who: &str, stream: bool, p: &theme::Palette) -> Element<'a, Message> {
    let all = &state.integrations;
    let (at, _) = all.id_of(network).and_then(|id| all.volumes.get(&integrations::volume_key(id, who, stream))).copied().unwrap_or((100, false));
    let who = who.to_owned();
    row![
        ui::sans(if stream { "Stream" } else { "Volume" }, 13.0, Weight::Normal, p.text()).width(70),
        iced::widget::slider(0.0..=200.0, at as f32, move |v| {
            Message::People(Msg::Volume { network, who: who.clone(), stream, percent: v.round() as u32 })
        })
        .step(5.0_f32)
        .on_release(Message::People(Msg::VolumeSaved))
        .width(180),
        ui::mono(format!("{at:>3}%"), 12.0, p.text_muted()),
    ]
    .spacing(8)
    .padding([6, 12])
    .align_y(iced::Alignment::Center)
    .into()
}

/// The menu, over the shell.
pub(crate) fn view<'a>(state: &'a App, who: &'a Person, p: &'a theme::Palette, l: &theme::Layout) -> Element<'a, Message> {
    let item = |label: &'a str, color: iced::Color, then: Vec<Message>| -> Element<'a, Message> {
        ui::row_button(ui::sans(label, 14.0, Weight::Normal, color), Message::People(Msg::Do(then)), false, p, l)
            .padding([8, 12])
            .width(Length::Fill)
            .into()
    };
    let mut col = column![].spacing(4);
    match who {
        Person::Mesh(id) => {
            let mesh = &state.mesh;
            let name = mesh.name_of(id);
            let me = mesh.my_id().as_deref() == Some(id.as_str());
            let friend = mesh.social.friends.iter().any(|f| f.id == *id);
            col = col.push(
                row![
                    crate::profile_ui::face(state, id, &name, 36.0),
                    column![
                        ui::sans(name.clone(), 16.0, Weight::Semibold, p.text_bright()),
                        ui::mono(id.chars().take(16).collect::<String>(), 11.0, p.text_muted()),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    ui::icon_button(ui::Icon::Close, Some(Message::Escape), false, p, l),
                ]
                .spacing(10)
                .align_y(iced::Alignment::Center),
            );
            if friend || me {
                col = col.push(item("Profile", p.text(), vec![Message::Profile(crate::profile_ui::Msg::Open(id.clone()))]));
            }
            if friend {
                let chat = WebChat { network: Network::Mesh, id: id.clone(), name, dm: true };
                col = col.push(item("Message", p.text(), vec![Message::WebChatSelected(chat)]));
                if mesh.call.is_none() {
                    col = col.push(item("Call", p.text(), vec![Message::MeshCall(crate::mesh_calls::Msg::Start(id.clone()))]));
                }
            } else if !me {
                // A request of ours; they're a friend once they send theirs too.
                col = col.push(item("Add friend", p.text(), vec![Message::MeshForm(mesh_ui::Msg::AddFriend(id.clone()))]));
            }
            if !me {
                let at = mesh.person_volumes.get(id).copied().unwrap_or(100);
                col = col.push(
                    row![
                        ui::sans("Volume", 13.0, Weight::Normal, p.text()).width(70),
                        crate::mesh_calls::volume_slider(mesh, id, 180.0),
                        ui::mono(format!("{at:>3}%"), 12.0, p.text_muted()),
                    ]
                    .spacing(8)
                    .padding([6, 12])
                    .align_y(iced::Alignment::Center),
                );
            }
            col = col.push(
                ui::row_button(ui::sans("Copy ID", 14.0, Weight::Normal, p.text()), Message::People(Msg::Copy(id.clone())), false, p, l)
                    .padding([8, 12])
                    .width(Length::Fill),
            );
            if friend {
                col = col.push(item("Block", p.danger(), vec![Message::MeshForm(mesh_ui::Msg::Block(id.clone()))]));
            }
        }
        Person::Integration { network, id, name } => {
            let network = *network;
            let all = &state.integrations;
            let can = |a: aflos_integration::Action| {
                all.by_network(network).and_then(|(_, l)| l.hello.as_ref()).is_some_and(|h| h.supports.actions.contains(&a))
            };
            col = col.push(
                row![
                    ui::avatar(name, None, 36.0, p.network(network.spec()), p, None),
                    column![
                        ui::sans(name.clone(), 16.0, Weight::Semibold, p.text_bright()),
                        ui::mono(network.spec().name, 11.0, net_color(network, p)),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    ui::icon_button(ui::Icon::Close, Some(Message::Escape), false, p, l),
                ]
                .spacing(10)
                .align_y(iced::Alignment::Center),
            );
            if can(aflos_integration::Action::Profile) {
                col = col.push(item("Profile", p.text(), vec![Message::People(Msg::Card(who.clone()))]));
            }
            if can(aflos_integration::Action::StartChat) {
                col = col.push(item("Message", p.text(), vec![Message::NewChatStartWith(network, id.clone())]));
            }
            if can(aflos_integration::Action::PersonVolume) {
                col = col.push(integration_volume(state, network, id, false, p));
                let streams = all.by_network(network).and_then(|(_, l)| l.hello.as_ref()?.supports.calls.as_ref()).is_some_and(|c| c.streams);
                if streams {
                    col = col.push(integration_volume(state, network, id, true, p));
                }
                let muted = all.id_of(network).and_then(|i| all.volumes.get(&integrations::volume_key(i, id, false))).is_some_and(|v| v.1);
                let label = if muted { "Unmute for me" } else { "Mute for me" };
                col = col.push(
                    ui::row_button(ui::sans(label, 14.0, Weight::Normal, p.text()), Message::People(Msg::Mute { network, who: id.clone() }), muted, p, l)
                        .padding([8, 12])
                        .width(Length::Fill),
                );
            }
            col = col.push(
                ui::row_button(ui::sans("Copy ID", 14.0, Weight::Normal, p.text()), Message::People(Msg::Copy(id.clone())), false, p, l)
                    .padding([8, 12])
                    .width(Length::Fill),
            );
        }
    }
    let scrim = theme::alpha(p.background(), 0.6);
    container(iced::widget::opaque(ui::pane(col.padding(16), true, p, l, false).max_width(380)))
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(move |_| container::Style { background: Some(scrim.into()), ..container::Style::default() })
        .into()
}

/// `#rrggbb` as a colour.
pub(crate) fn hex(s: &str) -> Option<iced::Color> {
    let v = u32::from_str_radix(s.strip_prefix('#')?, 16).ok()?;
    Some(iced::Color::from_rgb8((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// An integration person's profile card (P2), over the shell.
pub(crate) fn card<'a>(
    state: &'a App,
    session: &'a Session,
    network: Network,
    who: &'a str,
    p: &'a theme::Palette,
    l: &theme::Layout,
) -> Element<'a, Message> {
    let profile = state.integrations.by_network(network).and_then(|(_, l)| l.profile.as_ref()).filter(|pr| pr.who == who);
    let close = ui::icon_button(ui::Icon::Close, Some(Message::Escape), false, p, l);
    let mut col = column![].spacing(10);
    match profile {
        None => col = col.push(row![ui::sans("Loading…", 14.0, Weight::Normal, p.text_muted()).width(Length::Fill), close]),
        Some(pr) => {
            let pic = |key: &Option<String>| {
                key.as_deref().and_then(|k| crate::web_picture(session, Some(&integrations::chats::url(network, aflos_integration::FetchForm::Original, k))))
            };
            let accent = pr.accent.as_deref().and_then(hex).unwrap_or(p.network(network.spec()));
            let banner: Element<'a, Message> = match pic(&pr.banner) {
                Some(h) => iced::widget::image(h.clone()).width(Length::Fill).height(110).content_fit(iced::ContentFit::Cover).into(),
                None => container(Space::new()).width(Length::Fill).height(60).style(move |_| container::Style { background: Some(accent.into()), ..container::Style::default() }).into(),
            };
            col = col.push(stack![banner, container(close).width(Length::Fill).align_x(iced::alignment::Horizontal::Right).padding(4)]);
            let mut names = column![ui::sans(pr.name.clone(), ui::T_XL, Weight::Semibold, p.text_bright())].spacing(2);
            let handle = [pr.username.as_str(), pr.pronouns.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            if !handle.is_empty() {
                names = names.push(ui::mono(handle, 11.0, p.text_muted()));
            }
            col = col.push(row![ui::avatar(&pr.name, pic(&pr.avatar), 56.0, accent, p, None), names].spacing(12).align_y(iced::Alignment::Center));
            if !pr.badges.is_empty() {
                col = col.push(ui::mono(pr.badges.join(" · "), 11.0, p.accent()));
            }
            if !pr.bio.is_empty() {
                col = col.push(text(pr.bio.clone()).size(13).color(p.text()));
            }
            if !pr.roles.is_empty() {
                let mut roles = row![].spacing(6);
                for r in &pr.roles {
                    let c = r.color.as_deref().and_then(hex).unwrap_or(p.text_muted());
                    roles = roles.push(row![ui::swatch(c, 8.0, 8.0, 4.0), ui::sans(r.name.clone(), 12.0, Weight::Normal, p.text())].spacing(4).align_y(iced::Alignment::Center));
                }
                col = col.push(column![ui::section("roles", p), roles.wrap()].spacing(4));
            }
            for (title, list) in [("mutual friends", &pr.mutual_friends), ("mutual servers", &pr.mutual_sections)] {
                if !list.is_empty() {
                    col = col.push(column![ui::section(title, p), text(list.join(", ")).size(12).color(p.text())].spacing(4));
                }
            }
            if pr.note.is_some() {
                col = col.push(column![
                    ui::section("note (only you see it)", p),
                    iced::widget::text_input("Click to add a note", &session.card_note).style(ui::input_style(p, l))
                        .on_input(|t| Message::People(Msg::Note(t)))
                        .on_submit(Message::People(Msg::NoteSave))
                        .size(13),
                ].spacing(4));
            }
            let person = Person::Integration { network, id: who.to_owned(), name: pr.name.clone() };
            col = col.push(
                button(text("More…").size(12)).on_press(Message::People(Msg::Open(person))).padding([4, 10]).style(flat_button_style(p, l)),
            );
        }
    }
    let scrim = theme::alpha(p.background(), 0.6);
    container(iced::widget::opaque(ui::pane(scrollable(col.padding(16)), true, p, l, false).max_width(400).max_height(640)))
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(move |_| container::Style { background: Some(scrim.into()), ..container::Style::default() })
        .into()
}
