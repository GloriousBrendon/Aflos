# Plan: stickers in Aflos chats

Status: **RECORDED 2026-12-08**, with [SPEC-stickers.md](SPEC-stickers.md).

## Tasks

1. **Aflos only** (Mesh-Node's `dmSendFile` / `spaceSendFile` already take
   a kind): the collection folder, listed when the picker opens in an Aflos
   chat; "Add sticker…" (file dialog, type and size checked, copied in).
2. **Sending:** the file with its preview (ST1) and the kind `sticker`.
3. **Showing:** `mesh_dm::rows` draws an attachment whose type says
   `sticker` at 160 px wide from its preview.

## Checks

A unit test for the preview's size cap. Aflos: cargo check on Windows and
Linux.
