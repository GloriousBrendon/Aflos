# Plan: message search in Aflos chats

Status: **RECORDED 2026-12-08**, with [SPEC-search.md](SPEC-search.md).

## Tasks

1. **Mesh-Node:** `dmSearch [chat, query]` and `spaceSearch [space,
   channel, query]` read the chat's whole history from the store, match
   (SR3) and answer `meshFound {id | space + channel, query, total,
   events}`.
2. **Aflos:** `aflos-mesh` gets the commands and `Event::Found`. The chat
   header's Search button opens the existing search pane; for an Aflos chat
   it runs the engine search, hides "every chat here" and shows SR2's line.
   A hit opens its chat.

## Checks

A unit test for the matching. Aflos: cargo check on Windows and Linux.
