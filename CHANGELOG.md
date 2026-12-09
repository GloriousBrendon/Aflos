# Changelog

## 0.7.0

- **WhatsApp and Discord are no longer built in.** Signing in to personal
  WhatsApp and Discord accounts from another app is against their terms of
  service, so they were removed (`aflos-wa`, `aflos-dc`, `aflos-media`); the
  code stays in this repository's history. If you used them, Aflos says so
  once and leaves their old folders as they were. Matrix, and Matrix bridges
  such as mautrix-discord, keep working.
- **Integrations.** Other networks plug in as integrations: install one in
  Settings → Integrations from a GitHub link or a zip. Aflos shows what it
  asks for first, checks it, asks again when an update wants more, and marks
  the ones Aflos signs as Official. If one makes Aflos close, the next start
  names it and offers to remove it, also from the sign-in screen.
- The `discord_native_wrapper` setting is gone with the Discord helper.
- **Video in Aflos calls.** Share your camera or a screen (with its sound),
  and choose whose video to watch. A soundboard plays clips into the call;
  manage them from the call bar.
- **Motion.** Dialogs pop in, pane borders fade to the accent, spaces
  slide, side panes grow, and new messages, toasts and images fade in, on
  every desktop. Under Hyprland it follows your `animations {}` timings.
  Settings → Rice → Motion turns it off, along with every animation frame.
- **Feedback you can see.** Successes, warnings and errors show as toasts
  anywhere in the app, instead of a status line only some screens showed.
  Buttons have hover, pressed and disabled states, and icons have tooltips.
- Dialogs no longer let clicks through to the window behind them, and Esc
  closes every one of them.
- Clicking a button or field inside a pane now focuses that pane.
- Messages from one person start a new group after a 5-minute pause, and a
  failed load shows in the chat with Retry.
- An integration's state reads the same everywhere: connected,
  connecting…, offline, sign in needed or turned off.

## 0.6.7

- Signing in to Discord shows its QR code under the email and password
  form, for when Discord wants a captcha for the password. Scan it with
  the Discord app on your phone.
- If Discord refuses a scanned code, Aflos says why instead of quietly
  showing a new one.

## 0.6.6

- With Aflos in the background, the open WhatsApp chat keeps showing new
  messages. They stay unread (no blue ticks) and you show offline until
  you're back, as before.
- The background animation keeps running while Aflos isn't in front. It
  still pauses while the window is minimised or being dragged.
- Unlocking says which username it wants: your identity's, the same on
  all your devices, not the name you gave a linked device. Linking says
  so too when you pick that device's password.
- Locked out of a device? The unlock screen has **Start over on this
  device**: it deletes the identity from that device with no password, so
  you can link it again or make a new one.
- Uninstalling removes everything Aflos keeps on the device: your
  identity, accounts, chats and settings, not only the program. Updates
  keep them. On Linux that's `install-linux.sh --uninstall`.
- Releases no longer carry copies under Mesh's old name. Mesh 0.3.1
  can't update itself any more: install Aflos over it by hand.

## 0.6.5

- Discord chats take files: pick, paste or drop a file and it sends,
  with what you typed as its message. Discord's own size limit applies
  (10 MB without Nitro); a file over it says so.

## 0.6.4

- Your picture at the bottom left is the one you saved in your Aflos
  profile (else your Matrix one), and updates when you save.
- The profile editor's Publish button is now Save, and the profile
  screens' blue buttons are readable.
- Fixed: after scrolling with the wheel, a message's hover bar showed
  beside the message below it.
- Calls: "Bigger video" makes the call's video fill the chat area;
  "Smaller video" puts it back.
- Fixed: a friend's WhatsApp video kept disappearing when their picture
  was still or their connection weak.

## 0.6.3

- Chat bubbles are as wide as what's in them (up to 560 px) instead of
  stretching across the whole chat.
- Your picture and name at the bottom left open your profile's editor.
  Before, there was no way to reach your own profile.

## 0.6.2

- Voice quality for Aflos calls (Settings, Voice & audio): Low, Standard,
  High or Studio (16 to 128 kb/s), with what a call of five sends.
