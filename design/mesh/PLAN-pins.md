# Plan: pins in Aflos chats

Status: **RECORDED 2026-12-08**, with [SPEC-pins.md](SPEC-pins.md).

## Tasks

1. **Mesh-Node `mesh-dm`:** `Body::Pin` and `SpaceBody::Pin`, added last to
   their enums so every earlier body keeps its encoding. `Chat` folds a pin
   into its message like a reaction (PN2), dropping a Space pin from
   anyone who isn't a moderator (PN3). `Shown` gains `pinned`.
2. **Mesh-Node commands:** `dmPin [message, on]`, `spacePin [space,
   channel, message, on]` (refused `not-allowed` for a member); `dmPins
   [chat]` and `spacePins [space, channel]` answer `meshPins {id | space +
   channel, events}`. Page lines gain `pinned`.
3. **Aflos:** `aflos-mesh` gets the commands and `Event::Pins`. "Pin" and
   "Unpin" in a Mesh message's menu (in a Space only for the owner and
   admins); the pins button opens the existing pins pane, filled from
   `meshPins`; "Jump" scrolls to the message if it's loaded.

## Checks

`mesh-dm` tests: a pin folds and unpins; a member's pin in a Space is
dropped; an old body still decodes. Aflos: cargo check on Windows and Linux.
