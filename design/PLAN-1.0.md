# Implementation Plan: Aflos 0.7.0 → 1.0

Written 2026-12-09, revised twice the same day (R6 decided, pilots
first, a minimum sellable version; then LAN mode commercial, reconnects
and a pre-pilot gate in the minimum sellable version). The order comes from
[ROADMAP.md](../ROADMAP.md); the why comes from
[docs/ideas/aflos-1.0.md](../docs/ideas/aflos-1.0.md). The tasks, with
acceptance criteria, are in [TODO-1.0.md](TODO-1.0.md). As with every
module so far, each feature still gets its own `design/mesh/SPEC-*.md`
and `PLAN-*.md`. The tasks here say which spec, and where a spec decides
a privacy promise, it waits for your approval.

## Overview

1.0 means ready to sell to teams of 5 to 50, accountants and attorneys
first. Sales come from direct outreach, not from Personal. The pitch is a
hypothesis the pilots test: **POPIA and control** ("client data off staff
phones, on a box you own") may be the lead, with **LAN mode during
outages** as the extra. Aflos never hosts anything. Business-only
features are open core under a commercial licence (R6). Nothing past the
minimum sellable version is built until a paying pilot asks for it.

## Minimum sellable version

What the first paying pilot gets, and nothing more:

- **A Business build** (T2): LAN mode is commercial (R6), so the pilot
  runs Aflos Business, never Personal with a setting turned on.
- **Code signing** (T5), so installs and updates don't warn.
- **LAN mode and the Aflos Box** (T9 to T13): chat, calls, files and
  Spaces over the office network with the internet down, the box as seed
  and relay on the LAN. LAN mode lives in a Business crate.
- **Reconnects after sleep and network changes** (T7): office PCs sleep
  every night.
- **A pre-pilot gate** (T8a): the two-machine checks and the call checks
  from "Before beta" pass.
- **Copy diagnostics** (T3), for support without telemetry.
- **Setup as a service** (T41): the box installed, the organisation's
  people and Spaces set up by hand, LAN mode turned on, as paid setup.
- **The CLA** (T6), in place before anyone else contributes.

Everything else waits for paying demand.

## Architecture decisions

- **Open core (R6).** Personal and Mesh-Node stay AGPL. Business-only
  features (organisations, LAN admin, the archive, R5's accounts and key
  escrow) and **LAN mode** live in **separate crates under a commercial
  licence**, for example `mesh-business` in Mesh-Node and
  `aflos-business` here. LAN mode is commercial from day one: an AGPL
  release can't be taken back, so it never ships in the Personal build. The Business
  build links them in. AGPL crates never depend on them. *Note:* the
  Business binary also links the AGPL crates, and only a copyright holder
  can license those under other terms. So the CLA (T6) has to cover
  contributions to **every** crate the Business build links, not only the
  commercial ones. Until then, accept no outside contributions.
- **LAN mode uses iroh's own local discovery, from a Business crate.**
  Mesh-Node is on iroh 1.4.1 with `presets::Minimal` and no local
  discovery (`crates/mesh-transport/src/endpoint.rs`). The AGPL transport
  gets only a generic hook to add address lookups and relays when the
  endpoint is built. The Business crate supplies iroh's mDNS address
  lookup and the box's relay through it. A protocol of our own is the
  fallback only if the spike (T9) fails. **mDNS is Business only**, on by
  default there; Personal has no mDNS code at all (decided 2026-12-09).
- **The Aflos Box is the existing seed image plus a relay.** The image is
  `deploy/Dockerfile` and `compose.yaml` in Mesh-Node, with
  `iroh-relay` added and its address set in each member's config
  (`Relays::Custom`, already supported). It isn't a new product, just one
  more service in the compose file.
- **Store-and-forward reuses mailbox holders.** SPEC-mailbox already
  abstracts "holders" (v1: seeds only, decided Q4). The box is a seed, so
  it holds mail as it is. Member devices become holders through a
  revision of SPEC-mailbox, with the same quotas and expiry, not a new
  module. Phase 3's friend-held mail is that same code between friends.
- **Organisations are a layer over Spaces** in the commercial crates.
  They aren't a new kind of room: an organisation record names the owner,
  admins and its Spaces, and offboarding is "kick from each". Until a
  pilot asks for them, setup does all of this by hand.
- **Every transport is an untrusted pipe under Olm.** That includes LAN,
  the box and later LoRa. No crypto changes for LAN mode.
- **No assumption that every device is always on** (R4), so an Android
  light client stays possible: mail is held for anyone offline, by the box
  or a member.

## Dependency graph

```
T0 pilot conversations (you, now) ── decide what's sold and to whom
                                          │
T9 LAN spike → T10 SPEC-lan → T2 edition switch → T11 LAN discovery (Business crate) → T12 Box relay+seed → T13 "office network only"
                                          │
T3 diagnostics, T5 signing, T6 CLA, T7 reconnects, T41 setup runbook ─┤
                                          ▼
                              T8a pre-pilot gate (two machines, calls)
                                          ▼
                              ═► FIRST PILOT (after Checkpoint 2a)
                                          │
                 built only when a pilot asks for it:
                 ├→ T14 SPEC-mailbox rev → T15 box holds mail → T16 member holds mail ──► T30 friend-held mail
                 ├→ T17 SPEC-org → T18 organisations → T19 offboarding
                 │                                        └→ T20 org-set-up accounts → T21 key escrow
                 ├→ T23 retention, T24 export, T25 archive (needs T21)
                 └→ T26 events, T27 permissions, T28 directory
Phase 3 (Personal), Phase 4 macOS, Phase 5 audit/scale/a11y and Phase 6 follow paying demand.
```

## Task list

**T0, the pilot conversations, starts now:** you, no code. The key
question: *"When your internet is down, what do your people actually do,
and what does it cost you?"* Also: is no phone app a dealbreaker, and
what would they pay for setup, support and the box?

**When code work starts, T9 (the LAN spike) is the first task.** It
answers whether iroh 1.4.1 has a local/mDNS discovery option and how
encryption pre-keys are reached with no seed (the organisation's box on
the LAN?).

Marks: **MSV** = minimum sellable version. **Demand** = waits until a
paying pilot asks.

### Now
- [ ] T0: Pilot conversations (you, no code)

### Minimum sellable version
- [ ] T9: Spike: two nodes and a relay, WAN unplugged (first)
- [ ] T10: SPEC-lan and PLAN-lan
- [ ] T2: Personal / Business edition switch (LAN mode needs it)
- [ ] T11: Local discovery, in a Business crate
- [ ] T12: The Aflos Box: seed and relay on the LAN
- [ ] T13: "Office network only" in the app
- [ ] T3: Copy diagnostics
- [ ] T5: Windows code signing
- [ ] T6: Contributor licence agreement (every crate the Business build links)
- [ ] T7: Reconnect after sleep and network changes
- [ ] T41: Setup as a service: the runbook
- [ ] T8a: Pre-pilot gate: the two-machine and call checks from "Before beta"

### Checkpoint 2a: an office with the internet unplugged, T8a passed → FIRST PILOT

### Demand: Business features (0.8.0)
- [ ] T14: SPEC-mailbox revision: holders beyond seeds
- [ ] T15: The box holds mail on the LAN
- [ ] T16: A member's device holds mail, opt-in
- [ ] T17: SPEC-org and PLAN-org (your approval: R5 promises)
- [ ] T18: Organisations with invite links
- [ ] T19: Offboarding in one action
- [ ] T20: Accounts the organisation sets up
- [ ] T21: Backup keys kept on an organisation device
- [ ] T23: Message expiry per Space
- [ ] T24: Owner's export of a Space
- [ ] T25: The on-site archive (spec, then build)
- [ ] T26: Scheduled events in a Space
- [ ] T27: Per-channel permissions
- [ ] T28: Directory inside the organisation

### Demand: Personal (no extra Personal work until a pilot pays)
- [ ] T1: Release the 2026-12-08 engine work with its app side
- [ ] T4: Seed monitoring with an alert
- [ ] T8b: The rest of the "Before beta" checks, by hand
- [ ] T29: Address records in the DHT (pkarr)
- [ ] T30: Friend-held mail
- [ ] T31: Space relays from members

### Phase 4–5: macOS, trust and scale (0.9.x)
- [ ] T32: macOS build, signing, notarisation
- [ ] T33: External security audit and threat model
- [ ] T34: Scale tests at the sizes sold
- [ ] T35: Accessibility pass

### Phase 6: ready to sell (1.0)
- [ ] T36: Commercial licence text, headcount bands, rand prices
- [ ] T37: Business terms (R5 statement)
- [ ] T38: Support channel and response times
- [ ] T39: Business page, security one-pager, honest comparison
- [ ] T40: Trademark registered

### Checkpoint: 1.0

## Risks and mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| iroh can't connect, or Olm sessions can't start, without the internet (pre-keys and records live at seeds) | High: no LAN case | T9 spike first. The box is the LAN seed and serves the records. A protocol of our own is the fallback. |
| When the internet is down, many firms can't work anyway (SARS eFiling, cloud accounting, email) or switch to WhatsApp on mobile data | High: LAN mode may not sell on its own | T0's key question. POPIA and control may be the lead, with LAN mode as the extra. Let the pilots' answers set the pitch. |
| Pilots need a phone app | High | Ask in T0. Accountants and attorneys first (office-bound). Android light client is first in "Later" and the protocol already allows it. |
| Businesses don't pay | High | Open core (R6): Business features are licensed, not free. Price setup, support and the box in T0. |
| LAN mode leaks into an AGPL release and can't be taken back | High | LAN mode is in a Business crate from day one; the AGPL transport has only a generic hook; Personal builds are checked to contain no mDNS code (T11). |
| One developer | High | Build only the minimum sellable version before the first pilot (Checkpoint 2a and T8a). Organisation setup is done by hand as paid setup (T41). Organisations, offboarding, R5 accounts and key escrow (T17 to T21) are built once a pilot asks for them. No Personal work until a pilot pays. |
| Outside contributions to AGPL crates block the commercial Business build | Med | CLA (T6) covers every crate the Business build links. No outside PRs before it's in place. |
| Member devices holding mail get abused (storage, spam) | Med | Only members of the organisation or Space; the seed's quotas and expiry (T14). |
| Key escrow and the archive weaken the privacy story | Med | Business only (R5), stated plainly in terms (T37), 2-person open for the archive, audited (T33). |
| Office switches lose power in an outage | Low | Documented: UPS on switches, access points and the box. |

## Open questions

- Guests (free on both sides) and archive-served history: in 1.0?
  (Proposed in the roadmap, not decided.)
- Licence bands and rand prices; which mini PC; direct or through IT
  resellers (from T0).
- Does Business keep the integrations system, or only Aflos-signed ones?

Closed 2026-12-09: R6 is open core, LAN mode included. mDNS is Business
only, on by default there.
