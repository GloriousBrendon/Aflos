# Build an integration

An integration brings another network into Aflos: its chats show up in
Aflos's Home and rail, and Aflos draws the messages, sign-in, calls and
settings for it. You write a separate program in any language. Aflos starts
it and talks to it over stdin and stdout, one JSON object per line. Nothing
is linked into Aflos, so a broken integration can't take Aflos down with it.

People install yours by pasting your GitHub link (or choosing your zip) in
Settings → Integrations. Before anything runs, Aflos shows them what it asks
for.

**Before you start:** build only what the network allows. Many services
forbid third-party clients on personal accounts (WhatsApp's and Discord's
terms do, which is why Aflos removed its own). People who install yours take
that risk, so say plainly in your README which terms apply.

## 1. Start from the template

[`template/python`](template/python) and [`template/rust`](template/rust)
hold Echo: a rail tile, a sign-in form that asks for a name, and one chat
that says back what you send. Both pass every check in the test harness.
Copy one out and rename it:

- **Python** (`echo.py`) needs nothing beyond the standard library. It runs
  where `python3` is installed.
- **Rust** (`src/main.rs`) uses the protocol's own types from
  [`crates/aflos-integration`](../../crates/aflos-integration/src/lib.rs),
  so the compiler catches a misspelled field. It builds to one file per
  platform.

## 2. How the conversation goes

Aflos writes **commands** to your stdin. Each has a `cmd` and an `id`:

```json
{"cmd": "send", "id": 7, "chat": "echo", "text": "hi"}
```

You write **events** to your stdout. Each has an `event`. Answer every
command with a `reply` carrying its `id`:

```json
{"event": "reply", "id": 7, "ok": true}
{"event": "reply", "id": 8, "ok": false, "error": "No such message."}
```

You can send anything else (new messages, a call ringing, someone typing)
whenever it happens. Flush after every line. Log to stderr, never stdout.

Ignore lines and fields you don't understand; Aflos does the same. That way
either side can be newer.

### The handshake

The first line is always `hello`:

```json
{"cmd": "hello", "id": 0, "protocol": 1, "aflos": "0.7.0",
 "data_dir": "…/integrations/org.example.echo/data",
 "files_dir": "…/integrations/org.example.echo/files",
 "granted": ["notifications"], "settings": {}}
```

- `data_dir` is yours to keep sign-ins and caches in. It lasts until the
  integration is removed.
- `files_dir` is where you and Aflos hand each other files.
- `granted` lists the permissions the person said yes to.

Answer with your own `hello`. It sets your rail tile, and it says which
building blocks you fill in (`supports`). **Aflos shows only what you list.**

```json
{"event": "hello", "protocol": 1, "name": "Echo",
 "tile": {"icon_svg": "<svg …>…</svg>", "tag": "ec", "color": "#3fa7d6"},
 "supports": {"sign_in": ["form"], "actions": ["send", "react"]}}
```

The tile is your icon at the top of the rail, so it has to meet a few rules:

- `icon_svg` is an SVG drawn in the tile's colour, so use
  `fill="currentColor"`.
- `tag` is the two or three letters shown on your chats.
- `color` is `#rrggbb`.

Answer `ping` with an `ok` reply within 10 s, or Aflos treats you as hung
and restarts you. On `quit`, finish writing and exit.

## 3. The building blocks

Each block below says what to list in `supports`, which commands you'll
get, and which events you send. The full list of fields is in
[`lib.rs`](../../crates/aflos-integration/src/lib.rs), with a comment on
each.

