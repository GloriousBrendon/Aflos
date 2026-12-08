# Plan: `video` (Mesh calls)

Status: **APPROVED 2026-12-08**, with [SPEC-video.md](SPEC-video.md).

## Overview

Video goes where voice went: the engine captures, encodes, sends, receives
and decodes; Aflos shows frames and sends commands. Then the same path
carries a screen share's sound and the soundboard.

## Decisions taken while planning

- **A video's datagrams arrive on the voice receiver.** `media.rs` reads every
  datagram already; kind 2 goes to the video task.
- **Aflos's frames are JPEG**, like an integration's: `meshVideo {track,
  local, jpeg}`, with `track` the person's ID, or `<id>:screen`. Our own
  are `me` and `me:screen`.
- **Commands:** `callCamera [on|off, camera]`, `callScreen [source|"", fps]`
  (`""` stops), `callWatch [id, camera|screen, on|off]`, `videoSources`
  (answered by `meshVideoSources {cameras, screens}`).
- **`meshCall`** gains `camera` and `screen` (ours on) and `videos`: each
  offer, `{who, track, watching, full}`.
- **A share's sound** (N4) uses datagram kind 3, `[3][call id 8][seq 4][opus]`,
  stereo Opus at 96 kb/s, sent to the screen's watchers only and mixed into
  their call. It's captured as `aflos-media`'s share sound does: process
  loopback without our own process on Windows, a PipeWire monitor on Linux.
- **The soundboard** (N5) mixes a clip into our voice after the mic's
  processing, so it goes out as voice does: same datagrams, same
  encryption. We hear it too. Clips are files we choose, at most 10 s.

## Tasks

### Phase 1: the engine (Mesh-Node), N1b

**Task 1: datagrams and frames.** `video.rs`: kind 2 parts out, frames back
together, dropped when a part is missing. Accept: unit tests for split,
join, loss and out-of-order.

**Task 2: offers and watching.** `CallMsg::Video`, `Watch`, `Keyframe` and
`Full`; watchers per track, capped (V5); offers sent again every 5 s and
dropped after 15 s unheard. Accept: unit tests for the cap.

**Task 3: capture, encode, decode.** A thread per track we share; a decoder
per (device, track); JPEG out as `meshVideo`; the relay cap (V6) from
whether each watcher is on the direct node. Accept: cargo test; fmt; clippy.

### Phase 2: Aflos, N1c

**Task 4: events and commands.** `aflos-mesh` reads `meshVideo`,
`meshVideoEnded` and `meshVideoSources`, and the new `meshCall` fields.

**Task 5: the call bar.** Camera and screen buttons, the share picker with a
15/30 fps choice, Watch on each offer, tiles in the call bar. Accept: the
spec's tests 1–5 in real use.

### Phase 3: sound

**Task 6 (N4): a share's sound.** `mesh-media` gains `ShareAudio` from
`aflos-media`; the engine sends it as kind 3 to the screen's watchers, who
mix it in. Aflos: a "with sound" switch in the share picker.

**Task 7 (N5): the soundboard.** `callSound [path, volume]` plays a clip
into our voice; Aflos keeps a list of clips (add, remove, play) in Settings
and a soundboard button in the call bar.
