# SPIKE-lan: two devices and a relay with the WAN unplugged (T9)

**Status:** reading done; automated test run in Docker on 2026-12-10 (see
*Results*). The checks that need real machines stay for the T41 dry run.
**Task:** T9 in `design/TODO-1.0.md`, the first step towards LAN mode (T10 to T13).

LAN mode is commercial (R6). The spike's code lives only on a **local** Node
branch, `spike-lan` (one commit, 89fa805, on top of Node main ddd5811). It is
never pushed, merged or released, and a pre-push hook in that checkout refuses
it. This document holds no LAN code. It covers what the spike found and how to
test it. File and line references are to Node main ddd5811 unless they say
otherwise.

## Part A: answers from reading the code

### 1. Does iroh 1.4.1 have local-network (mDNS) address lookup?

**Not in the `iroh` crate, and there is no Cargo feature for it.** iroh 1.4.1's
features are `metrics`, `fast-apple-datapath`, `portmapper`, `tls-ring`,
`tls-aws-lc-rs`, `platform-verifier`, `qlog`, `test-utils` and two `unstable-*`
features (iroh-1.4.1 `Cargo.toml`). Its built-in lookups are `MemoryLookup`,
`DnsAddressLookup` and `PkarrResolver`/`PkarrPublisher`
(`src/address_lookup/{memory,dns,pkarr}.rs`). The module docs say mDNS was moved
out to its own crate (iroh-1.4.1 `src/address_lookup.rs` lines 46 to 51):

> mDNS-based and Mainline-DHT-based Address Lookup services live in separate
> crates: `iroh-mdns-address-lookup` and `iroh-mainline-address-lookup`.

**The smallest change is to add that crate.** `iroh-mdns-address-lookup` 0.6.1
is by n0, licensed MIT OR Apache-2.0, and depends on `iroh = "1.0.0"` with
`default-features = false`, so it works with our `=1.4.1` pin and
`presets::Minimal`. It is built on `swarm-discovery` 0.6. On top of what Node
already uses, it adds five crates: `iroh-mdns-address-lookup`,
`swarm-discovery`, `acto`, `hickory-proto` and `smol_str` (from the spike's
`Cargo.lock` diff). To use it:

```rust
let mdns = MdnsAddressLookup::builder().build(endpoint.id())?;
endpoint.address_lookup()?.add(mdns.clone());
```

There is also `Builder::address_lookup(MdnsAddressLookupBuilder)` before
binding. Neither `presets::Minimal` nor `default-features = false` gets in the
way. Minimal only leaves out n0's DNS/pkarr lookup; it doesn't turn lookups off.

**How it fits Node's dialling.** Node dials a `MeshAddr`, which is a device key,
a relay URL and maybe direct addresses
(`crates/mesh-transport/src/lib.rs` `MeshAddr::endpoint_addr`, used by
`Node::connection` in `crates/mesh-transport/src/endpoint.rs`). When iroh has no
selected path to a device, every connect starts an address lookup, even if the
address already names a relay (iroh-1.4.1
`src/socket/remote_map/remote_state.rs`,
`handle_msg_resolve_remote` → `trigger_address_lookup`). So once mDNS is
registered, any dial to a device on the same LAN also finds the device's LAN
addresses. This holds even when the relay in its record can't be reached.
Nothing else in Mesh has to change for that.

**Spike result on this PC (Windows 11):** two `mesh-node seed` processes found
each other by mDNS **0.7 s** after starting.

The smoke test also turned up three problems with how mDNS advertises. They
are listed under *Inputs for T10 and T11*, at the end.

### 2. How are encryption pre-keys reached?

**Only from a seed.** They are never taken from the peer directly.

- A device's e2ee field is its signed bundle, a fallback key and a one-time key
  reserved for that contact (`bundle [137] | fallback [32] | one-time [32]`).
  The field rides inside the **address record** this device leaves on the seeds
  for each contact (`crates/mesh-e2ee/src/session.rs` header and
  `E2ee::record_field`; `crates/mesh-node/src/helper.rs` `publish_only`, which
  calls `routing::publish`).
- A contact's keys are fetched by reading their records from the seeds:
  `crates/mesh-node/src/e2ee.rs` `fetch` → `routing::find`, which asks each seed
  in turn (`crates/mesh-node/src/routing.rs` `find`/`find_counted`,
  `seed::ADDR_GET`). They are learned in `helper.rs` `answered` →
  `Back::Records` → `e2ee::learn`. A message that arrives before the keys waits
  in `unopened` until the keys come.
