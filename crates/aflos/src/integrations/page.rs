//! Settings → Integrations (PLAN-integrations Tasks 11, 12): install one from
//! a link or a zip, with the consent screen before anything runs, and the
//! ones installed.

use super::{Act, install};
use crate::{App, Message, flat_button_style, ui};
use aflos_integration::Permission;
use iced::font::Weight;
use iced::widget::{Space, button, column, container, row, text, text_input};
use iced::{Element, Length};

fn act(a: Act) -> Message {
    Message::Integrations(a)
}

/// A permission in words, for the consent screen.
pub(crate) fn permission(p: Permission) -> &'static str {
    match p {
        Permission::Microphone => "Your microphone, in calls",
        Permission::Camera => "Your camera, in calls",
        Permission::Screen => "Sharing your screen, in calls",
        Permission::Notifications => "Notifications for new messages",
        Permission::Files => "Files you send or open through it",
    }
}

pub(crate) fn page<'a>(state: &'a App) -> Element<'a, Message> {
    let (p, l) = (&state.palette, &state.layout);
    let ui_state = &state.integrations.install;
    let mut col = column![
        column![
            ui::sans("Integrations", ui::T_2XL, Weight::Semibold, p.text_bright()),
            text("Other networks come to Aflos as integrations: programs other people make and publish. Install one by its GitHub link, or from a zip.")
                .size(13)
                .color(p.text_muted()),
        ]
        .spacing(6),
    ]
    .spacing(22);

    let ready = !ui_state.busy && !ui_state.link.trim().is_empty();
    let install = ui::primary_button(
        ui::sans(
            if ui_state.busy {
                "Fetching…"
            } else {
                "Install"
            },
            13.0,
            Weight::Semibold,
            p.accent_text(),
        ),
        ready.then(|| act(Act::InstallFromLink)),
        p,
        l,
    )
    .padding([8, 14]);
    let box_ = column![
        ui::section("install", p),
        official_list(state),
        row![
            text_input(
                "https://github.com/someone/their-integration",
                &ui_state.link
            ).style(ui::input_style(p, l))
            .on_input(|s| act(Act::InstallLink(s)))
            .on_submit(act(Act::InstallFromLink))
            .padding([8, 10])
            .size(13),
            install,
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center),
        button(ui::sans("Choose a zip…", 13.0, Weight::Normal, p.text()))
            .on_press_maybe((!ui_state.busy).then(|| act(Act::InstallPickZip)))
            .padding([6, 10])
            .style(flat_button_style(p, l)),
    ]
    .spacing(8);
    col = col.push(box_);
    if let Some((note, problem)) = &ui_state.note {
        col = col.push(text(note.clone()).size(13).color(if *problem {
            p.danger()
        } else {
            p.success()
        }));
    }
    if let Some(prepared) = &ui_state.pending {
        col = col.push(consent(state, prepared));
    }

    let mut list = column![ui::section("installed", p)].spacing(6);
    if state.integrations.entries.is_empty() {
        list = list.push(text("None yet.").size(13).color(p.text_muted()));
    }
    for entry in &state.integrations.entries {
        let live = state.integrations.live.get(&entry.id);
        let name = live
            .and_then(|l| l.hello.as_ref())
            .map_or(entry.id.clone(), |h| h.name.clone());
        let installed = super::installed_manifest(&entry.id);
        let version = installed
            .as_ref()
            .map_or_else(|| "bundled".to_string(), |m| format!("v{}", m.version));
        let mut line = row![
            column![
                ui::sans(name, 14.0, Weight::Semibold, p.text_bright()),
                ui::mono(
                    match install::installed_official(&super::dir(&entry.id)) {
                        true => format!("{} · {version} · official", entry.id),
                        false => format!("{} · {version}", entry.id),
                    },
                    11.0,
                    p.text_muted()
                ),
            ]
            .spacing(2)
            .width(Length::Fill),
            text(if entry.off { "turned off" } else { "on" })
                .size(12)
                .color(p.text_muted()),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);
        // A newer release: shown, applied only when asked (spec T4).
        if let Some(newer) = ui_state.updates.get(&entry.id) {
            line = line.push(
                button(ui::sans(
                    format!("Update to v{newer}"),
                    13.0,
                    Weight::Normal,
                    p.accent(),
                ))
                .on_press_maybe((!ui_state.busy).then(|| act(Act::Update(entry.id.clone()))))
                .padding([4, 10])
                .style(flat_button_style(p, l)),
            );
        }
        list = list.push(line);
    }
    list = list.push(
        button(ui::sans(
            "Check for updates",
            12.0,
            Weight::Normal,
            p.text_muted(),
        ))
        .on_press(act(Act::CheckUpdates))
        .padding([4, 10])
        .style(flat_button_style(p, l)),
    );
    col = col.push(list);
    if !state.integrations.paused.is_empty() {
        col = col.push(column![ui::section("paused this run", p), paused_list(state)].spacing(6));
    }
    col = col.push(
        text(
            "Each integration's sign-in, settings, turn off and remove are on its Accounts panel.",
        )
        .size(12)
        .color(p.text_muted()),
    );
    container(col).max_width(720).into()
}

