# Implementation Plan: Aflos 0.7.0 → 1.0

Written 2026-12-09. The order comes from [ROADMAP.md](../ROADMAP.md); the
why comes from [docs/ideas/aflos-1.0.md](../docs/ideas/aflos-1.0.md). The
tasks, with acceptance criteria, are in [TODO-1.0.md](TODO-1.0.md). As with every
module so far, each feature still gets its own `design/mesh/SPEC-*.md`
and `PLAN-*.md`. The tasks here say which spec, and where a spec decides
a privacy promise, it waits for your approval.

## Overview

1.0 means ready to sell to teams of 5 to 50. What sells is an office
that keeps chatting and calling over its own LAN when the internet fails,
on the organisation's own box, with accounts and history the organisation
controls. Aflos never hosts anything. Personal stays free and is the
funnel.

## Architecture decisions

- **LAN mode uses iroh's own local discovery.** Mesh-Node is on iroh
  1.4.1 with `presets::Minimal` and no local discovery
  (`crates/mesh-transport/src/endpoint.rs`). Turning on iroh's mDNS address
  lookup is the smallest change. A protocol of our own is the fallback
  only if the spike (Task 9) fails.
- **The Aflos Box is the existing seed image plus a relay.** The image is
  `deploy/Dockerfile` and `compose.yaml` in Mesh-Node, with
  `iroh-relay` added and its address carried in organisation invites
  (`Relays::Custom`, already supported). It isn't a new product, just one
  more service in the compose file.
- **Store-and-forward reuses mailbox holders.** SPEC-mailbox already
  abstracts "holders" (v1: seeds only, decided Q4). The box is a seed, so
  it holds mail as it is. Member devices become holders through a
  revision of SPEC-mailbox, with the same quotas and expiry, not a new
  module. Phase 3's friend-held mail is that same code between friends.
- **Organisations are a layer over Spaces.** They aren't a new kind of
  room: an organisation record names the owner, admins and its Spaces, and
  offboarding is "kick from each".
- **Business is a Cargo feature of `crates/aflos`**, one codebase (R3),
  with its own name, installer and update channel in `installer/`.
- **Every transport is an untrusted pipe under Olm.** That includes LAN,
  the box and later LoRa. No crypto changes for LAN mode.
- **No assumption that every device is always on** (R4), so an Android
  light client stays possible: mail is held for anyone offline, by the box
  or a member.

## Dependency graph

```
Edition switch (T2) ─────────────────────────────┐
                                                 ▼
LAN spike (T9) → SPEC-lan (T10) → LAN discovery (T11) → Box relay+seed (T12) → offline indicator (T13)
                                                              │
                         SPEC-mailbox rev (T14) → box holds mail (T15) → member holds mail (T16) ──► Phase 3 friend-held mail (T30)
                                                              │
                         SPEC-org (T17) → organisations (T18) → offboarding (T19)
                                              │
                                              ├→ org-set-up accounts (T20) → key escrow (T21)   ═► FIRST PILOT
                                              ├→ retention (T23), export (T24), archive (T25)
                                              └→ events (T26), permissions (T27), directory (T28)
Phase 4 macOS, Phase 5 audit/scale/a11y and Phase 6 selling follow the Business release.
```

## Task list

