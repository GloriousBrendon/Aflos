# Spec: `video` (Mesh calls)

Status: **APPROVED 2026-12-08** with every recommended answer (Q1–Q6); see
[PLAN-video.md](PLAN-video.md). It builds on [`calls`](SPEC-calls.md), which
left video and screen share for "a later slice" that reuses `mesh-media`.

## Objective

A Mesh call shows faces and screens as well as voices, without giving up
what makes calls private:

- **Camera** in a DM call and in a voice channel.
- **Screen or window share**, with a frame rate you choose.
- **Watch to receive:** a share costs nobody bandwidth until they choose
  to watch it.
- **End-to-end encrypted like voice**, on the same connections: friends
  directly, everyone else through relays.

### Not in this version

- Forwarding (an SFU). Each sender sends to each watcher, so a share has
  few watchers (V5).
- Simulcast: one encode per share, at the lowest cap among its watchers
  (V6).
- Recording, virtual backgrounds and blur.

## What exists, and what must be built

| Piece | Today | For `video` |
|---|---|---|
| `mesh-media` (Mesh-Node) | Cameras, screens and windows; H.264 in and out | Used by the engine as is |
| Call media (`media.rs`) | Voice as datagram kind 1, on each pair's connection | Hands kind 2 datagrams to video |
| `call` control stream | Invite, answer, hang up, voice-channel state | Offers, watching, keyframe asks |
| Aflos call bar | Voice only | Camera and screen buttons, the share picker, Watch buttons, video tiles (already drawn for integrations) |

## Decisions

| # | Decision |
|---|---|
| V1 | **A new datagram type** (Q1): kind `2`, `[2][call id 8][track 1][frame 4][part 1][parts 1][H.264]`. Track 0 is the camera, 1 the screen. An encoded frame goes in parts of at most 1100 bytes, so a datagram fits any path's MTU. A frame of more than 255 parts is dropped. |
| V2 | **Encryption is the call's** (C6): each pair has its own QUIC/TLS connection and nothing sits between them, so video is end-to-end encrypted as voice is. A relay carries ciphertext it can't read. |
| V3 | **Routes are the call's** (connection-privacy P14): a DM call with a friend goes direct when it can; a voice channel goes through relays, except between our own devices. |
| V4 | **Watch to receive** (Q2). A sender offers its camera or screen to everyone in the call (`Video` on the control stream, again every 5 s). A device asks for a track with `Watch`, and stops with `Watch` off; the sender sends a track only to its watchers. Our own preview is always local. |
| V5 | **Viewers** (Q3): a DM call has one viewer. In a voice channel, a track serves at most **3 watchers**; a fourth is told `Full` and Aflos shows the share as full. |
| V6 | **Quality** (Q4, Q5): camera 720p30 (1280 wide, 30 fps, 1.5 Mb/s). Screen 1080p15 (1920 wide, 15 fps, 2.5 Mb/s), or 1080p30 (4 Mb/s) when chosen. **Relays cap at 720p** (Q6): if any watcher is reached through a relay, the share is encoded at most 1280 wide and 1.5 Mb/s. |
| V7 | **Loss:** a frame missing a part is dropped, and the decoder waits for a keyframe. The watcher asks for one (`Keyframe`) at most once a second; the sender also sends one every 2 s (the encoder's own period) and when a watcher joins. |
| V8 | **In the engine**, as voice is (C4): capture, encode and decode run in mesh-node (feature `video`, on by default). Aflos gets JPEG frames (`meshVideo`, the same shape as an integration's video), so it reuses its tiles. Our preview is at most 10 fps and 480 wide. |
| V9 | **No telemetry:** no frame, ID or source name reaches the log or any server. Frame rate and size are shown on the tile, not reported. |
| V10 | **Older engines** can't read the new control messages and drop them: they never offer or watch, and calls with them stay voice only. |

## What others see

The people in the call see that you offer a camera or a screen, and see it
when they watch. Relays see encrypted datagrams, their size and timing, as
they do for voice: a share is visible as more traffic, not as content.

## Acceptance tests

1. In a DM call, either side turns the camera on; the other sees it after
   pressing Watch, at up to 720p30.
2. A screen share at 15 fps and at 30 fps; a window share.
3. In a voice channel, three people watch one screen share; a fourth sees
   "full".
4. Through a relay (Hide my IP on, or a voice channel), a 1080p share
   arrives at 1280 wide.
5. Turning the camera off, hanging up or leaving ends the tile on every side.
6. 10% datagram loss: the picture freezes for at most a second, then
   recovers.
7. Linux and Windows, either way round.

## Known limits

- On Linux, the desktop's own picker chooses the screen or window (the
  portal), so Aflos's picker only starts it.
- One encode per share: a watcher behind a relay lowers the share for
  direct watchers too.

## Questions, with the recommended answers taken

| # | Question | Answer |
|---|---|---|
| Q1 | A new datagram type, or video on streams? | A new datagram type (V1) |
| Q2 | Send to everyone, or watch to receive? | Watch to receive (V4) |
| Q3 | How many viewers? | 1:1, then 3 viewers per share (V5) |
| Q4 | Camera quality? | 720p30 (V6) |
| Q5 | Screen quality? | 1080p15, with a 30 fps option (V6) |
| Q6 | Through relays? | Capped at 720p (V6) |
