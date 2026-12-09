# Roadmap to Aflos 1.0

Status: **2026-12-09, at 0.7.0.** R1, R3, R4 and R5 decided on
2026-11-26; R2, R6, R7 and R8 on 2026-12-09 (below). This file
is the one roadmap. Written from the capability map, the specs, what
0.7.0 does today and the research in
[docs/ideas/aflos-1.0.md](docs/ideas/aflos-1.0.md). "1.0" here means:
ready to market and sell to businesses. Each phase gets its spec and plan
as usual; this file only orders the work, and
[design/PLAN-1.0.md](design/PLAN-1.0.md) with
[design/TODO-1.0.md](design/TODO-1.0.md) breaks it into tasks. Versions
follow the rule of 2026-11-26: small, compatible updates are patches; a
minor version only for a change that alters the app at its foundations.

## Where 0.7.0 stands

Working: identity with password and backups, device linking; friends by
code (both send the code, SPEC-social revision 3); 1:1 and group DMs
(edits, reactions, files, read marks, typing); offline mail through seeds;
Spaces with channels, categories, roles, bans; calls and voice channels
with video, screen share and a soundboard; audio controls; end-to-end
encryption everywhere; connection privacy; profiles you can rice;
integrations (Settings → Integrations) in place of the built-in WhatsApp and
Discord clients, which 0.7.0 removed; Matrix; Windows installer and Linux
tarball with a self-updater; one seed, on the homelab, relay-only.

Built in Mesh-Node on 2026-12-08, not yet released: pins, polls, search in
a chat on this device, link previews, threads in Space channels.

Not there yet: LAN mode; anything an organisation needs to run Aflos for
its people; macOS; code signing; address records without a seed;
friend-held mail.

## Decisions

**2026-11-26:**

- **R1: small teams of 5 to 50.** An organisation over 50 self-hosts too,
  with paid setup.
- **R3: two apps, Personal and Business.** Business never has the Matrix
  client or third-party integrations of other chat services (their terms).
  0.7.0 already took WhatsApp and Discord out of both.
- **R4: no mobile before 1.0.** Kept on 2026-12-09: off-grid no longer
  needs phones (radio and Bluetooth are out of 1.0), iOS background P2P
  needs Apple's push service and so a server holding our push key, and a
  mobile UI is its own phase. Every pilot is asked whether no phone app is
  a dealbreaker; their answers decide when mobile comes. 1.0 must not
  assume every device is an always-on node, so a light client stays
  possible.
- **R5: admin powers are Business only.** Personal keeps today's promise:
  nobody can recover a lost password or read anyone's messages. In
  Business the organisation sets up its members' accounts (so it knows
  their passwords), and an organisation device can keep every member's
  backup key, for recovery and offboarding. Business's terms must say so
  plainly: whoever holds those passwords and keys can open those accounts.

**2026-12-09:**

