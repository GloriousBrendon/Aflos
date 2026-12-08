# Spec: polls in Aflos chats

Status: **RECORDED 2026-12-08** (built without a review step, as asked);
see [PLAN-polls.md](PLAN-polls.md).

## Objective

Create a poll in a DM, a group DM or a Space channel, and vote in it.
As in Discord, everyone in the chat sees who voted for what.

## Decisions

| # | Decision |
|---|---|
| PL1 | **A poll is a message plus its poll.** The message is ordinary text, the question with its options as a list (`📊 Lunch?` / `• Pizza` / `• Sushi`). An `Extra {target, Poll {question, options, multi}}` event from the same author attaches the poll to it. Versions without polls show the text and drop the extra, so people on them still see the question and options. |
| PL2 | **A vote is an event:** `Vote {target, choices}`, the option numbers chosen (none takes the vote back). Each person's newest vote counts (the order edits use). A single-choice poll counts the first choice only. |
| PL3 | **Votes are visible to the chat's members:** they travel encrypted to the chat like reactions, with the voter's identity. No one outside the chat sees them. |
| PL4 | **Counts are worked out on each device** from the votes it holds. There is no tally anyone signs or sends. |
| PL5 | **Who may vote:** anyone in the chat; in a Space, any member who may see the channel. Only the message's author can attach its poll. |
| PL6 | **Limits:** a question of up to 300 characters, 2 to 10 options of up to 100 characters each. |
| PL7 | **Old versions:** `Vote` and `Extra` are bodies they can't read, so they drop them (`Unread::Garbage`, answered OK). |

## Not in this version

- Closing a poll, a deadline, or anonymous polls.
