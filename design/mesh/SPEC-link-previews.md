# Spec: link previews in Aflos chats

Status: **RECORDED 2026-12-08** (built without a review step, as asked);
see [PLAN-link-previews.md](PLAN-link-previews.md).

## Objective

A message with a link can carry a preview card (site, title, description,
a small picture) without any reader ever contacting the site.

## Decisions

| # | Decision |
|---|---|
| LP1 | **Off by default.** Settings → Privacy & E2EE → "Link previews". Nothing is fetched while it's off. |
| LP2 | **The sender's device fetches.** On sending a message whose text has an `http(s)` link, with the setting on, Aflos fetches the first link's page itself (5 s at most, 512 KB of HTML, a 2 MB picture), reads its Open Graph tags (or `<title>` and the description), and shrinks the picture to a preview of 16 KB at most. |
| LP3 | **The setting says what it costs:** "The site sees your IP address and that someone opened the link, as when you open it yourself. People you send it to never contact the site." |
| LP4 | **The preview goes inside the encrypted chat:** `Extra {target, Embed {url, title, description, site, image}}` from the message's author, sent right after the message by the same command (`dmSendEmbed`, `spaceSendEmbed`). Readers show it from what came; the picture is bytes in the event, never a URL to load. |
| LP5 | **If the fetch fails or times out,** the message goes without a preview. A preview never holds a message back more than 5 s. |
| LP6 | **Limits:** URL 2048 bytes, title 300 characters, description 1000, site 100, picture 16 KB. |
| LP7 | **Old versions** drop the `Extra` (an unknown body or kind of extra) and show the message and its link. |

## Not in this version

- Previews for links others send us (that would make readers contact sites).
- Video or audio players in a preview.