- **R2: what's sold.** Aflos **never runs servers for anyone**, paid or
  free: no hosted seeds or relays, no VPS. So no running costs without
  revenue, no shutdown risk, no uptime promises, no data-processing
  agreements, no status page. Revenue is:
  - (b) a **commercial licence**, annual, by headcount band for the
    Business-only crates (R6);
  - (c) **paid setup and support**;
  - the **Aflos Box**: a pre-imaged mini PC we resell (not custom
    hardware) that runs the organisation's seed, relay and on-site
    archive, set up with one Docker command. Organisations can run the
    same image on a spare PC or a NAS instead.

  Dropped: (a) hosted seeds and (d) per-seat pricing. Personal stays as it
  is (the homelab seed plus n0's relays). It isn't the sales funnel
  for businesses either: sales come from direct outreach, so there's no
  extra Personal work until a pilot pays. The risk that a power cut
  takes the home seed down is accepted, and address records in the DHT and friend-held mail reduce
  what depends on it.
- **R6: open core.** Personal and Mesh-Node stay AGPL. The Business-only
  features (**LAN mode**, organisations, the archive, R5's accounts and
  key escrow) live in separate crates under a commercial licence, which the
  sole copyright holder can grant. Why not everything AGPL with revenue
  from setup, support and the box only: that sells one developer's time,
  which doesn't scale. The CLA must be in place before anyone else
  contributes. Because the Business build also links the AGPL crates, it
  must cover every crate that build links, not only the commercial ones.
  LAN mode is commercial from day one and never ships in the AGPL
  Personal build, because an AGPL release can't be taken back. The AGPL
  transport keeps only a generic hook for extra address lookups; the
  Business crate plugs mDNS and the LAN relay into it.
- **R7: chat and voice, not Outlook.** Aflos replaces Teams and Slack and
  sits next to whatever email and calendar the business already has.
  External email keeps them on Outlook regardless; an IMAP bridge would
  hold email credentials, show non-E2EE content and fail in LAN mode. In
  1.0, small: **scheduled events in a Space** (title, time, reminder,
  one-click join to a voice channel). No external invites, no calendar
  sync.
- **R8: internet optional on the office LAN; radio after 1.0, not
  promised.** LAN mode (chat, calls, files and Spaces over the office
  network with no internet, the organisation's box as seed and relay on
  the LAN) is Business only (R6), and it and store-and-forward between members' devices are in 1.0.
  Bluetooth and Wi-Fi Direct are dropped (desktop only, patchy on Windows
  and Linux). LoRa is a possible text-only integration after 1.0, ideally
  community-built, never marketed. Amateur radio is out for good: those
  bands forbid encryption. **mDNS discovery is Business only**, on by
  default there. Personal has no mDNS code at all.

## Phase 1: stable for the public (0.7.x)

What a stranger needs to install it, use it daily and not hit a wall.
In the minimum sellable version (below): code signing, Copy
diagnostics, the CLA, the edition switch, reconnects after sleep and
network changes, and the two-machine and call checks from "Before beta".
The rest waits until a pilot pays.

- [x] **Audio** (SPEC-audio). Left: PLAN-audio Checkpoint B by hand.
- [x] **Integrations** in place of built-in clients (0.7.0,
  SPEC-integrations). Ask a lawyer before listing any third-party chat
  integration.
- **Seed monitoring** (it's up, it's taking callers) with an alert to
  you. No second seed: there is no VPS (R2).
- **The "Before beta" checks** (CAPABILITY-MAP), by hand.
- **Packaging:** Windows code signing; PLAN-packaging Tasks 1 and 4 to 7;
  the AUR package `aflos-chat`; an AppImage or Flatpak.
- **A contributor licence agreement (CLA)**, so commercial licences stay
  possible while others contribute.
- **Crash and bug reports without telemetry:** a "Copy diagnostics"
  button.
- **Reliability passes:** reconnects after sleep and network changes,
  mail after long offline spells, big files, many Spaces.
- **A website and a privacy policy** that say plainly what's stored where.
- **Two editions from one codebase** (R3): a build switch for Personal and
  Business, with their own name, installer and update channel.
- **Release the 2026-12-08 work** (pins, polls, search, link previews,
  threads) with its app side.

## Minimum sellable version

What the first paying pilot gets, and nothing more: a **Business build**
(the edition switch) with LAN mode and the Aflos Box, code signing,
reconnects after sleep and network changes (office PCs sleep every
night), Copy diagnostics, the CLA, and setup as a service (the box
installed, people and Spaces set up by hand). Before the pilot, a gate:
the two-machine and call checks from "Before beta" pass. **The first pilot comes right after LAN mode and the box.**
Everything else waits for paying demand. Targets: accountants and
attorneys first, through direct outreach. Medical practices are not
first targets: their retention and consent rules clash with the design.
The pitch is a hypothesis the pilots test: POPIA and control ("client
data off staff phones, on a box you own") may be the lead, with LAN mode
during outages as the extra. When the internet is down, many firms can't
work anyway (eFiling, cloud accounting, email) or switch to WhatsApp on
mobile data. See [design/PLAN-1.0.md](design/PLAN-1.0.md).

## Phase 2: Aflos Business (0.8.0)

For teams of 5 to 50 (R1); Business only (R3, R5). LAN mode and the box
first; they have no code yet. The rest of this phase is built once a
pilot asks for it. Until then, setup does the organisation by hand.

- **LAN mode** (R6, R8), in a Business crate: mDNS discovery, chat,
  calls, files and Spaces over the office network with no internet. Where it sells in South Africa,
  it's on connectivity outages (cable theft, fibre vandalism, an ISP
  down), more than load shedding, which has largely stopped. Document
  that switches and access points need a UPS.
- **The Aflos Box**: the organisation's own seed, relay and archive in one
  Docker command, on a box we resell, a spare PC or a NAS. Aflos points at
  it from an invite. It is also the relay LAN mode needs, since n0's
  relays are unreachable with the internet down.
- **Store-and-forward on the LAN:** mail for an offline colleague waits on
  the box or on another member's device and is delivered when they're
  back (mailbox holders beyond seeds).
- **Organisations:** a set of Spaces and members under one owner and
  admins, with invite links (never listed or searchable) and offboarding
  (one action removes someone from every Space of the organisation).
- **Accounts the organisation sets up** (R5), with every member's backup
  key kept on an organisation device.
- **Admin controls:** message expiry per Space (retention), an owner's
  export of a Space's history, offboarding with the kept keys.
- **The on-site archive** on the box: an encrypted copy of the
  organisation's messages, opened only with two of its people approving.
  *Proposed 2026-12-09, to decide:* it also serves history to new members
  when nobody else is online.
- **Within-organisation directory**, opt-in.
- *Proposed 2026-12-09, to decide:* **Guests:** someone outside the
  organisation (a client, a supplier, a Personal user) joins one Space by
  invite. Neither side pays.
- **Scheduled events in a Space** (R7).
- **Granular roles and permissions** per channel.

## Phase 3: Personal without the seed (0.9.0)

After Business, and only once a pilot pays.

- **Address records in the DHT** (pkarr), so finding someone doesn't need
  a seed; seeds stay for mail.
- **Friend-held mail:** friends' devices hold each other's mail, opt-in
  (Phase 2's holders, between friends).
- **Space relays from members**, opt-in, so relayed voice in South Africa
  isn't routed through Europe.

## Phase 4: macOS (0.9.x)

- **macOS** (the Rust stack builds there; needs signing and notarisation).

## Phase 5: trust and scale (0.9.x)

- **An external security audit** of the cryptography and protocols, LAN
  mode, key escrow and the archive included, and a published threat model.
- **Scale tests at the sizes sold:** Spaces of a few hundred, voice
  channels of 25 or more, many devices per person.
- **Accessibility** (screen readers, keyboard-only).

## Phase 6: ready to sell (1.0)

- **Licence and pricing** (R2, R6): the commercial licence text and headcount
  bands, setup and support prices, the Aflos Box price, in rand first.
- **Legal:** terms for businesses (R5's plain statement included), the
  trademark registered. No data-processing agreement: Aflos processes
  nothing for anyone.
- **Support:** a channel and response times.
- **Sales material:** the website's business page, a one-page security
  overview, a comparison with Slack, Teams and WhatsApp that's honest
  about what Aflos can't do (no phone app yet, history from online
  members or the box).

## Later (after 1.0)

- **Android light companion** (R4): messages, notifications via
  UnifiedPush or the organisation's box, calls; no Spaces admin, no
  always-on node. iOS after it, once there's an answer for push that
  fits "never host".
- **.ics export** of Space events, for Outlook and Google Calendar. No
  email bridge.
- **LoRa as a text-only integration** (R8), ideally community-built.
- **Encrypted bundle files** (sneakernet): carry mail on a USB stick.
- Friend-of-friend lookup (SPEC-routing Q1).
- Drag and drop on Wayland (waits on winit 0.31 and iced, #11).

## What this file isn't

Not dates: each phase is several specs, and their sizes come out of the
plans. A business pilot can start on Phase 2's first release, before 1.0.
