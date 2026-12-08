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
}

/// Makes `content` open `who`'s menu on a right-click.
pub(crate) fn on_right<'a>(content: impl Into<Element<'a, Message>>, who: Person) -> Element<'a, Message> {
    mouse_area(content).on_right_press(Message::People(Msg::Open(who))).into()
}

pub(crate) fn update(state: &mut App, msg: Msg) -> Task<Message> {
    let Screen::LoggedIn(session) = &mut state.screen else {
        return Task::none();
    };
    match msg {
        Msg::Open(who) => {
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