/// The consent screen (spec T2): what it is, who made it, where it came
/// from, what it asks for, and plainly that Aflos didn't check it.
fn consent<'a>(state: &'a App, prepared: &'a install::Prepared) -> Element<'a, Message> {
    let (p, l) = (&state.palette, &state.layout);
    let m = &prepared.manifest;
    let publisher = if m.publisher.trim().is_empty() {
        "someone who didn't say".to_string()
    } else {
        m.publisher.clone()
    };
    let replacing = state.integrations.entries.iter().any(|e| e.id == m.id);
    let mut col = column![
        ui::sans(
            format!("Install {} {}?", m.name, m.version),
            17.0,
            Weight::Semibold,
            p.text_bright()
        ),
        text(format!(
            "Made by {publisher}. From {}.",
            prepared.from.describe()
        ))
        .size(13)
        .color(p.text()),
    ]
    .spacing(10);
    if replacing {
        col = col.push(
            text("It replaces the copy you have; its sign-in and settings stay.")
                .size(13)
                .color(p.text()),
        );
    }
    let mut asks = column![ui::mono("IT ASKS FOR", 11.0, p.text_muted())].spacing(4);
    asks = asks.push(
        text("• The internet, to reach its network")
            .size(13)
            .color(p.text()),
    );
    for perm in &m.permissions {
        asks = asks.push(
            text(format!("• {}", permission(*perm)))
                .size(13)
                .color(p.text()),
        );
    }
    col = col.push(asks);
    // Official ones are signed by Aflos (spec T6); the rest get the warning.
    let (warn, note) = if prepared.official {
        (
            p.success(),
            "Official Aflos integration: signed by Aflos, and supported by Aflos.".to_string(),
        )
    } else {
        (
            p.warning(),
            format!(
                "Made by someone else, not checked by Aflos. It can read the chats it connects to. Aflos only hands it what's listed above, but it's a program on your computer: install it only if you trust {publisher}."
            ),
        )
    };
    col = col.push(
        container(text(note).size(13).color(p.text()))
            .padding([10, 12])
            .style({
                let radius = l.rounding;
                move |_| container::Style {
                    border: iced::border::rounded(radius).color(warn).width(1),
                    ..container::Style::default()
                }
            }),
    );
    col = col.push(
        row![
            button(ui::sans("Cancel", 13.0, Weight::Normal, p.text()))
                .on_press(act(Act::InstallCancel))
                .padding([8, 14])
                .style(flat_button_style(p, l)),
            Space::new().width(Length::Fill),
            ui::primary_button(
                ui::sans("Install", 13.0, Weight::Semibold, p.accent_text()),
                Some(act(Act::InstallConfirm)),
                p,
                l,
            )
            .padding([8, 14]),
        ]
        .align_y(iced::Alignment::Center),
    );
    let edge = p.border_ctrl();
    container(col)
        .padding(16)
        .style({
            let radius = l.rounding;
            move |_| container::Style {
                border: iced::border::rounded(radius).color(edge).width(1),
                ..container::Style::default()
            }
        })
        .into()
}

/// Its name, for a dialog about one that may not be running.
fn name_of(state: &App, id: &str) -> String {
    let live = state
        .integrations
        .live
        .get(id)
        .and_then(|l| l.hello.as_ref())
        .map(|h| h.name.clone());
    live.or_else(|| super::installed_manifest(id).map(|m| m.name))
        .unwrap_or_else(|| id.to_owned())
}