- No other path delivers a bundle. Presence, account sync and profiles ride the
  device-to-device connection but carry no e2ee field. `record_field` has no
  callers apart from `publish_only` and the tests.

**With no seed reachable:**
- **A seed on the LAN can serve them.** Point both devices at it (`--seed` or
  `MESH_SEEDS`). Records, and the keys in them, are put and read there exactly
  as on the internet, because the seed can't tell where it runs. This is what
  the by-hand test checks.
- **Two devices that have never met can't open an Olm session directly.** They
  have no way to swap bundles. They also can't become friends, because friend
  codes and requests live on seeds (see 3). LAN mode without a box would need a
  direct bundle exchange, for example on the device-to-device connection after
  a LAN pairing. That is a protocol change for T10 to decide.
- **Friends with an existing session keep working without a seed, but only
  while the box's relay is up.** The Olm ratchet is kept on each device, and
  `routing::reach_known` dials the address that last worked with no seed
  involved. The test confirmed this with the seed stopped and the relay up. It
  also showed the reading was wrong about the relay: **with the relay down
  too, friends who restart can't reach each other, even though mDNS finds
  them.** The device-key node is relay-only and isn't on mDNS. The direct key,
  the one node mDNS advertises, is learned only over a live connection (the
  `direct` service) and kept only in memory (`nodes.rs` `Nodes::learn`,
  `directs`). See *Results* and *Inputs for T10 and T11*. A new session (a
  newly linked device, a session that has to be started again) still needs the
  seed.

### 3. Which other steps need a seed or the internet?

| Step | Needs | Where in the code |
|---|---|---|
| Friend codes (pairing) | Seed: codes are held and looked up there | `crates/mesh-node/src/codes.rs` (SPEC-seed D7 to D10) |
| Friend requests | Seed: requests wait there under the code's lookup ID | `crates/mesh-node/src/knocks.rs` (SPEC-social D1, D3, D6) |
| Address records (reaching a contact by ID) | Seed, except for an open connection or the last address that worked | `routing.rs` `reach` → `reach_known`, then `find` |
| Pre-keys / new Olm sessions | Seed (see 2) | `e2ee.rs` `fetch`, `helper.rs` `publish_only` |
| Mail (messages to an offline device) | Seed with `--mail`; the holders are the first three seeds unless `--holder` is given | `crates/mesh-node/src/mail.rs`, `mailstore.rs` |
| Device linking | Seed: device E leaves its link node's address there, keyed from the link code | `crates/mesh-node/src/link.rs` (L1 to L3) |
| Finding your own other devices | Seed (records under the self pair) | `routing.rs` `own_devices`, called from `social.rs` |
| Space joins and Space peers | Seed: peers who aren't connected are looked up by their records (S14). Once connected, the history after a join comes from a member (S10) | `crates/mesh-node/src/spaces.rs` |
| Profiles | **Neither.** They ride the device-to-device connection; the files come over `blob` | `crates/mesh-node/src/profile.rs` |
| Files | **Neither.** `blob` fetches from any connected device in the chat | `crates/mesh-node/src/files.rs` |
| Calls | **Neither**, once connected. Control goes on the `call` service, voice and video as datagrams | `crates/mesh-node/src/calls.rs`, `media.rs` |
| Publishing anything | A **home relay**: records are only published once one is connected | `helper.rs` `publish_only` ("Without a home relay there's nothing to say yet") and the `Back::Relay` watcher |
| Relays | n0's public relays by default; `--relay` replaces them | `crates/mesh-node/src/main.rs` `default_relays` |
| Aflos update check | Internet (GitHub API); fails offline as expected | Aflos `crates/aflos/src/update.rs` |
| Discord and WhatsApp | Internet, of course | the integrations |

Calls, files and profiles need no seed. Everything that *finds* someone or
*starts* trust does need one: codes, requests, records, keys, linking and mail.
So a LAN with no internet needs a seed on the LAN (the box, T12). mDNS alone is
not enough. mDNS adds fast direct paths. As things stand, it does **not** keep
friends working when the whole box is down (see *Results*).

## What the spike changes (local branch `spike-lan`, Node)

- `crates/mesh-transport/Cargo.toml`: `iroh-mdns-address-lookup = "=0.6.1"`
  and `n0-future`.
