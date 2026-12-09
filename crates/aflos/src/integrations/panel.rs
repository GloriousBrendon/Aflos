//! An integration's Accounts panel (PLAN-integrations Task 5): how it's
//! doing, the sign-in step it asks for, sign out, and the way out when it
//! breaks: Restart, Turn off, Remove (spec T5, T7).

use super::{Act, Entry, Live, Trouble, logo};
use crate::{App, Message, flat_button_style, ui};
use aflos_core::Network;
use aflos_integration::{SignIn, State};
use iced::font::Weight;
use iced::widget::{Space, button, column, container, image, row, svg, text, text_input};
use iced::{Element, Length};

fn act(a: Act) -> Message {
    Message::Integrations(a)
}

/// The panel for `entry` (an integration that never said hello has no
/// network yet, but still gets its way out).
pub(crate) fn panel<'a>(state: &'a App, entry: &'a Entry) -> Element<'a, Message> {
    let _handling = super::rescue::handling(&entry.id);
    let (p, l) = (&state.palette, &state.layout);
    let all = &state.integrations;
    let live = all.live.get(&entry.id);
    let network = live.and_then(|l| l.network);
    let name = live
        .and_then(|l| l.hello.as_ref())
        .map_or(entry.id.as_str(), |h| h.name.as_str());
    let status = match (
        entry.off,
        live.and_then(|l| l.trouble.as_ref()),
        live.and_then(|l| l.state),
    ) {
        (true, _, _) => ("turned off", p.text_muted()),
        (_, Some(Trouble::Stopped(_)), _) => ("stopped", p.danger()),
        (_, Some(Trouble::Restarting(_)), _) => ("restarting…", p.warning()),
        (_, None, Some(State::Online)) => ("● connected", p.success()),
        (_, None, Some(State::SignedOut)) => ("signed out", p.warning()),
        (_, None, Some(State::Offline)) => ("▲ offline", p.warning()),
        (_, None, Some(State::Connecting) | None) => ("connecting…", p.text_muted()),
    };
    let face = match (live, network) {
        (Some(live), Some(n)) => logo(live, 28.0, p.network(n.spec())),
        _ => ui::icon(ui::Icon::Hash, 28.0, p.text_muted()),
    };
    let header = row![
        container(face).center_x(40).center_y(40),
        column![
            ui::sans(name, 17.0, Weight::Semibold, p.text_bright()),
            ui::mono(status.0, 11.0, status.1),
        ]
        .spacing(2),
    ]
    .spacing(12)
    .align_y(iced::Alignment::Center);

    let mut body = column![header].spacing(18).height(Length::Fill);
    if let Some(trouble) = live.and_then(|l| l.trouble.as_ref()) {
        let why = match trouble {
            Trouble::Restarting(why) => format!("{name} stopped ({why}) and is starting again."),
            Trouble::Stopped(why) => format!("{name} stopped: {why}."),
        };
        let mut col = column![text(why).size(ui::T_UI).color(p.text())].spacing(10);
        if matches!(trouble, Trouble::Stopped(_)) {
            col = col.push(
                ui::primary_button(
                    ui::sans("Restart", ui::T_UI, Weight::Semibold, p.accent_text()),
                    Some(act(Act::Restart(entry.id.clone()))),
                    p,
                    l,
                )
                .padding([6, 12]),
            );
        }
        let edge = p.warning();
        body = body.push(
            container(col)
                .padding([10, 12])
                .width(Length::Fill)
                .style({
                    let radius = l.rounding;
                    move |_| container::Style {
                        border: iced::border::rounded(radius).color(edge).width(1),
                        ..container::Style::default()
                    }
                }),
        );
    }

    match (live, network) {
        (Some(live), Some(network)) if !entry.off && live.trouble.is_none() => {
            body = body.push(if live.state == Some(State::Online) {
                signed_in(state, network)
            } else {
                sign_in(state, live, network)
            });
            if let Some(page) = settings(state, entry, live) {
                body = body.push(page);
            }
        }
        _ => {}
    }

    body = body.push(Space::new().height(Length::Fill));
    let confirm = all.confirm_remove.as_deref() == Some(entry.id.as_str());
    let off = button(ui::sans(
        if entry.off { "Turn on" } else { "Turn off" },
        ui::T_UI,
        Weight::Normal,
        p.text(),
    ))
    .on_press(act(Act::Off(entry.id.clone(), !entry.off)))
    .padding([8, 12])
    .style(flat_button_style(p, l));
    let danger = p.danger();
    let remove = ui::danger_button(ui::sans(
        if confirm {
            "Really remove? Click again".to_string()
        } else {
            format!("Remove {name}")
        },
        ui::T_UI,
        Weight::Semibold,
        danger,
    ), Some(act(Act::Remove(entry.id.clone()))), p, l);
    body = body
        .push(row![off, Space::new().width(Length::Fill), remove].align_y(iced::Alignment::Center))
        .push(
            text("Remove deletes it and everything it kept on this computer.")
                .size(12)
                .color(p.text_muted()),
        )
        .push(ui::mono(
            format!("integration · {}", entry.id),
            11.0,
            p.text_muted(),
        ));
    container(body)
        .padding(22)
        .width(380)
        .height(Length::Fill)
        .into()
}

