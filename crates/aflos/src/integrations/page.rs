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
            ui::sans("Integrations", 22.0, Weight::Semibold, p.text_bright()),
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
        row![
            text_input(
                "https://github.com/someone/their-integration",
                &ui_state.link
            )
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
            .style(flat_button_style(p)),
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
        list = list.push(
            row![
                column![
                    ui::sans(name, 14.0, Weight::Semibold, p.text_bright()),
                    ui::mono(format!("{} · {version}", entry.id), 11.0, p.text_muted()),
                ]
                .spacing(2)
                .width(Length::Fill),
                text(if entry.off { "turned off" } else { "on" })
                    .size(12)
                    .color(p.text_muted()),
            ]
            .spacing(10)
            .align_y(iced::Alignment::Center),
        );
    }
    col = col.push(list);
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
    let warn = p.warning();
    col = col.push(
        container(
            text(format!(
                "Made by someone else, not checked by Aflos. It can read the chats it connects to. Aflos only hands it what's listed above, but it's a program on your computer: install it only if you trust {publisher}."
            ))
            .size(13)
            .color(p.text()),
        )
        .padding([10, 12])
        .style(move |_| container::Style {
            border: iced::border::rounded(8).color(warn).width(1),
            ..container::Style::default()
        }),
    );
    col = col.push(
        row![
            button(ui::sans("Cancel", 13.0, Weight::Normal, p.text()))
                .on_press(act(Act::InstallCancel))
                .padding([8, 14])
                .style(flat_button_style(p)),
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
        .style(move |_| container::Style {
            border: iced::border::rounded(10).color(edge).width(1),
            ..container::Style::default()
        })
        .into()
}
