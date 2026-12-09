# Aflos 0.7.0 → 1.0: tasks

See [PLAN-1.0.md](PLAN-1.0.md) for why and in what order. "Node" means the
Mesh-Node repo, "Voice" this one. Unless a task says otherwise:

- **Tests:** `cargo test --workspace` in Node; `cargo test -p aflos` in Voice.
- **Build:** `cargo check --workspace` clean in both.
- **Docs:** README, CHANGELOG and the spec's status updated as the feature
  lands.

Each feature task produces or follows its `design/mesh/SPEC-*` and
`PLAN-*`, which break it down further if it turns out bigger than
described here.

---

## Phase 1: stable for the public (0.7.x)

### T1: Release the 2026-12-08 engine work with its app side
**Description:** Pins, polls, search, link previews and threads were
merged in Node on 2026-12-08. Check that each has its screens in Voice,
finish what's missing and release as 0.7.x.
**Acceptance criteria:**
- [ ] Each of the five works from the app between two copies (`AFLOS_DATA`).
- [ ] CHANGELOG lists them; release bundles the matching Node.
**Verification:** tests pass; a by-hand look at each feature on Linux and Windows.
**Dependencies:** None. **Files:** `crates/aflos/src/mesh_dm.rs`, `mesh_spaces.rs`, `CHANGELOG.md`. **Scope:** M

### T2: Personal / Business edition switch
**Description:** A `business` Cargo feature in `crates/aflos` sets the
name, icon, data folder, update channel and installer, and leaves out
Matrix and third-party integrations (R3).
**Acceptance criteria:**
- [ ] `cargo build -p aflos --features business` builds "Aflos Business" with its own data folder.
- [ ] The Business build has no Matrix screen and no unsigned integrations.
- [ ] `installer\build.ps1 -Edition Business` makes its own setup exe, updating from its own channel.
**Verification:** both builds install side by side on Windows without touching each other's data.
**Dependencies:** None. **Files:** `crates/aflos/Cargo.toml`, `main.rs`, `update.rs`, `installer/build.ps1`, `installer/*.iss`. **Scope:** M

### T3: Copy diagnostics
**Description:** A button in Settings copies version, OS, edition and the
last log lines, with no message content and no IDs.
**Acceptance criteria:**
- [ ] The copied text has no message bodies, keys or full IDs (a test greps for them).
**Verification:** tests pass; paste into a report by hand.
**Dependencies:** None. **Files:** `crates/aflos/src/ui.rs`, a new small module. **Scope:** S

### T4: Seed monitoring with an alert
**Description:** The home seed reports that it's up and taking callers;
you get an alert if it isn't. No second seed (R2).
**Acceptance criteria:**
- [ ] An alert reaches you within 15 minutes of the seed stopping or taking no callers for an hour.
**Verification:** stop the container and see the alert.
**Dependencies:** None. **Files:** Node `deploy/compose.yaml`, `deploy/SERVER.md`. **Scope:** S

### T5: Windows code signing
**Description:** Release CI signs the setup exe and binaries so
SmartScreen doesn't warn on every install and update.
**Acceptance criteria:**
- [ ] Release artifacts carry a valid signature; the updater still verifies `SHA256SUMS`.
**Verification:** install on a clean Windows Sandbox: no SmartScreen block.
**Dependencies:** a certificate (you). **Files:** `.github/workflows/*`, `installer/build.ps1`. **Scope:** S

### T6: Contributor licence agreement
**Description:** A CLA so commercial licences (R2) stay possible.
**Acceptance criteria:**
- [ ] CONTRIBUTING.md in both repos names the CLA; PRs are checked for it.
**Verification:** a test PR from another account is asked to sign.
**Dependencies:** wording checked by a lawyer. **Files:** `CONTRIBUTING.md`, `.github/`. **Scope:** XS

### T7: Reconnect after sleep and network changes
**Description:** After sleep, a Wi-Fi change or a cable pulled and back,
friends, Spaces and mail come back without restarting.
**Acceptance criteria:**
- [ ] Messages flow again within 30 s of the network returning, both directions.
- [ ] A call survives a network switch or ends with a clear message.
**Verification:** a test in Node that drops and restores the endpoint's network; by hand with a laptop sleeping.
**Dependencies:** None. **Files:** Node `crates/mesh-transport/src/endpoint.rs`, `crates/mesh-node/src/routing.rs`. **Scope:** M

### T8: The "Before beta" checks, by hand
**Description:** CAPABILITY-MAP's list, in one or two sittings.
**Acceptance criteria:**
- [ ] Every item ticked in its plan, or a bug filed for it.
**Dependencies:** T1. **Scope:** human

## Checkpoint 1: public beta
- [ ] T1 to T8 done; tests pass; builds clean.
- [ ] A stranger installs Personal on a clean Windows PC and chats with you.

---

## Phase 2a: LAN mode (0.8.0)

### T9: Spike: two nodes and a relay, WAN unplugged  ⚠ FIRST TASK when work starts
**Description:** Throwaway branch in Node. Turn on iroh's local-network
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