- `crates/mesh-transport/src/endpoint.rs`: `spike_mdns()` registers mDNS on
  every endpoint that isn't relay-only and logs each discovery to stderr as
  `spike-lan: <me> found <them> after N.Ns: [addresses]`.
- `crates/mesh-node/src/main.rs`: `--relay` also takes plain `http://` to a
  private or link-local LAN address, for `iroh-relay --dev` on the box (it used
  to take only loopback). `MESH_RELAYS` (space-separated URLs) is read when
  there's no `--relay`, the way `MESH_SEEDS` is for seeds, because Aflos starts
  mesh-node with no flags.

Plain http to the relay shows the LAN who talks to whom. What travels inside is
still QUIC, encrypted end to end. T12 decides whether the box gets TLS.

## Builds for the test (local only, not released)

On Brendon's PC, in `C:\Users\BrendonVenter\Documents\aflos-spike-lan\`:

| | Windows (`windows\`) | Linux x86-64 (`linux\`, glibc 2.41 or newer) |
|---|---|---|
| Aflos 0.7.0 (main a0c11dc, unchanged) | `aflos.exe` | `aflos` |
| mesh-node, spike-lan 89fa805 | `mesh-node.exe` | `mesh-node` |
| iroh-relay 1.4.1 (`--features server`) | `iroh-relay.exe` | `iroh-relay` |

Aflos uses whichever `mesh-node` sits next to it, so copy the whole folder.
**Don't install it**, and on every PC run it with `AFLOS_DATA` set to a test
folder. That way it never touches a real identity, and it never runs the
uninstaller, which wipes all Aflos data.

## The by-hand test

Three machines on one switch with **no uplink**. No router means no DHCP, so
the addresses are set by hand.

| Machine | Role | Address |
|---|---|---|
| BOX | iroh-relay and mesh-node seed | 192.168.50.1/24 |
| PC-A | Aflos (spike mesh-node) | 192.168.50.11/24 |
| PC-B | Aflos (spike mesh-node) | 192.168.50.12/24 |

### 0. Before you unplug (with internet)

1. Copy `linux\` (or `windows\`) to each machine, to match its OS.
   On Linux, run `chmod +x aflos mesh-node iroh-relay` (copying through
   Windows drops the executable bit).
2. On BOX (Linux), run the seed once to fix its key and get its ticket. Use the
   same flags as in step 2. The key stays in `--data`, so the ticket stays the
   same:
   ```sh
   ./mesh-node seed --data ~/spike-seed --relay http://192.168.50.1:3340 \
     --port 7777 --public 192.168.50.1:7777 --mail 2>&1 | tee seed.log
   ```
   Wait for the line `mesh-node seed: ticket mesh://node/…`, then stop it with
   Ctrl+C. Save that ticket (everything from `mesh://` on) as `ticket.txt` and
   copy it into the Aflos folder on PC-A and PC-B.
3. Turn off Wi-Fi and Tailscale on all three, so that the switch is the only
   network.

### 1. The network

Plug all three into the switch; the switch has no uplink.

Windows (admin PowerShell; use your adapter's name from `Get-NetAdapter`):
```powershell
New-NetIPAddress -InterfaceAlias "Ethernet" -IPAddress 192.168.50.11 -PrefixLength 24
Set-NetConnectionProfile -InterfaceAlias "Ethernet" -NetworkCategory Private
```
The second line matters: on a "Public" network, Windows Firewall blocks mDNS
and incoming UDP. When Windows asks about `aflos.exe` or `mesh-node.exe`,
allow them on **Private** networks.
To undo: `Remove-NetIPAddress -InterfaceAlias "Ethernet" -IPAddress 192.168.50.11`,
then `Set-NetIPInterface -InterfaceAlias "Ethernet" -Dhcp Enabled`.

Linux (NetworkManager; use your interface's name from `nmcli dev`):
```sh
sudo nmcli con add type ethernet ifname enp3s0 con-name spike \
  ipv4.method manual ipv4.addresses 192.168.50.12/24 ipv6.method link-local
sudo nmcli con up spike
```
To undo: `sudo nmcli con delete spike`.
If firewalld or ufw is on, open 5353/udp (mDNS) and UDP in general for Aflos.
On BOX, also open 3340/tcp and 7777/udp. The simplest way is to turn the
firewall off for the length of the test. If you do, note it in the results.

Check: from each machine, ping the other two.

### 2. BOX: relay and seed

In two terminals, in the copied folder:
```sh
./iroh-relay --dev
./mesh-node seed --data ~/spike-seed --relay http://192.168.50.1:3340 \
  --port 7777 --public 192.168.50.1:7777 --mail
```
The seed must print the same ticket as in step 0. (A Windows BOX works too:
use `.\iroh-relay.exe --dev` and `.\mesh-node.exe seed --data
$env:USERPROFILE\spike-seed …` with the same flags.)

### 3. PC-A and PC-B: start Aflos

Windows (PowerShell, in the Aflos folder):
```powershell
$env:AFLOS_DATA  = "$env:USERPROFILE\aflos-spike"
$env:MESH_RELAYS = "http://192.168.50.1:3340"
$env:MESH_SEEDS  = (Get-Content .\ticket.txt -Raw).Trim()
Start-Process .\aflos.exe -RedirectStandardError .\stderr.log
```
Linux:
```sh
AFLOS_DATA=~/aflos-spike MESH_RELAYS=http://192.168.50.1:3340 \
  MESH_SEEDS="$(cat ticket.txt)" ./aflos 2> stderr.log
```
On each PC, create a **new** identity (a new username and password). Don't
restore a real one.

### 4. What to check

**a. Discovery in under 5 s.**
- Start A and unlock it. Then start B and, holding a stopwatch, unlock it.
- In B's log (`Select-String spike-lan stderr.log` or `grep spike-lan stderr.log`),
  check the `found … after N.Ns` lines. The time counts from when each node
  started, which is about when you unlocked. Lines for the seed's key (the
  first 10 hex characters after `mesh://node/` in the ticket) don't count.
  Pass if A's node is found with N under 5.

**b. Friends, and a new Olm session.**
- On A: Add friend → Make a code. On B: Add friend, then enter A's code. Accept
  on A.
- Send the first message from A to B. A new friendship always starts a new Olm
  session, using B's keys from the box's seed. Pass if the message arrives and
  opens on B, and B's reply opens on A. Note any "can't open" or waiting state,
  and how long the first message took.

**c. A message, and the path.**
- Send a few messages both ways. The chat header shows **Direct** or
  **Relayed**. Expect Direct, through mDNS or the seed's address. Note which
  one you see.
- Stopwatch: quit B, start it again, unlock it, and time how long until B
  shows as online on A. This is end-to-end "discovery", including Mesh's own
  dial timing.

**d. A file.** Send B a file of about 20 MB ("Attach a file"). Pass if B
downloads it and it opens. Note how long it took.

**e. A call.** Call B from A. Pass if both hear each other, and the call bar
says Direct. If the PCs have cameras, try video too.

**f. With the box down (mDNS only).** Stop the relay and the seed on BOX with
Ctrl+C. Quit and restart Aflos on A and B, and unlock both. Then try c, d and
e again. They're friends with a session already, so `reach_known` should find
each other's LAN address through mDNS. One risk: some work waits for a home
relay (`Back::Relay`). Note anything that doesn't work.
The automated run says this step **fails** as the code stands: after a
restart with no relay, the friends never connect (see *Results*). Run it
anyway, to confirm on real machines.

**g. Mail (optional).** With the box up again, quit B. Send B two messages
from A, then start B. Pass if they arrive, through the seed's mailbox.

**h. Anything else that broke** or tried to reach the internet. Collect
`stderr.log` from both PCs and `seed.log` from BOX.

## Results

### Automated run in Docker (2026-12-10, on Brendon's Windows 11 PC)

The test script is `spike/lan/lan_spike.py` on the local Node branch
`spike-lan` (never pushed). It uses the Linux builds above and drives the
headless helpers through their stdio protocol, as Aflos and the Node tests do.
The three hosts are BOX (`iroh-relay --dev` and `mesh-node seed` on
192.168.50.10) and helpers A and B, given the box through `MESH_SEEDS` and
`MESH_RELAYS`. Each helper has its own data folder and a new identity. It ran
two ways:

- **docker:** three containers on a `docker network create --internal`
  network.
- **netns:** one privileged container with `--network none`, holding a plain
  Linux bridge and three network namespaces.

**Preflight.**
- No internet in either mode: an outbound request failed from every host
  (DNS fails, and there is no route).
- **mDNS multicast doesn't work on Docker Desktop's network.** A test packet to
  224.0.0.251 never reached B, even with a `224.0.0.0/4` route added. The
  bridge has IGMP snooping on and no querier, and the internal network's
  isolation rules drop multicast. An ordinary (not `--internal`) Docker network
  did pass it, but that one has internet. So mDNS was tested in netns mode,
  where multicast works once there's a `224.0.0.0/4` route. With no default
  route and no multicast route (a switch with no router), Linux can't send
  multicast at all (`Network is unreachable`). T11 has to cover that case, or
  T12's box has to hand out a route.

The call check uses synthetic audio. Each helper's microphone is a tone
(`--tone 440` on A, `--tone 660` on B) and its speakers go to a file
(`--heard`). It passes if each side hears the other's tone and not its own.
The numbers in the table are the tone strengths heard (0 to 1).

| Check | docker | netns | Notes |
|---|---|---|---|
| No internet from any host | pass | pass | |
| mDNS multicast reaches B | **fail** | pass, with a 224/4 route | Docker drops it; see above |
| **Box up** | | | |
| A and B online through the box's relay | pass, 0.4 to 0.7 s | pass, 0.5 to 0.6 s | after the identity was made |
| a. Discovery: B finds A by mDNS under 5 s | **fail** (no multicast) | **pass, 1.2 s** | B also found the box's seed at 0.5 s |
| b. Friends through the box (by ID, both ways) | pass, 0.3 s | pass, 0.3 s | friend codes weren't tried; the request goes through the seed the same way |
| A's records, with its e2ee keys, on the box's seed | pass | pass | |
| b. First message, a new Olm session with keys from the seed | pass, 0.1 s | pass, 0.2 s | two new identities |
| c. Messages both ways, twice | pass, 0.1 s | pass, 0.1 to 0.2 s | |
| d. File, 5 MB, same SHA-256 | pass, 0.4 s | pass, 0.5 s | |
| e. Call with tones: each hears the other | pass, direct (0.81 / 0.53) | pass, direct (0.55 / 0.61) | |
| **Seed down, relay up** (helpers restarted) | | | |
| A reaches B by ID | pass, 11.1 s, direct | pass, 11.1 s, direct | through the last address that worked |
| Messages both ways | pass, 0.1 s | pass, 0.1 s | |
| File, 5 MB | pass, 0.4 s | pass, 0.5 s | |
| Call with tones | pass, direct | pass, direct | |
| New person C can't befriend A | confirmed | confirmed | as Part A says |
| **Box down, relay and seed** (helpers restarted) | | | |
| Helpers online | no ("connecting") | no ("connecting") | no home relay |
| a. Discovery by mDNS | fail (no multicast) | **pass, 0.5 s** | |
| A reaches B by ID | **fail** | **fail** | `netPingId`: "not connected to a relay yet" |
| f. Messages both ways | **fail** | **fail** | nothing after 60 s |
| f. File | **fail** | **fail** | B was never told of it |
| f. Call | **fail** | **fail** | it never rang |
| New identity C can be made | pass | pass | |
| C can't befriend A or start an Olm session | confirmed | confirmed | `dmSend`: not-a-friend |
| **Box down, contacts dialled every 2 s** (`--record-ttl 8`) | | | |
| A connected to B | **fail** | **fail** | mDNS found A in 0.5 s (netns), and still no path after 60 s |
| Messages, file, call | **fail** | **fail** | |

Both runs' output (`results.json`, each process's stderr) is in
`spike/lan/out/` on the spike branch's checkout. It's in `.gitignore`.

**What this shows.**
- The box serves everything Part A says needs a seed, on a LAN with no
  internet. New identities become friends through it, open a new Olm session
  with the keys from its seed, and send messages, a file and a call. All of
  this worked even with no mDNS (docker mode).
- With only the seed down, friends with a session keep working: messages, a
  file and a call, all direct. New friendships fail, as Part A says.
- **With the relay down as well, friends who restart can't reach each other,
  even though mDNS finds them in under a second.** Part A got this wrong. The
  cause:
  - The device key's node is relay-only by design (SPEC-connection-privacy
    P3), so it doesn't register mDNS and never goes direct.
  - The direct key is the only key mDNS advertises. A friend learns it only
    over a live connection, through the `direct` service, and keeps it only in
    memory (`crates/mesh-node/src/nodes.rs` `Nodes::learn`, the `directs`
    map). After a restart, a friend's direct key is unknown until a relay is
    back.
  - Dialling contacts faster doesn't help (the `--record-ttl 8` run).
  - What wasn't tested: the box going down while both are still running and
    already connected direct. That connection probably carries on.