| Block | List in `supports` | You get | You send |
|---|---|---|---|
| Status dot | (always) | | `status`: `signed_out`, `connecting`, `online`, `offline` |
| Sign-in | `sign_in`: `form`, `code`, `qr`, `web` | `sign_in` (form values), `sign_in_code`, `sign_out` | `sign_in` with a `step`: `form`, `code`, `qr`, `web`, `failed` |
| Chat list | (always, once online) | | `chats`: every chat in `sections`, sent whole on any change |
| Messages | | `open` | `messages`: the open chat's latest, oldest first; each may carry `author_color` (`#rrggbb`, the name's colour), `emoji` (custom emoji in the text: `name` as written, `key` its picture) and `embeds` (link previews and cards: title, url, text, color, provider, author, footer, fields, image) |
| Aflos in the background | | `away` (`on`: true or false), on every change | nothing: hold read marks and show offline while away, if your network has them. Aflos ignores the answer |
| Sending | `actions`: `send`, `reply` | `send` | the new message in `messages` |
| Reactions, edits, deleting, forwarding | `react`, `edit`, `delete`, `delete_for_everyone`, `forward` | the matching command | the changed `messages` |
| Files | `send_files` (and the `files` permission) | `send_file`, `fetch` | `fetched` with the file's path in `files_dir` |
| Typing | `typing` | `typing` | `typing` |
| New chats | `search`, `start_chat`, `join_by_link` | those | `contacts`, then `show` for the chat it opened |
| Archive, delete chat | `archive`, `delete_chat` | those | `chats` |
| Member list | `members` | `members` | `members` |
| Notifications | (the `notifications` permission) | | `notify` |
| Calls | `calls`: `{"video": …, "screen": …}` | `call_start`, `call_accept`, `call_end`, `mute`, `camera`, `screen`, … | `call`, `video` frames (JPEG, base64) |
| Voice rooms | `calls`: `{"voice_rooms": true, "streams": …}` | `join`, `leave`, `deafen`, `watch` | `voice` |
| Search | `find_messages` | `find_messages` (`chat`, `query`, `everywhere`: every chat of its section) from the chat's Search button | `found` (`chat`, `query`, `hits`: `chat`, `chat_name`, `message`; `total`), newest first |
| Voice notes | `voice_notes` | `send_voice` (`chat`, `path`: an Ogg Opus file in its files folder, `duration_ms`, `waveform`: up to 256 loudness values 0-255), from the composer's mic button. Needs the Files permission | |
| One reaction back | `unreact` | `unreact` (`message`, `emoji`: the reaction as shown) when a reaction of ours is clicked; without it, `react` with an empty `emoji` | |
| Commands, buttons and forms | `interactions` | `commands` (`chat`) when a `/` is typed; `run_command` (`chat`, `command`, `options`: name and value pairs); `press` (`chat`, `message`, `component`, `values`: a menu's picks); `submit_form` (`form`: the form's `id`, `values`: field id and value pairs) | A message's `components`: rows of `kind` `button`, `link` or `select` (`id`, `label`, `style`, `url`, `disabled`, `placeholder`, `options`: `value`, `label`, `description`). `commands` (`chat`, `commands`: `id`, `name`, `description`, `app`, `options`: `name`, `description`, `kind`, `required`, `choices`). `form` (`id`, `title`, `fields`: `id`, `label`, `kind` `short`, `paragraph` or `choice`, `required`, `placeholder`, `value`, `choices`). Replies come as messages |
| Polls | `vote` | `vote` (`chat`, `message`, `answers`: every answer id picked, none to take it back) | A message's `poll`: `question`, `answers` (`id`, `text`, `votes`, `mine`), `multi`, `ends_ms`, `closed`; the chat's `messages` again after a vote |
| Pins | `pins` | `pins` (`chat`) from the chat's Pins button; `pin` (`chat`, `message`, `on`) from a message's Pin or the pane's Unpin | `pins` (`chat`, `messages`), newest pin first, also after each `pin` |
| Friends | `friends` | `friends` when its friends view opens; `friend` (`who`, `act`: `add` with a typed name, `accept`, `remove`, `block`), one at a time as the person clicks | `friends` (`friends`: `id`, `name`, `username`, `avatar`, `status`, `kind`: `friend`, `incoming`, `outgoing`, `blocked`), again whenever they change. Never add friends on your own or in bulk. Aflos keeps these apart from its own friends, which need both people to ask |
| Threads | `threads` | `threads` (`chat`) from the chat's Threads button; `create_thread` (`chat`, `name`, `text`) | `threads` (`chat`, `threads`: `id`, `name`, `detail`, `archived`; `forum` if they're posts that need a first message). A thread is a chat: `open`, `send` and the rest work on its `id`. After `create_thread`: `threads`, then `show` for the new one |
| Mentions | `suggest` | `suggest` (`chat`, `query`: the `@name` or `#channel` being typed) | `suggestions` (`chat`, `query`, `items`: `insert`, `label`, `detail`), best first. The integration turns an `insert` back into its own form when it's sent |
| Emoji and stickers | `emojis` | `emojis` (`chat`) when the picker opens; `send_sticker` (`chat`, `sticker`: its `id`) | `emojis`: `emoji` and `stickers`, each `id` (an emoji's token to type, a sticker's id), `name`, `key` (its picture), `section`, `usable` (false: shown dimmed). The integration sends the emoji's tokens in their own form |
| Older messages | `older` | `older` (`chat`, `before`: the oldest message shown), as the person scrolls up | `older`: the page before it, oldest first, and `more` if there's more |
| Profile cards | `profile` | `profile` (`who`, the `section` it was opened from), `note` | `profile`: name, pictures, bio, pronouns, roles, badges, what you share, your note (`null` if there are no notes) |
| Someone's volume | `person_volume` | `person_volume` (`who`, `percent` 0 to 200, `stream`), after hello and on every change | nothing: apply it to their voice (or stream) before mixing |
| Settings page | `settings`: switches, choices, text | `setting` | |