### T10: SPEC-lan and PLAN-lan
**Description:** From the spike's findings: what LAN mode does, how the
box is found, mDNS in Personal (on, off or passive), what the user sees.
**Acceptance criteria:**
- [ ] Spec approved by you; plan tasks no larger than M.
**Dependencies:** T9. **Files:** `design/mesh/SPEC-lan.md`, `PLAN-lan.md`. **Scope:** S

### T11: Local discovery in transport
**Description:** The spike's change done properly: local discovery on in
Business, per SPEC-lan in Personal, a setting to turn it off.
**Acceptance criteria:**
- [ ] Two nodes in one test, with relays disabled, connect through local discovery.
- [ ] The setting turns it off, and then no mDNS packets are sent.
**Verification:** Node tests pass; check with Wireshark.
**Dependencies:** T10. **Files:** Node `crates/mesh-transport/src/endpoint.rs`, `lib.rs`, `crates/mesh-node/src/helper.rs`; Voice settings. **Scope:** M

### T12: The Aflos Box: seed and relay on the LAN
**Description:** `docker compose up` on a box, spare PC or NAS starts
the seed and an iroh relay. Organisation members' Aflos uses that relay
and seed first. It works with no internet.
**Acceptance criteria:**
- [ ] One command on a clean Linux machine brings both up; `SERVER.md` says how.
- [ ] A device given the box's address resolves records and holds a relayed connection through it with the WAN unplugged.
**Verification:** by hand on a mini PC on a switch with no uplink.
**Dependencies:** T11. **Files:** Node `deploy/compose.yaml`, `deploy/Dockerfile`, `deploy/SERVER.md`, `crates/mesh-node/src/seed.rs`. **Scope:** M

### T13: "Office network only" in the app
**Description:** When the internet is gone but the LAN works, the app says
so plainly, and shows what still works.
**Acceptance criteria:**
- [ ] The status shows "Office network only" within 10 s of losing the internet, and clears when it returns.
- [ ] Sending to someone not on the LAN shows "waiting", not an error.
**Verification:** tests on the state change; by hand with the WAN unplugged.
**Dependencies:** T11. **Files:** `crates/aflos/src/mesh_ui.rs`, `crates/aflos-discord` helper protocol. **Scope:** S

## Checkpoint 2a: an office with the internet unplugged
- [ ] Three PCs and the box on a switch, WAN unplugged: DMs, a Space, a file and a voice channel call all work.
- [ ] Plug the WAN back in: everything carries on with no restart.
- [ ] Review with you before Phase 2b.

---

## Phase 2b: store-and-forward

### T14: SPEC-mailbox revision: holders beyond seeds
**Description:** Let the box and members' devices be holders, with who may
hold for whom, quotas, expiry and what a holder can see.
**Acceptance criteria:**
- [ ] Revision approved by you, with abuse limits stated in numbers.
**Dependencies:** Checkpoint 2a. **Files:** `design/mesh/SPEC-mailbox.md`, `PLAN-mailbox.md`. **Scope:** S

### T15: The box holds mail on the LAN
**Description:** Mail to an offline colleague goes to the box over the LAN
and is delivered when they come back, internet or not.
**Acceptance criteria:**
- [ ] A sends B (offline) a line with no internet; B comes online and gets it within 5 s; A's "sending" clears.
**Verification:** a Node test with a local seed and no relays; by hand on the office setup.
**Dependencies:** T12, T14. **Files:** Node `crates/mesh-node/src/mail.rs`, `mailrec.rs`, `mailstore.rs`. **Scope:** M

### T16: A member's device holds mail, opt-in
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

## Phase 2c: organisations (the first pilot)

### T17: SPEC-org and PLAN-org  ⚠ your approval
**Description:** Organisations, invite links, offboarding, accounts the
organisation sets up and kept backup keys: the R5 promises, in writing.
**Acceptance criteria:**
- [ ] Spec approved, saying exactly who can open what.
**Dependencies:** T2; R6 decided (licensing). **Files:** `design/mesh/SPEC-org.md`, `PLAN-org.md`. **Scope:** S

### T18: Organisations with invite links
**Description:** An owner creates an organisation, adds Spaces to it and
invites people with a link (never listed or searchable).
**Acceptance criteria:**
- [ ] A new member joins from a link and gets every organisation Space they're invited to.
- [ ] Links expire and can be revoked.
**Verification:** Node tests; by hand in the Business build.
**Dependencies:** T17. **Files:** Node `crates/mesh-dm/src/space.rs`, a new `org.rs`, `crates/mesh-node/src/spaces.rs`; Voice `mesh_spaces.rs`. **Scope:** M

### T19: Offboarding in one action
**Description:** Removing a member takes them out of every organisation
Space and rotates the Space keys.
**Acceptance criteria:**
- [ ] After removal, the member gets nothing new in any organisation Space (test).
**Dependencies:** T18. **Files:** Node `crates/mesh-node/src/spaces.rs`, `org.rs`; Voice admin screen. **Scope:** S