- Docker Desktop's network can't test mDNS. Network namespaces can.

### What still needs real machines (the T41 dry run)

- Wi-Fi, which often filters or rate-limits multicast. Also client isolation on
  access points, and real switches.
- Windows Firewall: the Public and Private network profiles, and the first-run
  prompt for `aflos.exe` and `mesh-node.exe`.
- mDNS on Windows and on Linux with NetworkManager and systemd-resolved or
  Avahi holding 5353. Only the Windows smoke test (0.7 s) and the netns run
  covered it.
- A LAN with no router and no multicast route (see *Preflight*).
- Real audio and video calls, with microphones, speakers and cameras.
- The Aflos UI itself: what the chat header and call bar show, and how long
  until a restarted friend shows online.
- Friend codes in the UI. Mail to an offline device through the box's seed
  (check g).
- A 20 MB file. The run used 5 MB.

### Results on real machines (fill in at the T41 dry run)

Date:
Machines and OS (BOX / PC-A / PC-B):
Firewall changes made:

| Check | Pass / fail | Numbers and notes |
|---|---|---|
| a. Discovery under 5 s (`found … after N.Ns`) | | |
| b. Friend request through the LAN seed | | |
| b. New Olm session, first message opens both ways | | |
| c. Messages both ways; path shown (Direct / Relayed) | | |
| c. B back online on A after restart (seconds) | | |
| d. File, about 20 MB (seconds) | | |
| e. Call, audio both ways; path shown | | |
| e. Video (optional) | | |
| f. Box down: messages | | |
| f. Box down: file | | |
| f. Box down: call | | |
| g. Mail to an offline device (optional) | | |
| h. Anything that needed the internet | | |

