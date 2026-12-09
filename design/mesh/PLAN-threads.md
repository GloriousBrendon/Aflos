# Plan: threads in Spaces

Status: **RECORDED 2026-12-08**, with [SPEC-threads.md](SPEC-threads.md).

## Tasks

1. **Mesh-Node `mesh-dm`:** `SpaceBody::Thread`, last; `thread_id`; checks
   (the inner body is a line body for that thread). `SpaceHistory` keeps a
   thread → (parent, root) map; storing a thread's line writes it to the
   parent's files and folds it into the thread's own `Chat`; loading the
   parent skips thread lines and notes the threads; loading a thread reads
   the parent's files for its lines. A line sent for an open thread is
   wrapped. `posting_in` gives the parent.
2. **Mesh-Node commands:** a channel argument `parent/root` opens the thread
   (every line command); answers name it the same way; `spaceThreads`.
3. **Aflos:** "Thread" in the hover bar of a Space channel's line opens its
   thread in the chat pane; "Threads" in the channel's header opens the
   threads pane, listing `meshSpaceThreads`; a thread opens from the list.
   Integrations' "start a thread" form is hidden for Aflos threads.

## Checks

A `mesh-dm` test: a thread's lines land in the parent's files, show only
in the thread, come back after a reopen, and our own line is wrapped.
Aflos: cargo check on Windows and Linux.
