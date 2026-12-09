# Aflos 1.0: the office that keeps talking

Written 2026-12-09 from three research passes (competitor frustrations,
off-grid transports, business model and the South African market) and the
decisions of the same day (ROADMAP.md: R2, R4, R6, R7, R8). Revised the
same day: open core, pilots first, a minimum sellable version, and the
pitch as a hypothesis. Every figure links its
source; more are listed at the end. Anything marked *unverified* couldn't
be confirmed. The links come from the research passes and haven't each
been re-read since: open each one before it goes into sales material.

## Problem statement

How might a team of 5 to 50 keep chatting, calling and sharing files when
the internet or a vendor fails them, own all of its history, and pay
nothing to anyone who holds its data, without Aflos running a single
server?

## Recommended direction

**Sell client-data control and outage-proof team chat to South African
accountants and attorneys, by direct outreach. Personal stays free but
isn't the sales funnel.**

**The pitch is a hypothesis the pilots test.** POPIA and control ("client
data off staff phones, on a box you own") may be the lead, with LAN mode
during outages as the extra. The risk to the outage story: when the
internet is down, many firms can't work anyway (SARS eFiling, cloud
accounting, email) or switch to WhatsApp on mobile data. The first
question for every pilot is *"When your internet is down, what do your
people actually do, and what does it cost you?"*