### T20: Accounts the organisation sets up
**Description:** An admin creates a member's identity and password on the
admin device and hands it to the member's PC (link flow).
**Acceptance criteria:**
- [ ] The member's PC unlocks with the admin-set password; the admin device kept no unlocked copy beyond what SPEC-org allows.
**Dependencies:** T18. **Files:** Node `crates/mesh-identity/src/account.rs`, `link.rs`; Voice onboarding. **Scope:** M

### T21: Backup keys kept on an organisation device
**Description:** The organisation device keeps each member's backup key,
for a lost password or a departed member (R5).
**Acceptance criteria:**
- [ ] A member who forgot their password is restored by an admin on a new PC with their history.
- [ ] Personal builds have no code path to this (test).
**Dependencies:** T20. **Files:** Node `crates/mesh-identity/src/keystore.rs`, `org.rs`; Voice admin screen. **Scope:** M

### T22: Pilot conversations (you)
**Description:** 5 to 10 office-bound firms: hours lost to outages last
year, whether no phone app is a dealbreaker, would they pay for setup,
support and a box, and at what price.
**Acceptance criteria:**
- [ ] Answers written down in `docs/ideas/pilots.md`; ROADMAP R4 and R2 revisited.
**Dependencies:** None (start now). **Scope:** human

## Checkpoint 2c: first pilot
- [ ] One real office runs the Business build and a box for two weeks, one outage included (real or the WAN pulled).
- [ ] T22's answers reviewed: do T23 to T28 still come next, or mobile?

---

## Phase 2d: admin and team features (to 0.8.0)

### T23: Message expiry per Space
**Acceptance criteria:** [ ] An admin sets 30/90/365 days; older messages are gone from every member's device and the box (test). **Dependencies:** T18. **Files:** Node `crates/mesh-dm/src/space_store.rs`, `history.rs`. **Scope:** M

### T24: Owner's export of a Space
**Acceptance criteria:** [ ] The owner exports a Space's history as readable files (HTML and JSON) with attachments; an export test round-trips it. **Dependencies:** T18. **Files:** Node `crates/mesh-dm/src/history.rs`; Voice Space settings. **Scope:** S

### T25: The on-site archive
**Description:** SPEC-archive first (your approval), then build: the box
keeps an encrypted copy, opened only with two of the organisation's
people approving.
**Acceptance criteria:** [ ] One approver can't open it; two can (test). [ ] The box alone can't read it (test). **Dependencies:** T12, T21. **Scope:** L, so split it in PLAN-archive

### T26: Scheduled events in a Space (R7)
**Acceptance criteria:** [ ] Title, time, reminder and a join button that enters the voice channel; the reminder fires on every member's device. No invites or sync. **Dependencies:** None. **Files:** Node `crates/mesh-dm/src/space.rs`, `event.rs`; Voice `mesh_spaces.rs`. **Scope:** M

### T27: Per-channel permissions
**Acceptance criteria:** [ ] A role can be given or denied read, post and speak per channel; enforced by every member's node (test). **Dependencies:** None. **Files:** Node `crates/mesh-dm/src/space.rs`, `space_store.rs`. **Scope:** M

### T28: Directory inside the organisation
**Acceptance criteria:** [ ] Members who opt in are listed to other members of the same organisation only (test). **Dependencies:** T18. **Scope:** S

## Checkpoint 2d: 0.8.0 released
- [ ] All Phase 2 checks by hand on the office setup; tests pass; CHANGELOG and README updated.

---

## Phase 3: Personal without the seed (0.9.0)

- [ ] **T29: Address records in the DHT (pkarr).** Finding a friend works with the seed stopped (test). Spec first.
- [ ] **T30: Friend-held mail.** T16's holders between friends, opt-in: mail arrives with the seed stopped (test). Dep: T16.
- [ ] **T31: Space relays from members**, opt-in: a relayed SA voice call goes through a member in SA, not Europe (measure ms). Spec first.

## Phase 4 and 5 (0.9.x)

- [ ] **T32: macOS** build, signing, notarisation; the installer and updater work on a clean Mac.
- [ ] **T33: External security audit** (crypto, LAN, escrow, archive) and a published threat model; findings fixed or recorded.
- [ ] **T34: Scale tests:** a Space of 300, a voice channel of 25, 5 devices per person, with numbers recorded.
- [ ] **T35: Accessibility:** keyboard-only through every screen; screen reader labels where iced allows.

## Phase 6: ready to sell (1.0)

- [ ] **T36:** Commercial licence text, headcount bands and rand prices for licence, setup, support and box (from T22).
- [ ] **T37:** Business terms with R5's plain statement; lawyer-checked.
- [ ] **T38:** Support channel and response times.
- [ ] **T39:** Business page, one-page security overview, honest comparison with Teams, Slack and WhatsApp.
- [ ] **T40:** Trademark registered.

## Checkpoint: 1.0
- [ ] Every task above done or moved to "Later" with your OK.
- [ ] Two paying pilot organisations.