Other notes:

## Inputs for T10 and T11

1. **Advertise only private addresses.** By default mDNS advertises every
   address, including the public one: the Windows smoke test advertised
   `105.27.x.x` on the LAN. T11 should pass an `addr_filter` that keeps only
   private and link-local addresses.
2. **The device key is visible on the LAN.** mDNS advertises the endpoint ID
   to everyone on the LAN. Anyone there can see that the device is present and
   follow it from day to day. Inside an organisation that's expected, but
   SPEC-lan has to say so, and T10 decides which key is advertised. Today it's
   the direct key, which P3 means for friends only.
3. **Only the main node advertises.** In the spike, every endpoint that isn't
   relay-only advertises: the main node, the throwaway seed-request node and
   link nodes. T11 should register mDNS on the main node only.
4. **Friends must find each other with the relay down (from the automated
   run).** With the box's relay down, friends who restart never connect, even
   though mDNS finds them. The direct key isn't known until a relay is up (see
   *Results*).

   **Decided (2026-12-10): friends' direct keys are kept on disk, encrypted,
   so mDNS can match them after a restart.** The other options were weighed
   and set aside:
   - A lookup on the LAN that only friends can resolve is a new protocol.
   - mDNS on the relay node breaks P2: Space members on the same LAN who
     aren't friends would get a direct path.

   Licence (R6): this change and the rotation fix below are **generic AGPL
   changes in Node**, not LAN code. mDNS and LAN mode stay in the Business
   crate. The details:
   - **The direct key stays the same across restarts, until it's 7 days
     old.** `DirectCert::issue` (`mesh-identity/src/direct.rs`) derives it
     from the device key and `issued_at`, which is kept in the
     `direct-issued` file beside the identity. But `direct_issued` in
     `helper.rs` drops a time that's 7 or more days old and makes a new key
     at startup. That new key has never been told to a friend.
   - **Keep friends' keys in the keystore, encrypted** like the rest of the
     identity. Today they live only in memory (`nodes.rs` `Nodes::learn`,
     the `directs` map). Each saved entry needs the friend's direct key and
     cert, **and the direct node's relay URL** from the same `direct` frame.
     `Known` holds a `MeshAddr`, and `MeshAddr::from_parts` won't build one
     without a relay. At unlock, load only entries for **current friends and
     your own devices**: filter the loaded keys the way
     `Nodes::forget_all_but` does today.
   - **Delete a friend's saved key on unfriend or block**, along with the
     copy in memory (`forget_all_but`).
   - **The rotation fix.** A replacement key must be live before the old one
     is given up, in three places:
     - **At startup**, `direct_issued` keeps using the saved key whatever its
       age. Only a missing or unreadable `direct-issued` makes a new key at
       startup (a first start, or a lost file).
     - **When rotating**, `rotate_direct` writes the new time to
       `direct-issued` only in `direct_started`, once the new node is live and
       friends have been told. Today it writes the file *before* the new node
       finds a relay.
     - **A failed rotation isn't dropped.** Today, when the new node finds no
       relay, `rotate_direct` closes it and forgets the rotation. A 7-day
       rotation is tried again by `rotate_if_old` every 30 minutes, but one
       for unfriend or block is never tried again. Instead, keep a "rotation
       pending" marker on disk, beside `direct-issued`, and clear it in
       `direct_started`. On `Back::Relay` (a relay reached, including the
       first after a start), and so also after a restart, retry if the marker
       is set.

     The result: during an outage the current key carries on, friends' saved
     keys stay valid, and the rotation happens as soon as a relay is back. In
     Personal the current bug heals itself through the relay. On a LAN it
     wouldn't.
   - **So a direct key can outlive P4's 7 days** for as long as no relay is
     reachable: on a LAN with the box's relay down, possibly for days.
     SPEC-lan must accept that, as the price of friends finding each other
     during an outage.
   - **Dialling a friend with no home relay needs work beyond the saved
     keys.** T11 traces the send path for DMs, files and calls. What's known
     so far:
     - The `online` checks at `helper.rs:909` and `:1003` only gate the
       `netPingId` and `netPing` commands. They're not on the message path,
       though they made the spike's reach check fail.
     - `Nodes::pick` only uses the direct node once it already has a
       connection. On the first attempt to a device it starts a direct dial
       in the background, and sends that attempt over the relay node. With
       no relay, that first send fails. Only a later retry finds the direct
       connection, if one was made. T11 should wait briefly for the direct
       dial when no relay is up, or retry at once when it connects.
     - `known_last` needs a relay URL.
   - P3 still holds: a friend's device keeping the key doesn't widen who
     knows it, and the threat model already trusts friends' devices. P5
     still holds while a rotation waits: the direct endpoint refuses
     non-friends in the handshake, whatever key they hold.

