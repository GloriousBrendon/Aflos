# Spec: threads in Spaces

Status: **RECORDED 2026-12-08** (built without a review step, as asked);
see [PLAN-threads.md](PLAN-threads.md).

## Objective

Start a thread on a line in a Space channel: a sub-channel tied to that
line, with its own history, that syncs to every member and device as the
channel does.

## Decisions

| # | Decision |
|---|---|
| TH1 | **A thread is named by its line:** its channel ID is `thread_id(parent, root)` (a keyed hash of the parent channel and the root line). Nobody creates it with a change: it exists once a line is posted in it. |
| TH2 | **A thread's line is a wrapper event,** `Thread {parent, root, body}`, around any line body (post, edit, delete, reaction, pin, vote, poll, link preview, read marker). It's stored with the parent channel's lines, so it is delivered, synced to our devices and pulled as history (S10) with them, with no new protocol. Each device shows it only in the thread. |
| TH3 | **Who may post:** whoever may post in the parent channel. Moderation (deletes, pins) is the parent's: the Space's owner and admins. |
| TH4 | **The app names a thread `parent/root`** wherever it names a channel, so every channel command works in a thread unchanged. |
| TH5 | **Listing:** `spaceThreads` answers the parent's threads this device holds, each with its root line's first words (its name), who wrote the root, how many lines and the newest one's time. |
| TH6 | **Old versions:** `Thread` is a body they can't read, so they drop it (answered OK). It's never a chain change, so their Space's members, roles and channels are untouched. They don't see threads. |
| TH7 | **Spaces only.** DMs and group DMs have replies, not threads. |

## Not in this version

- Thread names other than the root line's words, archiving, notifications
  and mentions inside threads, typing in threads, and unread counts.