/// A dialog card over everything, on a dimmed backdrop.
fn dialog<'a>(state: &'a App, body: iced::widget::Column<'a, Message>) -> Element<'a, Message> {
    let l = &state.layout;
    let p = &state.palette;
    let (fill, edge, scrim) = (
        p.surface(),
        p.border_ctrl(),
        crate::theme::alpha(p.background(), 0.7),
    );
    // Opaque: nothing under the scrim takes clicks, hover or the wheel.
    iced::widget::opaque(container(
        container(body.spacing(14))
            .padding(22)
            .max_width(480)
            .style({
                let radius = l.rounding;
                move |_| container::Style {
                    background: Some(fill.into()),
                    border: iced::border::rounded(radius).color(edge).width(1),
                    ..container::Style::default()
                }
            }),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center_x(Length::Fill)
    .center_y(Length::Fill)
    .style(move |_| container::Style {
        background: Some(scrim.into()),
        ..container::Style::default()
    }))
}

/// After a crash while handling one (spec T8): remove it, turn it off, or
/// keep it. It doesn't run until this is answered.
pub(crate) fn crash_dialog<'a>(state: &'a App, id: &'a str) -> Element<'a, Message> {
    let (p, l) = (&state.palette, &state.layout);
    let name = name_of(state, id);
    let flat = |label: String, press: Message| {
        button(ui::sans(label, 13.0, Weight::Normal, p.text()))
            .on_press(press)
            .padding([8, 12])
            .style(flat_button_style(p, l))
    };
    dialog(
        state,
        column![
            ui::sans(format!("Aflos closed while handling {name}"), 17.0, Weight::Semibold, p.text_bright()),
            text(format!(
                "Something {name} sent made Aflos close. It isn't running now. Remove it, turn it off for now, or keep it and start it again."
            ))
            .size(13)
            .color(p.text()),
            row![
                flat(format!("Keep {name}"), act(Act::CrashKeep(id.to_owned()))),
                flat("Turn it off".into(), act(Act::CrashOff(id.to_owned()))),
                Space::new().width(Length::Fill),
                ui::primary_button(
                    ui::sans(format!("Remove {name}"), 13.0, Weight::Semibold, p.accent_text()),
                    Some(act(Act::CrashRemove(id.to_owned()))),
                    p,
                    l,
                )
                .padding([8, 12]),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
        ],
    )
}

/// A safe start (spec T9): integrations are paused; start them one at a
/// time.
pub(crate) fn safe_notice<'a>(state: &'a App) -> Element<'a, Message> {
    let (p, l) = (&state.palette, &state.layout);
    let mut body = column![
        ui::sans("Integrations are paused", 17.0, Weight::Semibold, p.text_bright()),
        text("Aflos closed while starting, twice in a row (or you started it with --safe), so this time it started without integrations. Start them one at a time; if Aflos closes again, the last one you started is the cause.")
            .size(13)
            .color(p.text()),
    ];
    body = body.push(paused_list(state));
    body = body.push(row![
        Space::new().width(Length::Fill),
        ui::primary_button(
            ui::sans("Done", 13.0, Weight::Semibold, p.accent_text()),
            Some(act(Act::SafeSeen)),
            p,
            l
        )
        .padding([8, 14]),
    ]);
    dialog(state, body)
}

/// WhatsApp and Discord are no longer built in (spec M1), said once to
/// someone who used them in 0.6.
pub(crate) fn moved_notice<'a>(state: &'a App) -> Element<'a, Message> {
    let (p, l) = (&state.palette, &state.layout);
    let body = column![
        ui::sans("WhatsApp and Discord are no longer built in", 17.0, Weight::Semibold, p.text_bright()),
        text("Signing in to personal WhatsApp and Discord accounts from another app is against their terms of service, so Aflos 0.7 took them out. Your Aflos network and Matrix chats are unchanged, and Matrix bridges keep working. Other networks can come back as integrations: Settings → Integrations. Your old WhatsApp and Discord folders were left as they were.")
            .size(13)
            .color(p.text()),
        row![
            Space::new().width(Length::Fill),
            ui::primary_button(
                ui::sans("OK", 13.0, Weight::Semibold, p.accent_text()),
                Some(act(Act::MovedSeen)),
                p,
                l
            )
            .padding([8, 14]),
        ],
    ];
    dialog(state, body)
}

