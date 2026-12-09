# Aflos 0.7.0 → 1.0: tasks

See [PLAN-1.0.md](PLAN-1.0.md) for why and in what order. "Node" means the
Mesh-Node repo, "Voice" this one. Unless a task says otherwise:

- **Tests:** `cargo test --workspace` in Node; `cargo test -p aflos` in Voice.
- **Build:** `cargo check --workspace` clean in both.
- **Docs:** README, CHANGELOG and the spec's status updated as the feature
  lands.

Marks: **[MSV]** is the minimum sellable version (PLAN-1.0.md); **[Demand]**
waits until a paying pilot asks for it.

Each feature task produces or follows its `design/mesh/SPEC-*` and
`PLAN-*`, which break it down further if it turns out bigger than
described here.

---

## Now

### T0: Pilot conversations, now (you, no code)
**Description:** 5 to 10 firms, accountants and attorneys first (not
medical practices: their retention and consent rules clash with the
design). The key question: **"When your internet is down, what do your
people actually do, and what does it cost you?"** Also: is no phone app a
dealbreaker, and what would they pay for setup, support and the box? Test
the pitch as a hypothesis: POPIA and control ("client data off staff
phones, on a box you own") as the lead, LAN mode during outages as the
extra.
**Acceptance criteria:**
- [ ] Answers written down in `docs/ideas/pilots.md`, with what each firm does today when the internet is down (eFiling, cloud accounting, WhatsApp on mobile data).
- [ ] ROADMAP R2 and R4 and the pitch revisited from the answers.
**Dependencies:** None (start now). **Scope:** human

---

## Phase 1: stable for the public (0.7.x)

In the minimum sellable version: T2, T3, T5, T6, T7 and T8a (the
pre-pilot gate). The rest is Personal work and waits until a pilot pays.

### T1: Release the 2026-12-08 engine work with its app side  [Demand]
**Description:** Pins, polls, search, link previews and threads were
merged in Node on 2026-12-08. Check that each has its screens in Voice,
finish what's missing and release as 0.7.x.
**Acceptance criteria:**
- [ ] Each of the five works from the app between two copies (`AFLOS_DATA`).
- [ ] CHANGELOG lists them; release bundles the matching Node.
**Verification:** tests pass; a by-hand look at each feature on Linux and Windows.
**Dependencies:** None. **Files:** `crates/aflos/src/mesh_dm.rs`, `mesh_spaces.rs`, `CHANGELOG.md`. **Scope:** M

### T2: Personal / Business edition switch  [MSV]
**Description:** LAN mode is commercial (R6) and lives in a Business
crate from day one, so the pilot runs a Business build, never Personal
with a setting turned on. A `business` Cargo feature in `crates/aflos` links the commercial crates and sets the
name, icon, data folder, update channel and installer, and leaves out
Matrix and third-party integrations (R3).
**Acceptance criteria:**
- [ ] `cargo build -p aflos --features business` builds "Aflos Business" with its own data folder.
- [ ] The Business build has no Matrix screen and no unsigned integrations.
- [ ] The Personal build links no commercial crate (a test or `cargo tree` check in CI).
- [ ] `installer\build.ps1 -Edition Business` makes its own setup exe, updating from its own channel.
**Verification:** both builds install side by side on Windows without touching each other's data.
**Dependencies:** T10 (what LAN mode needs from it). **Files:** `crates/aflos/Cargo.toml`, `main.rs`, `update.rs`, `installer/build.ps1`, `installer/*.iss`. **Scope:** M

### T3: Copy diagnostics  [MSV]
**Description:** A button in Settings copies version, OS, edition and the
last log lines, with no message content and no IDs.
**Acceptance criteria:**
- [ ] The copied text has no message bodies, keys or full IDs (a test greps for them).
**Verification:** tests pass; paste into a report by hand.
**Dependencies:** None. **Files:** `crates/aflos/src/ui.rs`, a new small module. **Scope:** S

### T4: Seed monitoring with an alert  [Demand]
**Description:** The home seed reports that it's up and taking callers;
you get an alert if it isn't. No second seed (R2).
**Acceptance criteria:**
- [ ] An alert reaches you within 15 minutes of the seed stopping or taking no callers for an hour.
**Verification:** stop the container and see the alert.
**Dependencies:** None. **Files:** Node `deploy/compose.yaml`, `deploy/SERVER.md`. **Scope:** S

### T5: Windows code signing  [MSV]
**Description:** Release CI signs the setup exe and binaries so
SmartScreen doesn't warn on every install and update.
**Acceptance criteria:**
- [ ] Release artifacts carry a valid signature; the updater still verifies `SHA256SUMS`.
**Verification:** install on a clean Windows Sandbox: no SmartScreen block.
**Dependencies:** a certificate (you). **Files:** `.github/workflows/*`, `installer/build.ps1`. **Scope:** S

### T6: Contributor licence agreement  [MSV]
**Description:** A CLA so the open-core Business build (R6) stays
legal. It must cover every crate the Business build links, AGPL ones
included, since only a copyright holder can license those under other
terms. No outside contributions are accepted before it's in place.
**Acceptance criteria:**
- [ ] CONTRIBUTING.md in both repos names the CLA; PRs are checked for it.
**Verification:** a test PR from another account is asked to sign.
**Dependencies:** wording checked by a lawyer. **Files:** `CONTRIBUTING.md`, `.github/`. **Scope:** XS

### T7: Reconnect after sleep and network changes  [MSV]
**Description:** Office PCs sleep every night. After sleep, a Wi-Fi change or a cable pulled and back,
friends, Spaces and mail come back without restarting.
**Acceptance criteria:**
- [ ] Messages flow again within 30 s of the network returning, both directions.
- [ ] A call survives a network switch or ends with a clear message.
- [ ] On the office LAN with the internet down, a PC woken from sleep finds the others and the box again (with T11 and T12).
**Verification:** a test in Node that drops and restores the endpoint's network; by hand with a laptop sleeping.
**Dependencies:** None. **Files:** Node `crates/mesh-transport/src/endpoint.rs`, `crates/mesh-node/src/routing.rs`. **Scope:** M

### T8a: Pre-pilot gate: two-machine and call checks  [MSV]
**Description:** From CAPABILITY-MAP's "Before beta" list, the checks
that need two machines and the call checks, on the build the pilot gets:
item 2 (linking the Windows PC from the Linux box), item 3 (identity
across the machines), item 4 (transport between two networks), item 6
(the module gates on two machines, different networks), item 9 (calls at home,
across two networks, and a group voice channel) and PLAN-audio
Checkpoint B (echo, quiet mics, per-person volume).
**Acceptance criteria:**
- [ ] Each of those items ticked in its plan, or a bug filed and fixed before the pilot.
**Dependencies:** T2, T7. **Scope:** human

### T8b: The rest of the "Before beta" checks  [Demand]
**Description:** CAPABILITY-MAP items 1, 5, 7 and 8 (the solo looks at the chat
and Spaces screens, routing in two windows, mail through the home seed
from two copies on one PC).
**Acceptance criteria:**
- [ ] Every item ticked in its plan, or a bug filed for it.
**Dependencies:** T1. **Scope:** human

## Checkpoint 1: public beta [Demand]
- [ ] T1 to T8b done; tests pass; builds clean.
- [ ] A stranger installs Personal on a clean Windows PC and chats with you.

---

## Phase 2a: LAN mode (0.8.0)

### T9: Spike: two nodes and a relay, WAN unplugged  ⚠ FIRST CODE TASK when work starts  [MSV]
**Description:** Throwaway branch in Node, never merged or released (LAN mode is
commercial, and an AGPL release can't be taken back). Turn on iroh's local-network
address lookup, point relays at a relay on the LAN, unplug the WAN. Find
out what breaks: discovery, Olm pre-keys at seeds, addresses, calls.
Not started (2026-12-09: planning only). Questions to answer first, by
reading before building:
- Does iroh 1.4.1 have a local-network / mDNS discovery option we can
  turn on (a Cargo feature or an address-lookup service), given Node
  builds with `default-features = false` and `presets::Minimal` in
  `crates/mesh-transport/src/endpoint.rs`? If not, what's the smallest
  replacement?
- How are encryption pre-keys (Olm one-time keys, `mesh-e2ee` bundles)
  reached today: from the peer directly, or from a seed? With no seed
  reachable, can the organisation's box on the LAN serve them, or can two
  devices that have never met open a session directly?
- Which other steps need a seed or the internet: friend codes, address
  records, mail records, device linking?

**Acceptance criteria:**
- [ ] Both questions above answered in writing, with the code paths.
- [ ] Two devices find each other in under 5 s with no internet.
- [ ] A new Olm session, a message, a file and a call work between them.
- [ ] A written list of everything that still needed the internet.
**Verification:** a by-hand run on a switch with no uplink; notes in `design/mesh/SPIKE-lan.md`.
**Dependencies:** None. **Files:** Node `Cargo.toml` (iroh feature), `crates/mesh-transport/src/endpoint.rs`. **Scope:** S

### T10: SPEC-lan and PLAN-lan  [MSV]
**Description:** From the spike's findings: what LAN mode does, how the
box is found, what the user sees, and the generic hook the AGPL transport gets.
Decided: LAN mode and mDNS are Business only (R6), on by default there.
**Acceptance criteria:**
- [ ] Spec approved by you; plan tasks no larger than M.
**Dependencies:** T9. **Files:** `design/mesh/SPEC-lan.md`, `PLAN-lan.md`. **Scope:** S

### T11: Local discovery, in a Business crate  [MSV]
**Description:** The spike's change done properly. The AGPL transport
gets a generic hook to add address lookups and relays; the commercial
crate (`mesh-business`) plugs iroh's mDNS lookup into it. On by default
in Business, with a setting to turn it off. Personal has no mDNS code.
**Acceptance criteria:**
- [ ] Two Business nodes in one test, with relays disabled, connect through local discovery.
- [ ] The Personal build contains no mDNS code and sends no mDNS packets (`cargo tree` and Wireshark).
- [ ] The setting turns it off in Business.
**Verification:** Node tests pass; check with Wireshark.
**Dependencies:** T2, T10. **Files:** Node `crates/mesh-transport/src/endpoint.rs` (the hook), a new `crates/mesh-business/`, `crates/mesh-node/src/helper.rs`; Voice settings (Business only). **Scope:** M

### T12: The Aflos Box: seed and relay on the LAN  [MSV]
**Description:** `docker compose up` on a box, spare PC or NAS starts
the seed and an iroh relay. Organisation members' Aflos Business uses that relay
and seed first. It works with no internet. The image is the existing
seed plus iroh-relay; the LAN settings that point clients at it are in
the Business crate.
**Acceptance criteria:**
- [ ] One command on a clean Linux machine brings both up; `SERVER.md` says how.
- [ ] A device given the box's address resolves records and holds a relayed connection through it with the WAN unplugged.
**Verification:** by hand on a mini PC on a switch with no uplink.
**Dependencies:** T11. **Files:** Node `deploy/compose.yaml`, `deploy/Dockerfile`, `deploy/SERVER.md`, `crates/mesh-node/src/seed.rs`. **Scope:** M

### T13: "Office network only" in the app  [MSV]
**Description:** When the internet is gone but the LAN works, the app says
so plainly, and shows what still works. Business build only.
**Acceptance criteria:**
- [ ] The status shows "Office network only" within 10 s of losing the internet, and clears when it returns.
- [ ] Sending to someone not on the LAN shows "waiting", not an error.
**Verification:** tests on the state change; by hand with the WAN unplugged.
**Dependencies:** T11. **Files:** `crates/aflos/src/mesh_ui.rs` behind the `business` feature, a new `crates/aflos-business/`, the helper protocol. **Scope:** S

### T41: Setup as a service: the runbook  [MSV]
**Description:** What paid setup does at a firm, written down so it's
repeatable: install the box image, install Aflos Business on each PC (the box
as relay and seed), create the people and Spaces by hand, check
with the WAN unplugged, hand over.
**Acceptance criteria:**
- [ ] `design/SETUP-runbook.md` takes a fresh office from nothing to Checkpoint 2a's test in one visit.
- [ ] A checklist the firm signs at handover (what's on the box, who holds what).
**Verification:** a dry run on your own switch and PCs.
**Dependencies:** T12. **Scope:** S

## Checkpoint 2a: an office with the internet unplugged
- [ ] Three PCs and the box on a switch, WAN unplugged: DMs, a Space, a file and a voice channel call all work.
- [ ] Plug the WAN back in: everything carries on with no restart.
- [ ] Review with you.
- [ ] **FIRST PILOT** once T3, T5, T6, T7, T41 and the T8a gate are done too: one accounting or law firm on Aflos Business with LAN mode and a box, set up by hand (T41), for two weeks with one outage included (real or the WAN pulled).

---

## Phase 2b: store-and-forward

### T14: SPEC-mailbox revision: holders beyond seeds  [Demand]
**Description:** Let the box and members' devices be holders, with who may
hold for whom, quotas, expiry and what a holder can see.
**Acceptance criteria:**
- [ ] Revision approved by you, with abuse limits stated in numbers.
**Dependencies:** a paying pilot asks for it. **Files:** `design/mesh/SPEC-mailbox.md`, `PLAN-mailbox.md`. **Scope:** S

### T15: The box holds mail on the LAN  [Demand]
**Description:** Mail to an offline colleague goes to the box over the LAN
and is delivered when they come back, internet or not.
**Acceptance criteria:**
- [ ] A sends B (offline) a line with no internet; B comes online and gets it within 5 s; A's "sending" clears.
**Verification:** a Node test with a local seed and no relays; by hand on the office setup.
**Dependencies:** T12, T14. **Files:** Node `crates/mesh-node/src/mail.rs`, `mailrec.rs`, `mailstore.rs`. **Scope:** M

### T16: A member's device holds mail, opt-in  [Demand]
**Description:** With no box, a member's always-on PC can hold the
organisation's or Space's mail, within quotas.
**Acceptance criteria:**
- [ ] Same as T15 with a member's device as holder and no seed.
- [ ] Over-quota and expired mail are refused and dropped, as the spec says.
**Verification:** Node tests for delivery, quota and expiry.
**Dependencies:** T15. **Files:** Node `crates/mesh-node/src/mail.rs`, `mailstore.rs`, `crates/mesh-identity/src/mailrec.rs`. **Scope:** M

## Checkpoint 2b: an offline colleague gets their mail
- [ ] T15 and T16 by hand on the office setup; tests pass.

---

## Phase 2c: organisations

Built once a pilot asks for them. Until then, setup (T41) does the
organisation's people and Spaces by hand. These live in the commercial
crates (R6).

### T17: SPEC-org and PLAN-org  ⚠ your approval  [Demand]
**Description:** Organisations, invite links, offboarding, accounts the
organisation sets up and kept backup keys: the R5 promises, in writing.
**Acceptance criteria:**
- [ ] Spec approved, saying exactly who can open what.
**Dependencies:** T2; a paying pilot asks for it. **Files:** `design/mesh/SPEC-org.md`, `PLAN-org.md`. **Scope:** S

### T18: Organisations with invite links  [Demand]
**Description:** An owner creates an organisation, adds Spaces to it and
invites people with a link (never listed or searchable).
**Acceptance criteria:**
- [ ] A new member joins from a link and gets every organisation Space they're invited to.
- [ ] Links expire and can be revoked.
**Verification:** Node tests; by hand in the Business build.
**Dependencies:** T17. **Files:** Node `crates/mesh-dm/src/space.rs`, a new `org.rs`, `crates/mesh-node/src/spaces.rs`; Voice `mesh_spaces.rs`. **Scope:** M

### T19: Offboarding in one action  [Demand]
**Description:** Removing a member takes them out of every organisation
Space and rotates the Space keys.
**Acceptance criteria:**
- [ ] After removal, the member gets nothing new in any organisation Space (test).
**Dependencies:** T18. **Files:** Node `crates/mesh-node/src/spaces.rs`, `org.rs`; Voice admin screen. **Scope:** S

### T20: Accounts the organisation sets up  [Demand]
**Description:** An admin creates a member's identity and password on the
admin device and hands it to the member's PC (link flow).
**Acceptance criteria:**
- [ ] The member's PC unlocks with the admin-set password; the admin device kept no unlocked copy beyond what SPEC-org allows.
**Dependencies:** T18. **Files:** Node `crates/mesh-identity/src/account.rs`, `link.rs`; Voice onboarding. **Scope:** M

### T21: Backup keys kept on an organisation device  [Demand]
**Description:** The organisation device keeps each member's backup key,
for a lost password or a departed member (R5).
**Acceptance criteria:**
- [ ] A member who forgot their password is restored by an admin on a new PC with their history.
- [ ] Personal builds have no code path to this (test).
**Dependencies:** T20. **Files:** Node `crates/mesh-identity/src/keystore.rs`, `org.rs`; Voice admin screen. **Scope:** M

## Checkpoint 2c: organisations
- [ ] A pilot's admin onboards and offboards a member without our help.

---

## Phase 2d: admin and team features (to 0.8.0)

### T23: Message expiry per Space  [Demand]
**Acceptance criteria:** [ ] An admin sets 30/90/365 days; older messages are gone from every member's device and the box (test). **Dependencies:** T18. **Files:** Node `crates/mesh-dm/src/space_store.rs`, `history.rs`. **Scope:** M

### T24: Owner's export of a Space  [Demand]
**Acceptance criteria:** [ ] The owner exports a Space's history as readable files (HTML and JSON) with attachments; an export test round-trips it. **Dependencies:** T18. **Files:** Node `crates/mesh-dm/src/history.rs`; Voice Space settings. **Scope:** S

### T25: The on-site archive  [Demand]
**Description:** SPEC-archive first (your approval), then build: the box
keeps an encrypted copy, opened only with two of the organisation's
people approving.
**Acceptance criteria:** [ ] One approver can't open it; two can (test). [ ] The box alone can't read it (test). **Dependencies:** T12, T21. **Scope:** L, so split it in PLAN-archive

### T26: Scheduled events in a Space (R7)  [Demand]
**Acceptance criteria:** [ ] Title, time, reminder and a join button that enters the voice channel; the reminder fires on every member's device. No invites or sync. **Dependencies:** None. **Files:** Node `crates/mesh-dm/src/space.rs`, `event.rs`; Voice `mesh_spaces.rs`. **Scope:** M

### T27: Per-channel permissions  [Demand]
**Acceptance criteria:** [ ] A role can be given or denied read, post and speak per channel; enforced by every member's node (test). **Dependencies:** None. **Files:** Node `crates/mesh-dm/src/space.rs`, `space_store.rs`. **Scope:** M

### T28: Directory inside the organisation  [Demand]
**Acceptance criteria:** [ ] Members who opt in are listed to other members of the same organisation only (test). **Dependencies:** T18. **Scope:** S

## Checkpoint 2d: 0.8.0 released
- [ ] All Phase 2 checks by hand on the office setup; tests pass; CHANGELOG and README updated.

---

## Phase 3: Personal without the seed (0.9.0) [Demand]

After Business. Personal isn't the sales funnel (sales come from direct
outreach), so no extra Personal work until a pilot pays.

- [ ] **T29: Address records in the DHT (pkarr).** Finding a friend works with the seed stopped (test). Spec first.
- [ ] **T30: Friend-held mail.** T16's holders between friends, opt-in: mail arrives with the seed stopped (test). Dep: T16.
- [ ] **T31: Space relays from members**, opt-in: a relayed SA voice call goes through a member in SA, not Europe (measure ms). Spec first.

## Phase 4 and 5 (0.9.x)

- [ ] **T32: macOS** build, signing, notarisation; the installer and updater work on a clean Mac.
- [ ] **T33: External security audit** (crypto, LAN, escrow, archive) and a published threat model; findings fixed or recorded.
- [ ] **T34: Scale tests:** a Space of 300, a voice channel of 25, 5 devices per person, with numbers recorded.
- [ ] **T35: Accessibility:** keyboard-only through every screen; screen reader labels where iced allows.

## Phase 6: ready to sell (1.0)

- [ ] **T36:** Commercial licence text, headcount bands and rand prices for licence, setup, support and box (from T0).
- [ ] **T37:** Business terms with R5's plain statement; lawyer-checked.
- [ ] **T38:** Support channel and response times.
- [ ] **T39:** Business page, one-page security overview, honest comparison with Teams, Slack and WhatsApp.
- [ ] **T40:** Trademark registered.

## Checkpoint: 1.0
- [ ] Every task above done or moved to "Later" with your OK.
- [ ] Two paying pilot organisations.
