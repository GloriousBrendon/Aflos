# Spec: pins in Aflos chats

Status: **RECORDED 2026-12-08** (built without a review step, as asked);
see [PLAN-pins.md](PLAN-pins.md).

## Objective

Pin a message in a DM, a group DM or a Space channel; everyone in the chat
sees it in the pins pane that integration chats already have.

## Decisions

| # | Decision |
|---|---|
| PN1 | **A pin is an event** that points at a message: `Pin {target, on}` in a DM or group, `Pin {channel, target, on}` in a Space. `on: false` unpins. Encrypted and delivered like a reaction. |
| PN2 | **The newest pin event for a message wins**, by its place in the chat (the same order edits and reactions use). |
| PN3 | **Who may pin:** anyone in a DM or group DM; in a Space, the owner and admins (the role that may delete anyone's message, S8). Spaces have roles, not per-feature permissions, so "may pin" is that role. A pin from anyone else is dropped by every device, as a delete from them is. |
| PN4 | **The pins pane lists the chat's pinned messages**, newest first, from this device's store (`dmPins`, `spacePins`). It loads the whole chat on this device to find them; nothing is asked of anyone else. |
| PN5 | **Old versions:** a `Pin` is a body they can't read, so they drop it (`Unread::Garbage`, answered OK). They see the message unpinned. |
| PN6 | **A deleted message's pin goes with it**, as its reactions do. |

## Not in this version

- A cap on pins per chat, and a system line saying who pinned what.