/// Its settings page: a switch, a choice or a text field each.
fn settings<'a>(state: &'a App, entry: &'a Entry, live: &'a Live) -> Option<Element<'a, Message>> {
    use aflos_integration::SettingKind;
    let (p, l) = (&state.palette, &state.layout);
    let fields = &live.hello.as_ref()?.supports.settings;
    if fields.is_empty() {
        return None;
    }
    let stored = state.integrations.settings.get(&entry.id);
    let mut col = column![ui::section("settings", p)];
    for setting in fields {
        let value = super::setting_value(stored, setting);
        let (id, key) = (entry.id.clone(), setting.key.clone());
        let (label, help) = (setting.label.as_str(), setting.help.as_deref().unwrap_or_default());
        col = col.push(match &setting.kind {
            SettingKind::Switch { .. } => {
                let on = value.as_bool().unwrap_or(false);
                ui::switch_row(label, help, on, Some(act(Act::Setting(id, key, (!on).into()))), p)
            }
            SettingKind::Choice { choices, .. } => {
                let current = value.as_str().unwrap_or_default().to_owned();
                let options = choices.iter().map(|(choice, name)| {
                    (name.as_str(), *choice == current, act(Act::Setting(id.clone(), key.clone(), choice.clone().into())))
                });
                ui::setting_line(label, help, ui::segmented(options, p, l), p)
            }
            SettingKind::Text { .. } => {
                let typed = value.as_str().unwrap_or_default().to_owned();
                let (id2, key2) = (id.clone(), key.clone());
                let save = act(Act::Setting(id, key, typed.clone().into()));
                let field = text_input("", &typed)
                    .on_input(move |t| act(Act::SettingDraft(id2.clone(), key2.clone(), t)))
                    .on_submit(save.clone())
                    .padding([8, 10])
                    .size(ui::T_UI)
                    .style(ui::input_style(p, l));
                let save = ui::primary_button(ui::sans("Save", ui::T_UI, Weight::Semibold, p.accent_text()), Some(save), p, l);
                ui::setting_line(label, help, row![field, save].spacing(l.gap()).align_y(iced::Alignment::Center), p)
            }
        });
    }
    Some(col.into())
}

fn signed_in<'a>(state: &'a App, network: Network) -> Element<'a, Message> {
    let l = &state.layout;
    let p = &state.palette;
    let label = if state.accounts.confirm_sign_out {
        "Really sign out? Click again"
    } else {
        "Sign out"
    };
    let danger = p.danger();
    column![
        text("Signed in.").size(ui::T_UI).color(p.text()),
        ui::danger_button(container(ui::sans(label, 14.0, Weight::Semibold, danger)).center_x(Length::Fill), Some(Message::SignOut(network)), p, l)
            .width(Length::Fill)
            .padding([10, 16]),
    ]
    .spacing(12)
    .into()
}