One gap nobody fills: every team chat dies with the
internet or the vendor. Slack was down about 9.5 hours on 26 February 2025
([Slack status](https://slack-status.com/2025-02-26)); Microsoft 365 had
outages of 8 hours or more in October 2025
([Petri](https://petri.com/microsoft-azure-outage-disrupts-microsoft-365/)) that took chat, mail and
meetings down together. In South Africa, telecom infrastructure theft cost
operators R201M in 2025, up 189%
([Engineering News, citing ICASA](https://www.engineeringnews.co.za/article/theft-electricity-outages-still-weigh-on-telecommunications-operators-2026-05-01)),
and fibre vandalism cuts whole towns off
([Knysna-Plett Herald](https://www.knysnaplettherald.com/News/Article/Local-News/internet-woes-hit-garden-route-residents-202511290858)). Aflos is already peer-to-peer and end-to-end encrypted, so with mDNS
discovery and a relay on site (the Aflos Box), the office keeps working on
its own LAN. No competitor can follow without rebuilding: their product
*is* the server.

The second gap is ownership. Slack shows 90 days on its free plan and deletes
anything over a year old ([Slack help](https://slack.com/help/articles/115002422943)),
and in May 2025 locked down third-party access to its data
([Slack changelog](https://docs.slack.dev/changelog/2025/05/29/rate-limit-changes-for-non-marketplace-apps)).
Mattermost v11 capped self-hosted free use at 10,000 messages
([GIGAZINE](https://gigazine.net/gsc_news/en/20251226-mattermost-message-limit)).
Slack threatened to delete Hack Club's history unless it paid about
$200k/yr ([The Register](https://www.theregister.com/2025/09/19/slack_nonprofit_license_hike_threat/)). Aflos keeps history on the team's own machines, never capped,
and lets them export it at any time. That has to be a written promise
(no free-tier caps, ever), because that's exactly where Mattermost and
Slack lost trust.

The third is WhatsApp. 89% of South African workers use it for work, more
than email at 88% (KnowBe4 Africa, reported by
[Business Report](https://businessreport.co.za/companies/2026-04-24-whatsapp-overtakes-email-in-south-african-work-communications-raising-cybersecurity-concerns/)), and the business is the POPIA "responsible party" for client
data sitting in staff phones. A departing employee leaves with the chats.
Business's organisation-owned accounts, offboarding and kept backup keys
(R5) answer that directly. This may be the stronger lead. **Without a phone app this argument is weak**,
which is why the first customers are office-bound accountants and
attorneys, and every pilot is asked whether no phone app is a
dealbreaker.

Pricing follows "never host" (R2): revenue comes from setup and support,
the Aflos Box and a commercial licence, all priced in fixed rand, which
is itself a pitch against dollar-linked Microsoft prices that rose again
in July 2026
([Microsoft](https://www.microsoft.com/en-us/microsoft-365/blog/2025/12/04/advancing-microsoft-365-new-capabilities-and-pricing-update)).
The Business-only features (organisations, LAN admin, the archive, R5's
accounts and escrow) are open core, under that commercial licence (R6):
selling setup and support time alone doesn't scale for one developer.

## Out-of-the-box ideas that survived

| Idea | Why it's different | Fits the values? | Where |
|---|---|---|---|
| **LAN mode + Aflos Box** | Chat, calls and files over the office network with the internet down; the box is seed, relay and archive. No cloud product can do it. | Yes: their hardware, nothing hosted | 1.0, first, Business only |
| **Members' devices as mailboxes** | Mail for an offline colleague waits on the box or another member's device: the store-and-forward that P2P apps (Keet, Briar) lack, without a server. | Yes | 1.0 (LAN), Personal in Phase 3 |
| **Guests, free on both sides** *(proposed)* | Teams makes guests switch tenants; Slack Connect gives a free partner one 90-day trial. With no tenants, a client or supplier joins one Space and neither side pays. | Yes | 1.0 candidate |
| **The archive serves history** *(proposed)* | Fixes the main P2P weakness ("history comes from whoever is online") for new members and new devices, on the organisation's own box. | Yes | 1.0 candidate |
| **Never-capped history, written down** | The direct answer to Slack's 90 days and Mattermost's 10k cap. | Yes | Phase 6 promise |
| **On-device search, free** | The private apps gave up search; the cloud apps charge for it. Aflos searches on the device (SPEC-search, built). | Yes | Built |
| **Team quiet hours** *(idea, unvalidated)* | Interrupted every 2 minutes ([Microsoft Work Trend Index 2025](https://www.microsoft.com/en-us/worklab/work-trend-index/breaking-down-infinite-workday)). A Space-wide working-hours contract: non-urgent pings wait until morning. Nobody does it at team level. | Yes | Ask pilots |
| **Encrypted bundle files** | Carry mail on a USB stick between sites (delay-tolerant networking, BPv7). Low effort, last resort. | Yes | After 1.0 |
| **LoRa as an integration** | Text-only over a USB radio (Reticulum/Meshtastic) on licence-free 868 MHz. | Yes, if ICASA limits are locked in | After 1.0, community |

## Key assumptions to validate

- [ ] **LAN mode works with no internet at all**: two Aflos devices and a
      box on a switch with the WAN unplugged can find each other, open
      Olm sessions, chat and call. *Test:* T9 of design/TODO-1.0.md (the first code task), a
      spike, before anything else in Phase 2.
- [ ] **The outage pain is felt.** *Test:* ask 5 to 10 target firms how
      many working hours they lost to connectivity outages last year, and
      what they did.
- [ ] **No phone app isn't a dealbreaker for office-bound firms.** *Test:*
      the same conversations; any "no" moves Android up.
- [ ] **Firms will pay for the licence, setup, support and a box.** Obsidian made its commercial licence optional on 20 February
      2025, calling the old honour-system terms confusing
      ([Obsidian](https://obsidian.md/blog/free-for-work/)); Kastelo
      ([Syncthing](https://forum.syncthing.net/t/commercial-use-work-use/21949))
      and Umbrel show support and hardware can pay (Umbrel's revenue
      figure is an *unverified* estimate). That's why R6 is open core.
      *Test:* a priced offer to the first pilots (T0).
- [ ] **Devices holding mail for others can't be abused** (storage, spam).
      *Test:* quotas and expiry in the mailbox-holder spec, under the
      existing seed limits.

## MVP scope: the minimum sellable version

In: a Business build with LAN mode (commercial, R6, never in the AGPL
Personal build) and the Aflos Box, code signing, reconnects after sleep
and network changes, Copy diagnostics, the CLA, and setup as a service:
the box installed, the firm's people and Spaces set up by hand. The
first pilot starts as soon as LAN mode and the box work and the
two-machine and call checks from "Before beta" pass.

Out until a paying pilot asks: organisations,
offboarding, R5 accounts and key escrow, store-and-forward between
members, the archive, retention and export, events, permissions,
directory, guests, and all Personal work.

## Not doing (and why)

- **Hosting anything** (seeds, relays, push, a VPS): running costs without
  revenue, shutdown risk, uptime promises, DPAs (R2).
- **Mobile before 1.0**: iOS push needs a server; a mobile UI is its own
  phase (R4). First 1.x item.
- **Email or calendar sync**: external email keeps firms on Outlook
  anyway; a bridge undercuts E2EE and fails offline (R7). `.ics` export
  later.
- **Bluetooth, Wi-Fi Direct, Wi-Fi Aware**: no useful desktop support
  (Wi-Fi Aware doesn't exist on Windows; BLE peripheral has no
  cross-platform Rust crate), and they add nothing on an office LAN (R8).
- **LoRa in 1.0**: about 200-byte packets, airtime limits, a radio on every
  desk, and Olm overhead is large compared with the packet.
- **Amateur HF/VHF radio**: encryption is banned on those bands.
- **Satellite**: Starlink is unlicensed in South Africa; nothing the
  project controls.
- **Per-seat pricing and free-tier caps**: they're what users hate about
  Slack and Mattermost.
- **Medical practices as first targets**: their retention and consent
  rules clash with the design (messages copied to every member's device,
  expiry and delete as requests).
- **Personal as the sales funnel, or Personal polish before a pilot
  pays**: sales come from direct outreach.
- **Leading with load shedding**: Eskom reports more than 560 days without it
  (Nov 2026, [SAnews](https://www.sanews.gov.za/node/85997)). Lead with connectivity outages.
- **Tor, Nostr, SMS gateways**: they need the internet or a carrier, so
  they don't help offline; possible integrations later.

## Open questions

- Do guests and archive-served history go into 1.0? (Both proposed.)
- Headcount bands and rand prices for the commercial licence, setup and
  the box. A starting point from the research, untested: a licence band of
  about R4,800/yr up to 15 people and R12,000/yr up to 50; a box with
  setup at R7,500 to R9,500 once-off.
- Which mini PC is the Aflos Box, and is it sold direct or through local
  IT resellers (who'd also do the setup)?
- Does the Business edition keep the integrations system at all, or only
  integrations Aflos signs?

## Research digest

**Why the private and P2P apps failed businesses** (in order): keys lost
across devices ("Unable to decrypt" in Matrix), no history for new members,
offline delivery that needs someone online (Keet), no admin, retention or
SSO (Signal), no search, hard onboarding, and platform risk (AWS shut
Wickr Me and Pro).

**Pricing, late 2026, per user per month:** M365 Business Basic $7, about R110 excluding VAT
([Braintree, a reseller](https://www.braintree.co.za/microsoft-365-price-increase-1-july-2026-lock-in-your-rate/)), Slack Pro $7.25 and Business+ $15, Google Business Starter $7 to
$8.40, Zulip Cloud $6.67, Mattermost Professional about $10, Element
Enterprise about $4 to $10, Threema Work CHF 3 to 5.

**Off-grid transports:** LAN through iroh's mDNS discovery is most of the
win and needs no new hardware. Reticulum is the strongest long-range
option (encrypted, transport-agnostic, LXMF propagation nodes match
Aflos's mail model; `reticulum-rs` is young). South African 868.0 to
868.6 MHz is licence-free at low power (ICASA follows CEPT ERC/REC 70-03);
the duty-cycle limit is *unverified*. Bridgefy (broken in 2020 and 2022)
and Bitchat (2025, unaudited) show every transport must stay an untrusted
pipe under Olm, audited before mesh modes are marketed.

**Sovereignty:** Microsoft France told the French Senate under oath (July
2025) it can't guarantee data won't go to US authorities
([The Register](https://www.theregister.com/2025/07/25/microsoft_admits_it_cannot_guarantee/)); the ICC is moving
to openDesk; Schleswig-Holstein replaced Exchange. In South Africa no law
compels a move off M365 (POPIA s72 allows transfers with adequate
protection); the pitch is risk, for law and accounting firms.

## Sources

- Slack pricing and data: https://slack.com/blog/news/june-2025-pricing-and-packaging-announcement ;
  https://slack.com/help/articles/115002422943 ; https://theregister.com/2025/09/19/slack_nonprofit_license_hike_threat/ ;
  https://docs.slack.dev/changelog/2025/05/29/rate-limit-changes-for-non-marketplace-apps ; https://slack-status.com/2025-02-26
- Mattermost v11 cap: https://gigazine.net/gsc_news/en/20251226-mattermost-message-limit ;
  https://forum.mattermost.com/t/mattermost-v11-changes-in-free-offerings/25126
- Microsoft: https://microsoft.com/en-us/microsoft-365/blog/2025/12/04/advancing-microsoft-365-new-capabilities-and-pricing-update ;
  https://microsoft.com/en-us/worklab/work-trend-index/breaking-down-infinite-workday ;
  https://petri.com/microsoft-azure-outage-disrupts-microsoft-365/ ;
  https://theregister.com/2025/07/25/microsoft_admits_it_cannot_guarantee/
- Matrix and Element: https://matrix.org/blog/2025/02/crossroads/ ; https://element.io/blog/sustainable-licensing-at-element-with-agpl
- Obsidian: https://obsidian.md/blog/free-for-work/ ; Tailscale: https://tailscale.com/blog/pricing-v4
- South Africa: https://businessreport.co.za/companies/2026-04-24-whatsapp-overtakes-email-in-south-african-work-communications-raising-cybersecurity-concerns/ ;
  https://engineeringnews.co.za/article/theft-electricity-outages-still-weigh-on-telecommunications-operators-2026-05-01 ;
  https://sanews.gov.za/node/85997 ; https://braintree.co.za/microsoft-365-price-increase-1-july-2026-lock-in-your-rate/ ;
  https://michalsons.com/blog/whatsapp-enforcement-notice-popia-breaches/77829
- Transports: https://docs.iroh.computer/connecting/local-discovery ; https://github.com/markqvist/Reticulum ;
  https://docs.rs/crate/reticulum-rs ; https://gadgeteer.co.za/hamradio/meshtastic-in-south-africa/ ;
  https://usenix.org/conference/usenixsecurity22/presentation/albrecht ;
  https://blog.trailofbits.com/2025/07/18/building-secure-messaging-is-hard-a-nuanced-take-on-the-bitchat-security-debate/ ;
  https://learn.microsoft.com/en-us/answers/questions/2284386/does-windows-have-plans-to-support-wifi-aware ;
  https://satnews.com/2026/11/17/starlink-satellites-pass-over-south-africa-but-licensing-approval-remains-stalled/