5. **Gap: an unfriended or blocked person can still recognise the old key
   while a rotation waits.** With the rotation fix, a rotation after unfriend
   or block (P4, P5) stays pending until a relay is up, across restarts if
   need be. Until then the old direct key stays in use, and mDNS keeps
   advertising it on the LAN. Someone unfriended or blocked can't connect
   (they're refused in the handshake), but they can still see that the
   device is present on the LAN and recognise it, for as long as the outage
   lasts. SPEC-lan must either accept that or say how to prevent it, for
   example by pausing mDNS advertising while a rotation is pending. Pausing
   would also cut off the remaining friends on the LAN until the relay is
   back.

6. **The spec doesn't match the code on P3 and P4.** SPEC-connection-privacy
   says the direct key travels in friends' encrypted address records (P3),
   and that a friend offline across a rotation finds the new key in your
   current record (P4). In the code, records carry no direct key. It's sent
   only over a live connection, on the `direct` service (`social.rs`
   `direct_heard`), and a returning friend learns the new key after
   reconnecting through the relay endpoint. That is why it was lost on
   restart. SPEC-lan, or a revision of SPEC-connection-privacy, must state
   what the code does, or the code must be changed to match.

7. **Multicast with no route: decided (2026-12-10), handled in T11, not by
   the box.** On Linux, a host with no default route and no `224.0.0.0/4`
   route can't send or join mDNS at all (the netns preflight). The box can't
   fix that for everyone:
   - T12's box is a `docker compose up` on the customer's own PC or NAS.
   - Handing out routes is DHCP's job, which the office router normally does.
   - Business customers may run their own seed and relay without the box.

   T11 sends and joins mDNS on each interface instead (a socket option, no
   route needed), and checks whether `swarm-discovery` already does. The case
   is narrow: Windows has an on-link `224.0.0.0/4` route on every interface,
   and an office router keeps handing out its default route when the internet
   is down. `lan_spike.py` has the no-route preflight for T11's test.
