# Spec: message search in Aflos chats

Status: **RECORDED 2026-12-08** (built without a review step, as asked);
see [PLAN-search.md](PLAN-search.md).

## Objective

Find a message in the open DM, group DM or Space channel by its words or
a file's name, using the search pane integration chats already have.

## Decisions

| # | Decision |
|---|---|
| SR1 | **On this device only.** The engine searches its own encrypted store; no query leaves the device, and no one else is asked. |
| SR2 | **The pane says so:** "Only finds what this device has synced." A message this device never received (sent before it joined, or not yet delivered) can't be found. |
| SR3 | **What matches:** the message's current text (after edits) or a file's name, ignoring case. Deleted messages are gone and never match. |
| SR4 | **The open chat only.** The "every chat here" switch is for integrations; Aflos chats don't show it. |
| SR5 | **Answers:** the 50 newest matches, newest first, and how many matched in all (`meshFound`). |

## Not in this version

- Searching every chat at once, and a search index. The engine reads the
  whole chat each time; fine at tens of thousands of messages.