**When work starts, T9 (the LAN spike) is the first task**, before any
other in this list. It answers whether iroh 1.4.1 has a local/mDNS
discovery option and how encryption pre-keys are reached with no seed
(the organisation's box on the LAN?). Phase 1 is finishing work and can
run beside Phase 2. In Phase 2 the spike decides everything after it.

**R6 (Business licensing, open in ROADMAP.md) must be decided before
Phase 2c** (T17 onward). It decides whether those features ship under
the AGPL or a commercial licence. The CLA (T6) is needed either way.

### Phase 1: stable for the public (0.7.x)
- [ ] T1: Release the 2026-12-08 engine work with its app side
- [ ] T2: Personal / Business edition switch
- [ ] T3: Copy diagnostics
- [ ] T4: Seed monitoring with an alert
- [ ] T5: Windows code signing
- [ ] T6: Contributor licence agreement
- [ ] T7: Reconnect after sleep and network changes
- [ ] T8: The "Before beta" checks, by hand

### Checkpoint 1: public beta
### Phase 2a: LAN mode (0.8.0)
- [ ] T9: Spike: two nodes and a relay, WAN unplugged
- [ ] T10: SPEC-lan and PLAN-lan
- [ ] T11: Local discovery in transport
- [ ] T12: The Aflos Box: seed and relay on the LAN
- [ ] T13: "Office network only" in the app

### Checkpoint 2a: an office with the internet unplugged
### Phase 2b: store-and-forward
- [ ] T14: SPEC-mailbox revision: holders beyond seeds
- [ ] T15: The box holds mail on the LAN
- [ ] T16: A member's device holds mail, opt-in

### Checkpoint 2b: offline colleague gets their mail
### Phase 2c: organisations
- [ ] T17: SPEC-org and PLAN-org (your approval: R5 promises)
- [ ] T18: Organisations with invite links
- [ ] T19: Offboarding in one action
- [ ] T20: Accounts the organisation sets up
- [ ] T21: Backup keys kept on an organisation device
- [ ] T22: Pilot conversations (you)

### Checkpoint 2c: FIRST PILOT
### Phase 2d: admin and team features
- [ ] T23: Message expiry per Space
- [ ] T24: Owner's export of a Space
- [ ] T25: The on-site archive (spec, then build)
- [ ] T26: Scheduled events in a Space
- [ ] T27: Per-channel permissions
- [ ] T28: Directory inside the organisation

### Checkpoint 2d: 0.8.0 released
### Phase 3: Personal without the seed (0.9.0)
- [ ] T29: Address records in the DHT (pkarr)
- [ ] T30: Friend-held mail
- [ ] T31: Space relays from members

### Phase 4–5: macOS, trust and scale (0.9.x)
- [ ] T32: macOS build, signing, notarisation
- [ ] T33: External security audit and threat model
- [ ] T34: Scale tests at the sizes sold
- [ ] T35: Accessibility pass

### Phase 6: ready to sell (1.0)
- [ ] T36: Licence text, headcount bands, rand prices
- [ ] T37: Business terms (R5 statement)
- [ ] T38: Support channel and response times
- [ ] T39: Business page, security one-pager, honest comparison
- [ ] T40: Trademark registered

### Checkpoint: 1.0

## Risks and mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| iroh can't connect, or Olm sessions can't start, without the internet (pre-keys and records live at seeds) | High: no sales case | T9 spike first. The box is the LAN seed and serves the records. A protocol of our own is the fallback. |
| Pilots need a phone app | High | Ask in T22. Office-bound firms first. Android light client is first in "Later" and the protocol already allows it. |
| Software is free (AGPL), so businesses don't pay | High | Decide R6 (open core would make the Business features paid). Charge for setup, support and the box, which firms value. Price it in T22, before building T23 to T28. |
| Member devices holding mail get abused (storage, spam) | Med | Only members of the organisation or Space; the seed's quotas and expiry (T14). |
| mDNS broadcasts presence on the LAN | Med | Business on by default. Personal off, or passive, as SPEC-lan decides. |
| Key escrow and the archive weaken the privacy story | Med | Business only (R5), stated plainly in terms (T37), 2-person open for the archive, audited (T33). |
| One developer, many specs | Med | First pilot (Checkpoint 2c) needs only T2 and T9 to T21; the rest can follow the pilot. |
| Office switches lose power in an outage | Low | Documented: UPS on switches, access points and the box. |

## Open questions

- R6: open core (A) or everything AGPL (B) for the Business edition.
  Needed before T17.
- Guests (free on both sides) and archive-served history: in 1.0?
  (Proposed in the roadmap, not decided.)
- Licence bands and rand prices; which mini PC; direct or through IT
  resellers.
- Does Business keep the integrations system, or only Aflos-signed ones?
- Is mDNS on in Personal (friends on the same Wi-Fi), off, or passive?