- Your own voice plugins, for enthusiasts (Voice & audio → Advanced:
  plugins): VST3 and CLAP effects after echo cancellation and noise
  suppression, in the order you set, with their own editor windows (Linux)
  and parameter sliders while the mic test or a call runs; each one's
  settings are kept. The built-in tools stay on either way, nothing extra
  runs without plugins, and a plugin that crashes or is too slow is
  bypassed at once, so your voice keeps going.
- Discord camera and screen share settings: resolution, frame rate and
  bitrate, within what your Discord account allows (without Nitro, screen
  share stays at 720p 30 fps).

## 0.6.1

The first release with everything below. (0.6.0 was tagged by mistake
before its last change and never released.)

- Friends are consent first: no more friend requests. Give someone your
  code (or ID) and use theirs; you're friends once both of you have added
  the other. Adding someone shows them nothing. In a Space, Add friend is
  on each member's row. Requests sent before 0.6.0 are dropped unanswered.
- Fixed: someone you'd added could show as your friend after you shared
  a Space, before they'd added you back.
- Chat bubbles: the time and ticks sit beside each other, and the hover
  bar sits beside the bubble instead of over it.
- Profiles you can rice, MySpace style, free for everyone: an avatar, a
  banner, a background, a bio, links, a gallery of up to 12 pictures, a
  profile song and a status, in the order you set, in your own colors
  (Follow my rice takes Aflos's current ones). Friends → Your profile edits
  it, with a live preview; Publish sends it. Only your friends get it.
- A Top 8: ask a friend from their profile; they show only once they say
  yes (Friends → Pending), and they can stop it whenever they like.
  Viewers see the name they gave and their avatar, never their ID.
- Friends' avatars in the Friends list, chats, DM headers and calls.
- Space cards: a name, a still avatar and one line for each Space, which is
  all members who aren't your friends see. An owner or admin can hide a
  member's avatar or line.
- A friend's pictures and song are checked by a capped decoder before
  they're shown; anything too big or damaged shows as a placeholder. Links
  open only after you confirm, and nothing is fetched from the internet.
- Autoplay profile songs (Settings, Sounds), off by default.

## 0.5.3

- Log out (Your ID): locks your account on this device; your username and
  password open it again. If "Keep unlocked" was on, it's turned off.
- Remove from this device (Your ID): deletes this device's copy of your
  account, after your password and a second press. If it's your only
  device, a warning says the account is gone for good without a backup.

## 0.5.2

- Calls sound better: echo cancellation (no more hearing yourself through
  someone's speakers), automatic gain (quiet mics brought up to a normal
  level), and noise suppression, each with a switch in Settings, Voice &
  audio.
- Input sensitivity: Automatic, or set your own over a live level meter.
- Test my mic, and Test and hear myself, before a call.
- Output volume, and each person's own volume, in calls.
- A call that falls behind (a busy or briefly frozen PC) catches up
  instead of going quiet until the other person pauses.

## 0.5.1

- A quiet microphone is heard in Aflos calls: 0.5.0's voice gate cut off
  speech below a fixed level, however clearly you spoke.
- Input volume for Aflos calls (Settings, Voice & audio), 0 to 200%,
  changed live during a call.
- WhatsApp: a friend's chat is no longer shown as your chat with yourself
  after you write to them.

## 0.5.0

- Only friends get a direct connection to you. Everyone else, including
  people you share a Space with, reaches you only through a relay and can't
  learn your IP address. Friends on 0.4.x stay relayed until they update.
- Hide my IP (Settings, Privacy & E2EE): everyone, friends too, reaches
  you through a relay.
- The status line, a call and a DM's header say whether you're connected
  directly or through a relay.
- A Space's owner can allow direct connections between members who are
  friends.
- Report a member to the Space's owner, with a reason and their recent
  messages. Reports go to the owner only, never to Aflos.
- Aflos is for people 18 and over (TERMS.md).

## 0.4.1

- The built-in seed is now reached only through a relay. 0.4.0 can't reach
  it after the homelab change, so update.

## 0.4.0

- Mesh is now Aflos: new name, icons and installers. Your data moves over
  by itself on first start.
