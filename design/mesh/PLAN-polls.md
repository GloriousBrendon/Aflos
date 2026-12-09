# Plan: polls in Aflos chats

Status: **RECORDED 2026-12-08**, with [SPEC-polls.md](SPEC-polls.md).

## Tasks

1. **Mesh-Node `mesh-dm`:** `Body::Vote`, `Body::Extra` and `Extra::Poll`;
   `SpaceBody::Vote` and `SpaceBody::Extra`, each added last. `Chat` folds
   an extra from the message's author and each person's newest vote.
   `Shown` gains `extra` and `votes`. Limits checked with the other limits.
2. **Mesh-Node commands:** `dmPoll [chat, question, multi, options…]` and
   `spacePoll [space, channel, question, multi, options…]` send the text
   and then its extra. `dmVote [message, choices]` and `spaceVote [space,
   channel, message, choices]` take choices as `0,2`. Page lines gain
   `poll {question, options, multi}` and `votes [{who, choices}]`.
3. **Aflos:** a "Poll" button in Aflos chats opens a small form (question,
   options, "allow several"). A message with a poll shows the timeline's
   poll card, with options, counts, who voted (on hover) and our choice
   highlighted. Clicking an option votes or takes the vote back.

## Checks

`mesh-dm` tests: a poll attaches only from its author; the newest vote per
person counts. Aflos: cargo check on Windows and Linux.