A few blocks need more than the table says:

- **Where chats show up.** A section with `"home": true` puts its chats in
  Aflos's Home, beside everyone's direct messages. Other sections each get
  their own rail tile, for a server or a "Groups" list.
- **Pictures and files.** These never go in a line. A message's `media` has
  a `key`. When Aflos wants the file it sends `fetch`, and you write it into
  `files_dir` and answer `fetched`.
- **Video tracks.** Name a voice room member's camera after their id, and
  their screen share `<id>:screen`. Aflos then labels those tiles with the
  person's name.

## 4. Permissions

Ask for what you use, in your manifest's `permissions`:
`microphone`, `camera`, `screen`, `notifications`, `files`. The person sees
the list before installing. Aflos hides the blocks you weren't granted. An
update that asks for more is shown again before it installs.

## 5. Test it

Run the harness against your program, as Aflos would run it:

```sh
aflos-integration-test python3 echo.py
aflos-integration-test ./target/release/echo
```

Download `aflos-integration-test-*` from any Aflos release (Linux and
Windows). Or build it from this repository:
`cargo build --release -p aflos-integration --features host --bin aflos-integration-test`.

It runs these checks, and exits 1 if one fails:

- the handshake, and that your tile meets the rules;
- ping;
- sign-in, for a form (QR and web sign-in need a person, so those are
  skipped);
- your chat list;
- sending, and reacting;
- your settings;
- quitting when asked.

## 6. Package and publish

Your program goes in a zip, one per platform, with `aflos-integration.toml`
at the zip's root:

```toml
id = "org.example.echo"        # reverse-DNS, yours, never changes
name = "Echo"
version = "0.1.0"
publisher = "Your name"
protocol = 1
permissions = ["notifications"]

[platforms.linux-x86_64]
asset = "echo-linux-x86_64.zip"
sha256 = "…"                   # the zip's SHA-256
program = "echo"               # inside the zip; marked runnable

[platforms.windows-x86_64]
asset = "echo-windows-x86_64.zip"
sha256 = "…"
program = "echo.exe"
```

The platform names are `linux-x86_64`, `linux-aarch64`, `windows-x86_64`
and so on. On Unix, mark the program runnable in the zip;
[`template/python/build_zip.py`](template/python/build_zip.py) shows how.

There are two ways to hand it out:

- **As a zip.** Anyone can install the zip itself with Settings →
  Integrations → Choose a zip. The `sha256` inside a zip can't be its own,
  so there it isn't checked.
- **On GitHub.** Make a release and attach each platform's zip, plus a copy
  of `aflos-integration.toml` with each zip's real `sha256`. People paste
  `https://github.com/you/your-integration`. Aflos takes the latest release,
  checks the zip against its checksum, and offers updates when you publish a
  newer `version`.

## When things go wrong

- **If yours exits**, Aflos restarts it a few times. After that it shows
  the error on its tile.
- **If yours makes Aflos itself close**, the next start names it and offers
  to turn it off or remove it.
- **From the sign-in screen**, people can remove integrations under
  Integrations.
- **`aflos --safe`** starts with every integration paused.

## Official integrations

Integrations Aflos makes and supports are signed by Aflos and marked
**Official** when installed. Aflos makes them only on networks' own
sanctioned APIs. Anything else is yours, and shows a warning that it wasn't
checked by Aflos.
