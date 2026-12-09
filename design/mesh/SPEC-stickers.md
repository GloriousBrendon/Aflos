# Spec: stickers in Aflos chats

Status: **RECORDED 2026-12-08** (built without a review step, as asked);
see [PLAN-stickers.md](PLAN-stickers.md).

## Objective

Send a sticker in a DM, a group DM or a Space channel from a collection
kept on this device, and add pictures to that collection.

## Decisions

| # | Decision |
|---|---|
| ST1 | **A sticker is a picture sent as a file with a sticker flag:** the encrypted file as any other, its type `image/png; sticker` (the kind Mesh-Node's file commands carry). Its preview is the picture itself when it's 16 KB or less, else a PNG (to keep transparency) or JPEG thumbnail of 16 KB at most. |
| ST2 | **Shown as a sticker:** 160 px wide, from its preview, without opening the file. Versions that don't know the flag show it as an ordinary picture. |
| ST3 | **The collection is a folder on this device** (`stickers` in Aflos's data folder). Nothing about it is synced or sent anywhere; a sticker leaves the device only when you send it. |
| ST4 | **Adding:** "Add sticker…" in the picker of an Aflos chat picks a PNG, WebP, GIF or JPEG of 1 MB at most and copies it into the collection. Removing is deleting the file. |
| ST5 | **The picker:** the emoji button in an Aflos chat shows the collection under "Stickers"; a click sends one at once. |

## Not in this version

- Packs, sharing a collection, renaming, or animated previews.
