# Plan: link previews in Aflos chats

Status: **RECORDED 2026-12-08**, with [SPEC-link-previews.md](SPEC-link-previews.md).

## Tasks

1. **Mesh-Node:** `Extra::Embed`, checked against LP6. `dmSendEmbed [chat,
   text, reply_to, embed]` and `spaceSendEmbed [space, channel, text,
   reply_to, embed, mentions…]` send the message and then its embed (`embed`
   is JSON: `url, title, description, site, image` as hex). Page lines gain
   `embed`.
2. **Aflos:** a `link_preview` module: the first link in a text, the fetch
   (reqwest with a 5 s timeout and size caps), Open Graph parsing and the
   picture's preview. The setting `link_previews` (off), with LP3's text.
   Sending in an Aflos chat with it on fetches first, then sends with the
   embed (or without). A message with an embed shows the card the timeline
   already draws, its picture under it.

## Checks

Unit tests for the link finder and the tag parser. Aflos: cargo check on
Windows and Linux.