/// Each paused integration with its Start.
fn paused_list<'a>(state: &'a App) -> Element<'a, Message> {
    let l = &state.layout;
    let p = &state.palette;
    let mut list = column![].spacing(6);
    for entry in state
        .integrations
        .entries
        .iter()
        .filter(|e| state.integrations.paused.contains(&e.id))
    {
        list = list.push(
            row![
                ui::sans(
                    name_of(state, &entry.id),
                    13.0,
                    Weight::Normal,
                    p.text_bright()
                )
                .width(Length::Fill),
                button(ui::sans("Start", 13.0, Weight::Normal, p.accent()))
                    .on_press(act(Act::Resume(entry.id.clone())))
                    .padding([4, 10])
                    .style(flat_button_style(p, l)),
            ]
            .align_y(iced::Alignment::Center),
        );
    }
    list.into()
}

/// The sign-in screen's way to integrations (spec T10): its button, and
/// the list with turn off and remove, without signing in.
pub(crate) fn rescue<'a>(state: &'a App) -> Element<'a, Message> {
    let (p, l) = (&state.palette, &state.layout);
    let all = &state.integrations;
    if all.entries.is_empty() {
        return Space::new().into();
    }
    if !all.rescue_open {
        return container(
            button(ui::sans(
                "Integrations",
                12.0,
                Weight::Normal,
                p.text_muted(),
            ))
            .on_press(act(Act::Rescue(true)))
            .padding([6, 10])
            .style(flat_button_style(p, l)),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_right(Length::Fill)
        .align_bottom(Length::Fill)
        .padding(12)
        .into();
    }
    let mut list = column![].spacing(8);
    for entry in &all.entries {
        let confirm = all.confirm_remove.as_deref() == Some(entry.id.as_str());
        let paused = all.paused.contains(&entry.id);
        let mut line = row![
            column![
                ui::sans(
                    name_of(state, &entry.id),
                    14.0,
                    Weight::Semibold,
                    p.text_bright()
                ),
                ui::mono(
                    match (entry.off, paused) {
                        (true, _) => "turned off",
                        (false, true) => "paused",
                        _ => "on",
                    },
                    11.0,
                    p.text_muted()
                ),
            ]
            .spacing(2)
            .width(Length::Fill),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center);
        if paused {
            line = line.push(
                button(ui::sans("Start", 13.0, Weight::Normal, p.text()))
                    .on_press(act(Act::Resume(entry.id.clone())))
                    .padding([4, 10])
                    .style(flat_button_style(p, l)),
            );
        }
        line = line
            .push(
                button(ui::sans(
                    if entry.off { "Turn on" } else { "Turn off" },
                    13.0,
                    Weight::Normal,
                    p.text(),
                ))
                .on_press(act(Act::Off(entry.id.clone(), !entry.off)))
                .padding([4, 10])
                .style(flat_button_style(p, l)),
            )
            .push(
                button(ui::sans(
                    if confirm { "Really remove?" } else { "Remove" },
                    13.0,
                    Weight::Normal,
                    p.danger(),
                ))
                .on_press(act(Act::Remove(entry.id.clone())))
                .padding([4, 10])
                .style(flat_button_style(p, l)),
            );
        list = list.push(line);
    }
    dialog(
        state,
        column![
            ui::sans("Integrations", 17.0, Weight::Semibold, p.text_bright()),
            text("Turn off or remove one that's causing trouble, without signing in.")
                .size(13)
                .color(p.text()),
            list,
            row![
                Space::new().width(Length::Fill),
                ui::primary_button(
                    ui::sans("Close", 13.0, Weight::Semibold, p.accent_text()),
                    Some(act(Act::Rescue(false))),
                    p,
                    l
                )
                .padding([8, 14]),
            ],
        ],
    )
}

/// The official integrations Aflos lists (spec Q2), each a press away from
/// its consent card. Nothing while there are none.
fn official_list<'a>(state: &'a App) -> Element<'a, Message> {
    let l = &state.layout;
    let p = &state.palette;
    if install::OFFICIAL.is_empty() {
        return Space::new().into();
    }
    let mut col = column![ui::mono("OFFICIAL", 11.0, p.text_muted())].spacing(4);
    for (name, link) in install::OFFICIAL {
        col = col.push(
            row![
                ui::sans(*name, 14.0, Weight::Normal, p.text_bright()).width(Length::Fill),
                button(ui::sans("Install", 13.0, Weight::Normal, p.accent()))
                    .on_press(act(Act::InstallOfficial(link.to_string())))
                    .padding([4, 10])
                    .style(flat_button_style(p, l)),
            ]
            .align_y(iced::Alignment::Center),
        );
    }
    col.into()
}