/// The step it asks for: a QR code, a code, a form, or a web page.
fn sign_in<'a>(state: &'a App, live: &'a Live, network: Network) -> Element<'a, Message> {
    let (p, l) = (&state.palette, &state.layout);
    let all = &state.integrations;
    let submit = |label: &'static str| {
        ui::primary_button(
            container(ui::sans(label, 14.0, Weight::Semibold, p.accent_text()))
                .center_x(Length::Fill),
            Some(act(Act::Submit(network))),
            p,
            l,
        )
        .width(Length::Fill)
        .padding([10, 16])
    };
    let mut col = column![].spacing(12);
    match &live.sign_in {
        None => {
            col = col.push(
                text("Waiting for it to say how to sign in…")
                    .size(ui::T_UI)
                    .color(p.text_muted()),
            )
        }
        Some(SignIn::Qr { png, svg: markup }) => {
            let code: Element<'a, Message> = match (png.as_deref().and_then(decode), markup) {
                (Some(bytes), _) => image(image::Handle::from_bytes(bytes))
                    .width(200)
                    .height(200)
                    .into(),
                (None, Some(markup)) => svg(svg::Handle::from_memory(markup.clone().into_bytes()))
                    .width(200)
                    .height(200)
                    .into(),
                (None, None) => text("Getting a code…").size(12).into(),
            };
            let light = p.text_bright();
            col = col
                .push(
                    container(
                        container(code)
                            .padding(12)
                            .style({
                                let radius = l.rounding;
                                move |_| container::Style {
                                    background: Some(light.into()),
                                    border: iced::border::rounded(radius),
                                    ..container::Style::default()
                                }
                            }),
                    )
                    .center_x(Length::Fill),
                )
                .push(
                    text("Scan it with the app on your phone.")
                        .size(ui::T_UI)
                        .color(p.text()),
                );
        }
        Some(SignIn::Code { prompt }) => {
            col = col
                .push(text(prompt.clone()).size(ui::T_UI).color(p.text()))
                .push(
                    text_input("", &all.code).style(ui::input_style(p, l))
                        .on_input(|c| act(Act::Code(c)))
                        .on_submit(act(Act::Submit(network)))
                        .padding([10, 12])
                        .size(ui::T_UI),
                )
                .push(submit("Continue"));
        }
        Some(SignIn::Form { fields }) => {
            for f in fields {
                let name = f.name.clone();
                col = col.push(
                    column![
                        ui::mono(f.label.to_uppercase(), 11.0, p.text_muted()),
                        text_input("", all.form.get(&f.name).map_or("", String::as_str)).style(ui::input_style(p, l))
                            .on_input(move |v| act(Act::Field(name.clone(), v)))
                            .on_submit(act(Act::Submit(network)))
                            .secure(f.secret)
                            .padding([10, 12])
                            .size(ui::T_UI),
                    ]
                    .spacing(6),
                );
            }
            col = col.push(submit("Sign in"));
        }
        Some(SignIn::Web { url }) => {
            col = col.push(
                button(
                    container(ui::sans(
                        "Sign in in your browser",
                        14.0,
                        Weight::Semibold,
                        p.text_bright(),
                    ))
                    .center_x(Length::Fill),
                )
                .on_press(Message::OpenUrl(url.clone()))
                .width(Length::Fill)
                .padding(12)
                .style(flat_button_style(p, l)),
            );
        }
        Some(SignIn::Failed { error }) => {
            col = col.push(text(error.clone()).size(ui::T_UI).color(p.danger()))
        }
    }
    if let Some(error) = &live.sign_in_error {
        col = col.push(text(error.clone()).size(12).color(p.danger()));
    }
    col.into()
}

fn decode(b64: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.decode(b64).ok()
}
