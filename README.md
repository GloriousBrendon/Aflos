<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="design/logo/aflos-horizontal-dark.png">
    <img src="design/logo/aflos-horizontal-light.png" alt="Aflos: Encrypted. Decentralized. Yours." width="480">
  </picture>
</p>

<p align="center"><b>Encrypted. Decentralized. Yours.</b></p>

Aflos (Afrikaans for "relay") is a chat app for Linux and Windows, written in
Rust. It has its own peer-to-peer network, with direct messages, group chats,
Discord-style Spaces and voice calls, end-to-end encrypted and with no central
server. It can also sign in to your Matrix account, and other networks come as
integrations you install (see [Integrations](#integrations)), so those chats
sit in the same window.

**Aflos is for people 18 and over** (see [TERMS.md](TERMS.md)).

Aflos began as a Matrix client called Mesh. Some older notes still use that
name (see [design/mesh/README.md](design/mesh/README.md)).

## What works today

The Aflos network runs in `mesh-node`, a helper from the Mesh-Node repo that
Aflos starts beside itself. Calls and the full set of Space features need
Mesh-Node's current `main`, which is what the release builds bundle.

- **Identity.** A username and password unlock a keystore on your device
  (Argon2id, XChaCha20). There's no email and no phone number. You can link a
  second device with a one-time code, and save or restore a `.mks` backup.
- **Friends.** Add friends by friend code or ID. You can see who is online and
  block people.
- **Direct and group messages.** Edits, deletes, reactions, typing, read marks
  and files. Group chats hold up to 10 people.
- **Spaces.** Discord-style servers with up to 50 members and 100 channels,
  plus categories, roles (owner, admin, member), admin-only channels,
  mentions, replies, files, kicks and bans.
- **Profiles.** A profile you can rice (avatar, banner, background, bio,
  links, gallery, song, status, your colors) that only friends get, a Top 8
  friends agree to be in, and a card per Space for everyone else.
- **Voice calls.** 1:1 calls in DMs, and voice channels in Spaces for up to
  10 people. Push to talk, echo cancellation, automatic gain and noise
  suppression are built in, with a mic test and per-person volume. Calls are
  voice only for now.
- **End-to-end encryption.** Messages, group messages, Space events and files
  are encrypted per device with Olm (vodozemac). Each file gets its own key.
  Call audio goes straight between devices over encrypted QUIC.
- **Decentralized, not serverless.** Devices connect to each other directly
  (iroh QUIC, with hole punching). When a direct path fails, they fall back to
  relay servers. Friend codes, address lookup and offline delivery (kept about
  30 days) go through seed nodes. Relays and seeds never see message
  contents, though a seed does see lookup IDs, timing and sizes. Aflos ships
  with the project's own relay and seed, which are currently reachable only
  from the home network, plus n0's public relays. You can run your own seed
  (`MESH_SEEDS`).
- **Matrix.** Rooms, spaces, DMs, E2EE with device verification and key
  backup, 1:1 voice calls, attachments, reactions, read receipts and
  notifications. See [Matrix](#matrix) below.
- **Integrations.** Other networks plug in as integrations: programs anyone
  can build and publish on GitHub, installed from a link or a zip. See
  [Integrations](#integrations).

**Planned:** rice-able profiles, video and screen share on Aflos calls, and a
relay and seed that people outside the home network can reach. See
[ROADMAP.md](ROADMAP.md).

**Known limits:**

- **Drag and drop on Wayland.** Dropping files on the window works on Windows
  and X11, but not under Wayland (Hyprland, KDE, GNOME) yet: it waits for
  winit's new drag-and-drop API
  ([rust-windowing/winit#4571](https://github.com/rust-windowing/winit/pull/4571),
  merged for winit 0.31, still in beta) and for iced, on winit 0.30 today, to
  pick it up ([#11](https://github.com/GloriousBrendon/Aflos/issues/11)).
  Instead, copy the files in your file manager (or with `wl-copy`) and press
  Ctrl+V in the message box.

## Layout

```
crates/
  aflos          The iced GUI: every pane, settings, theming, the Aflos
                 network screens, updates.
  aflos-core     Matrix: login, sync, rooms, timeline, E2EE, verification,
                 1:1 voice calls. No UI dependencies.
  aflos-mesh     Talks to mesh-node (the Aflos network) over stdio.
  aflos-integration  The integration protocol, its host, the test harness
                 and the signing tool.
docs/integrations/  How to build an integration, with a template.
installer/       Windows setup (Inno Setup) and the Linux installer.
```

## Theming

Aflos wears your desktop. By default it follows your rice:

- **Colours** from `~/.config/themes/active/colors.conf` (`$bg2`, `$bg1`,
  `$surface`, `$accent`, `$text` as `$key = rgba(rrggbbaa)`; override the path
  with `AFLOS_THEME_FILE`). The other colours (bright and muted text, borders,
  text on accent) are derived, and muted text is lightened until it passes
  4.5:1 contrast.
- **Fonts** from fontconfig on Linux (`fc-match sans-serif` and `monospace`),
  read when Aflos starts. Set `font_from_system = false` in `config.toml` to
  use the bundled IBM Plex Sans and JetBrains Mono instead (Windows always
  does).
- **Gaps, border width and rounding** from `~/.config/hypr/hyprland.conf`
  (`general { gaps_in gaps_out border_size }`, `decoration { rounding }`,
  following `source = …` includes). Set `layout_from_hyprland = false` in
  `config.toml` to use the defaults instead.

Both files are watched: edit them and Aflos restyles within a second.
Missing files fall back to the defaults in [design/DESIGN.md](design/DESIGN.md).

Settings → **Rice** (gear icon in the user panel) switches between "Follow my
rice", the built-in presets (Catppuccin Mocha, Nord, Gruvbox Dark) and "Custom
theme.toml", shows every colour token (and which are derived), the layout
values, the message density, the background (an animation: digital rain, a
drifting mesh or stars, or none; and a background image of your own) and three
switches: translucent panes, network tags and plain-text mode (no image
downloads). With "Custom theme.toml" chosen, click any colour to change it
(hex, hue, saturation, lightness): theme.toml is saved as you go, and a first
custom theme starts from the colours you had. "Export theme" copies the current
look as a theme.toml to the clipboard. Custom theme.toml is
read from `~/.config/aflos/theme.toml` (`%APPDATA%\aflos\theme.toml` on
Windows), see [theme.example.toml](theme.example.toml). The choice persists in
`~/.config/aflos/config.toml` (`%APPDATA%\aflos\config.toml` on Windows).

## Integrations

Networks other than Aflos's own and Matrix are integrations: separate
programs that talk to Aflos over a small protocol (JSON lines on stdin and
stdout) and get only what you allow. Install one in Settings → Integrations
by pasting its GitHub link or choosing its zip; Aflos shows what it asks for
before anything runs, checks its checksum, and asks again when an update
wants more. If one breaks Aflos, the next start names it and offers to remove
it (`aflos --safe` starts with all integrations paused).

Integrations signed by Aflos are marked **Official**. Anyone can build one:
see [docs/integrations](docs/integrations/README.md).

**WhatsApp and Discord** were built into Aflos until 0.6.x, signing in to
personal accounts. That's against WhatsApp's and Discord's terms of service,
so they were removed in 0.7.0; the code stays in this repository's history.
Aflos won't make or list integrations that break a service's terms. Matrix
bridges (such as mautrix-discord) keep working through Matrix.

### Discord voice button

Add `discord_voice_url = "https://…"` to `config.toml` and a 🎧 button appears
in the channel pane that opens it in your browser, e.g. a self-hosted browser
running Discord web, for voice alongside a text-only Discord bridge. Or set
`discord_voice_command = "…"` to have the button run a command instead (say, a
script that shows or hides a voice window); it wins over the URL.

## Build & run

```sh
cargo run -p aflos
```

For the Aflos network, build `mesh-node` from a Mesh-Node checkout next to this
one and put it beside the `aflos` binary (the installers do this).

Your identity, accounts and chats (sessions, sqlite stores, E2EE keys) live in
the platform data dir: `~/.local/share/aflos` on Linux, `%APPDATA%\aflos` on
Windows. `AFLOS_DATA=<folder>` runs a second, separate copy.

**Upgrading from Mesh:** on its first start Aflos copies the old `mesh` data
and config folders to `aflos` and leaves the old ones as they were.

## Linux

`installer/install-linux.sh` builds Aflos and `mesh-node`, and installs them
for your user: `aflos` and `mesh-node` in `~/.local/bin`, Aflos's icons
(hicolor) and an `aflos.desktop` entry. `--uninstall` removes them
and everything Aflos keeps: your identity, accounts, chats and settings. Over a Mesh install it removes Mesh's old
files and leaves `~/.local/bin/mesh` as a link to `aflos`.

## Windows

`installer\build.ps1` builds Aflos, `mesh-node` and
`dist\Aflos-Setup-<version>.exe` (needs
[Inno Setup 6](https://jrsoftware.org/isinfo.php):
`winget install JRSoftware.InnoSetup --scope user`). The setup installs per user
without an admin prompt, adds Aflos to the Start menu and Settings → Apps, and
can add a desktop shortcut and start Aflos at sign-in. Over a Mesh install it
updates in place. Uninstalling removes everything Aflos keeps on the PC:
your identity, accounts, chats and settings (`%APPDATA%\aflos`). An update
keeps them.

**Check for updates** (Settings footer) fetches the newest release from GitHub,
checks it against the release's `SHA256SUMS` and installs it.

## Matrix

- Password login and session restore across restarts.
- Room list sorted by recency, split into "Direct messages" and "Rooms"
  sections, with unread badges and room avatars.
- Timeline for the selected room: messages grouped by day and by author,
  anchored to the newest message, from the latest 50 events. Fenced code blocks
  and `inline code`, images (downloaded and decrypted, with a filename · size
  caption), reactions, joins, leaves and renames as small system lines, and
  "… is typing" under the composer. Three densities: `cozy` (default),
  `compact` (no avatars, one line per message) and `irc`
  (`[14:02] <nick> text`), set with `density = "compact"` in `config.toml`.
- Push-driven updates: the UI refreshes when sync delivers events (no polling).
- Sending messages (composed as Markdown — `**bold**` etc. works), attachments
  and reactions; read receipts; desktop notifications.
- E2EE device verification: incoming verification requests show a banner with
  accept/decline and the emoji SAS confirm flow. Verify Aflos from another
  client (e.g. Element) to unlock encrypted rooms.
- Secure Backup (server-side key backup + recovery): set it up, save the
  recovery key once, and restore your message keys on a new session.
- Spaces: rooms are grouped by their `m.space`; `Alt+1..9` switches space and
  `Ctrl+K` opens a jump palette over all rooms and spaces.
- Network tags: Discord rooms bridged by mautrix-discord (their `m.bridge`
  state event) and their users are tagged `dc`.
- 1:1 voice calls with the legacy Matrix VoIP events (`m.call.*`, v1), so they
  work with Element's 1:1 calls. WebRTC with Opus; ICE uses the homeserver's
  TURN server.

Not there yet for Matrix: echo cancellation, video calls, group (Element Call)
calls, history pagination on scroll-up, sending our own typing notices,
joining or creating spaces, and Discord friend requests through the bridge.

## License

Copyright (C) 2026 GloriousBrendon

Aflos and `mesh-node`, its network engine (from the Mesh-Node repo, shipped
in every release), are both free software: you can redistribute them and/or
modify them under the terms of the GNU Affero General Public License as
published by the Free Software Foundation, either version 3 of the License,
or (at your option) any later version (AGPL-3.0-or-later). See
[LICENSE](LICENSE). Contributions: see [CONTRIBUTING.md](CONTRIBUTING.md).

The Michroma font keeps the SIL Open Font License.

## Trademark

The Aflos name and logo are not covered by the code license. Forks and
redistributions of modified versions must use a different name and logo. The
brand assets are all rights reserved; see
[design/brand/aflos/LICENSE.txt](design/brand/aflos/LICENSE.txt).
