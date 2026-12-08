//! Global keys (N3): a mute key and the push-to-talk key, working while
//! Aflos is in the background. Windows: a low-level keyboard hook, which
//! only looks for the two keys and never keeps them from other apps.
//! Linux: the desktop's GlobalShortcuts portal (the desktop asks once, and
//! the person can bind other keys there). Inside Aflos the keys always work.
//! No key is ever logged or stored but the two chosen.

use super::*;

/// Which of the two keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Which {
    Mute,
    Ptt,
}

/// Push-to-talk's key before one was chosen (as before: Right Ctrl).
pub(crate) const DEFAULT_PTT: &str = "RightControl";

#[derive(Debug, Clone)]
pub(crate) enum Msg {
    /// A key went down or up: from the window (`false`) or the global source (`true`).
    Key { name: String, down: bool, global: bool },
    /// The global source is working (or stopped).
    Global(bool),
    /// Settings: wait for the next key for this one; `None` stops waiting.
    Capture(Option<Which>),
    Clear(Which),
}

/// A key's name as kept in config.toml: `Ctrl+Shift+M`, `F13`, `RightControl`.
pub(crate) fn name(key: &keyboard::Key, location: keyboard::Location, modifiers: keyboard::Modifiers) -> Option<String> {
    use keyboard::key::Named;
    let base = match key {
        keyboard::Key::Named(n @ (Named::Control | Named::Shift | Named::Alt)) => {
            let side = if location == keyboard::Location::Right { "Right" } else { "Left" };
            return Some(format!("{side}{n:?}"));
        }
        keyboard::Key::Named(n) => format!("{n:?}"),
        keyboard::Key::Character(c) => c.to_uppercase(),
        keyboard::Key::Unidentified => return None,
    };
    let mut out = String::new();
    for (on, m) in [(modifiers.control(), "Ctrl+"), (modifiers.alt(), "Alt+"), (modifiers.shift(), "Shift+")] {
        if on {
            out.push_str(m);
        }
    }
    out.push_str(&base);
    Some(out)
}

pub(crate) fn update(state: &mut App, msg: Msg) -> Task<Message> {
    let keys = &mut state.mesh.keys;
    match msg {
        Msg::Capture(which) => keys.capturing = which,
        Msg::Clear(which) => {
            match which {
                Which::Mute => keys.mute = None,
                Which::Ptt => keys.ptt = DEFAULT_PTT.to_string(),
            }
            save(keys);
        }
        Msg::Global(on) => keys.global = on,
        Msg::Key { name, down, global } => {
            if let Some(which) = keys.capturing.filter(|_| down && !global) {
                // Esc gives up instead of becoming the key.
                if name != "Escape" {
                    match which {
                        Which::Mute => keys.mute = Some(name),
                        Which::Ptt => keys.ptt = name,
                    }
                    save(keys);
                }
                keys.capturing = None;
                return Task::none();
            }
            if name == keys.ptt {
                return ptt(state, down);
            }
            // The global source sees the key in Aflos too: once is enough.
            if keys.mute.as_deref() == Some(name.as_str()) && down && (global || !keys.global) {
                return toggle_mute(state);
            }
        }
    }
    Task::none()
}

fn save(keys: &Keys) {
    let (mute, ptt) = (keys.mute.clone(), keys.ptt.clone());
    persist(|c| {
        c.mute_key = mute;
        c.ptt_key = Some(ptt);
    });
}

/// Mutes or unmutes whichever call is on: Aflos's, an integration's, Matrix's.
fn toggle_mute(state: &mut App) -> Task<Message> {
    if state.mesh.call.is_some() {
        return mesh_calls::update(state, mesh_calls::Msg::Mute);
    }
    if let Some(network) = integration_call(state) {
        integrations::calls::act(state, network, integrations::calls::CallAct::Mute);
        return Task::none();
    }
    super::update(state, Message::ToggleMute)
}

/// Push-to-talk: Aflos calls in their engine; an integration's call by
/// unmuting while the key's held.
fn ptt(state: &mut App, down: bool) -> Task<Message> {
    if state.mesh.ptt {
        if let Some(network) = integration_call(state) {
            state.integrations.send(network, aflos_integration::Cmd::Mute { on: !down });
        }
    }
    mesh_calls::update(state, mesh_calls::Msg::Ptt(down))
}

/// The integration with a call or voice room on, if any.
fn integration_call(state: &App) -> Option<Network> {
    state.integrations.ready().find(|(_, l, _)| l.call.is_some() || l.voice.connected).map(|(_, _, n)| n)
}

/// The keys, as `mesh_ui::Mesh` keeps them.
#[derive(Debug, Clone)]
pub(crate) struct Keys {
    pub mute: Option<String>,
    pub ptt: String,
    pub capturing: Option<Which>,
    /// The global source is up, so the window's own key events only fill in.
    pub global: bool,
}

impl Default for Keys {
    fn default() -> Self {
        Keys { mute: None, ptt: DEFAULT_PTT.to_string(), capturing: None, global: false }
    }
}

/// The global source for these two keys, while there's one to watch.
pub(crate) fn subscription(keys: &Keys) -> Subscription<Message> {
    let wanted = (keys.mute.clone(), keys.ptt.clone());
    Subscription::run_with(wanted, |(mute, ptt)| global(mute.clone(), ptt.clone())).map(Message::Keys)
}

fn global(mute: Option<String>, ptt: String) -> impl iced::futures::Stream<Item = Msg> + use<> {
    iced::stream::channel(16, async move |mut out: iced::futures::channel::mpsc::Sender<Msg>| {
        let names: Vec<String> = mute.into_iter().chain([ptt]).collect();
        sys::watch(names, &mut out).await;
        let _ = iced::futures::SinkExt::send(&mut out, Msg::Global(false)).await;
        std::future::pending::<()>().await
    })
}

#[cfg(windows)]
mod sys {
    //! A low-level keyboard hook on its own thread: it passes every key on,
    //! and reports only the chosen ones' presses and releases.
    use super::Msg;
    use iced::futures::{SinkExt as _, channel::mpsc::Sender};
    use std::sync::Mutex;
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, KBDLLHOOKSTRUCT, MSG, SetWindowsHookExW, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP,
        WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    /// (name, its key code, its modifiers' codes, down now), and where to say so.
    type Watched = (Vec<(String, u16, Vec<u16>, bool)>, Option<tokio::sync::mpsc::UnboundedSender<(String, bool)>>);
    static WATCHED: Mutex<Watched> = Mutex::new((Vec::new(), None));
    static STARTED: std::sync::Once = std::sync::Once::new();

    pub async fn watch(names: Vec<String>, out: &mut Sender<Msg>) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let keys: Vec<_> = names.iter().filter_map(|n| code(n).map(|(k, m)| (n.clone(), k, m, false))).collect();
        *WATCHED.lock().unwrap() = (keys, Some(tx));
        STARTED.call_once(|| {
            std::thread::spawn(|| unsafe {
                if SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), std::ptr::null_mut(), 0).is_null() {
                    return;
                }
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
            });
        });
        let _ = out.send(Msg::Global(true)).await;
        while let Some((name, down)) = rx.recv().await {
            if out.send(Msg::Key { name, down, global: true }).await.is_err() {
                break;
            }
        }
    }

    unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 {
            let vk = unsafe { (*(lparam as *const KBDLLHOOKSTRUCT)).vkCode } as u16;
            let down = matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let up = matches!(wparam as u32, WM_KEYUP | WM_SYSKEYUP);
            if let Ok(mut w) = WATCHED.try_lock() {
                let (keys, tx) = &mut *w;
                for (name, key, mods, held) in keys.iter_mut() {
                    let mods_held = mods.iter().all(|m| unsafe { GetAsyncKeyState(*m as i32) } < 0);
                    // Repeats while held are one press.
                    if *key == vk && ((down && !*held && mods_held) || (up && *held)) {
                        *held = down;
                        if let Some(tx) = tx {
                            let _ = tx.send((name.clone(), down));
                        }
                    }
                }
            }
        }
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }

    /// A key name's virtual-key code and its modifiers' (None for one we can't watch).
    fn code(name: &str) -> Option<(u16, Vec<u16>)> {
        let mut parts: Vec<&str> = name.split('+').collect();
        let key = parts.pop()?;
        let mods = parts
            .iter()
            .map(|m| match *m {
                "Ctrl" => Some(0x11),
                "Alt" => Some(0x12),
                "Shift" => Some(0x10),
                _ => None,
            })
            .collect::<Option<Vec<u16>>>()?;
        let vk = match key {
            k if k.len() == 1 && k.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) => k.as_bytes()[0] as u16,
            k if k.starts_with('F') && k[1..].parse::<u16>().is_ok_and(|n| (1..=24).contains(&n)) => 0x6F + k[1..].parse::<u16>().ok()?,
            "LeftControl" => 0xA2,
            "RightControl" => 0xA3,
            "LeftShift" => 0xA0,
            "RightShift" => 0xA1,
            "LeftAlt" => 0xA4,
            "RightAlt" => 0xA5,
            "Space" => 0x20,
            "Pause" => 0x13,
            "CapsLock" => 0x14,
            "ScrollLock" => 0x91,
            "Insert" => 0x2D,
            "Delete" => 0x2E,
            "Home" => 0x24,
            "End" => 0x23,
            "PageUp" => 0x21,
            "PageDown" => 0x22,
            "`" => 0xC0,
            _ => return None,
        };
        Some((vk, mods))
    }
}

#[cfg(target_os = "linux")]
mod sys {
    //! The desktop's GlobalShortcuts portal: it binds the two keys (asking
    //! the person once) and says when each goes down and up.
    use super::Msg;
    use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
    use iced::futures::{SinkExt as _, StreamExt as _, channel::mpsc::Sender};

    pub async fn watch(names: Vec<String>, out: &mut Sender<Msg>) {
        if let Err(e) = run(names, out).await {
            tracing::warn!("global keys: no GlobalShortcuts portal ({e}); the keys work inside Aflos only");
        }
    }

    async fn run(names: Vec<String>, out: &mut Sender<Msg>) -> ashpd::Result<()> {
        let portal = GlobalShortcuts::new().await?;
        let session = portal.create_session().await?;
        let shortcuts: Vec<NewShortcut> = names
            .iter()
            .enumerate()
            .map(|(i, n)| NewShortcut::new(format!("key{i}"), describe(i, names.len())).preferred_trigger(trigger(n).as_str()))
            .collect();
        portal.bind_shortcuts(&session, &shortcuts, None).await?.response()?;
        let _ = out.send(Msg::Global(true)).await;
        let on = portal.receive_activated().await?.map(|a| (a.shortcut_id().to_owned(), true));
        let off = portal.receive_deactivated().await?.map(|a| (a.shortcut_id().to_owned(), false));
        let mut both = std::pin::pin!(iced::futures::stream::select(on, off));
        while let Some((id, down)) = both.next().await {
            let Some(name) = id.strip_prefix("key").and_then(|i| i.parse::<usize>().ok()).and_then(|i| names.get(i)) else {
                continue;
            };
            if out.send(Msg::Key { name: name.clone(), down, global: true }).await.is_err() {
                break;
            }
        }
        Ok(())
    }

    /// The first of two is the mute key (`names` puts it first when set).
    fn describe(i: usize, n: usize) -> &'static str {
        if n == 2 && i == 0 { "Mute or unmute in calls" } else { "Push to talk in calls" }
    }

    /// A key name in the shortcuts spec's form: `CTRL+SHIFT+m`, `Control_R`.
    fn trigger(name: &str) -> String {
        let mut parts: Vec<&str> = name.split('+').collect();
        let key = parts.pop().unwrap_or_default();
        let key = match key {
            "RightControl" => "Control_R".to_string(),
            "LeftControl" => "Control_L".to_string(),
            "RightShift" => "Shift_R".to_string(),
            "LeftShift" => "Shift_L".to_string(),
            "RightAlt" => "Alt_R".to_string(),
            "LeftAlt" => "Alt_L".to_string(),
            "Space" => "space".to_string(),
            k if k.len() == 1 => k.to_lowercase(),
            k => k.to_string(),
        };
        parts.iter().map(|m| format!("{}+", m.to_uppercase())).collect::<String>() + key.as_str()
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod sys {
    pub async fn watch(_: Vec<String>, _: &mut iced::futures::channel::mpsc::Sender<super::Msg>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_keys_with_their_modifiers() {
        let m = keyboard::Key::Character("m".into());
        let ctrl_shift = keyboard::Modifiers::CTRL | keyboard::Modifiers::SHIFT;
        assert_eq!(name(&m, keyboard::Location::Standard, ctrl_shift).as_deref(), Some("Ctrl+Shift+M"));
        let ctrl = keyboard::Key::Named(keyboard::key::Named::Control);
        assert_eq!(name(&ctrl, keyboard::Location::Right, keyboard::Modifiers::CTRL).as_deref(), Some(DEFAULT_PTT));
    }
}

/// Settings: the two keys, each with Change (then press a key) and Clear.
pub(crate) fn settings<'a>(keys: &Keys, p: &'a theme::Palette) -> Element<'a, Message> {
    let line = |label: &'static str, which: Which, now: Option<&str>| {
        let shown = if keys.capturing == Some(which) {
            "press a key… (Esc to cancel)".to_string()
        } else {
            now.unwrap_or("none").to_string()
        };
        iced::widget::row![
            text(label).size(13).width(150),
            ui::mono(shown, 12.0, p.text_bright()).width(220),
            button(text("Change").size(12)).on_press(Message::Keys(Msg::Capture(Some(which)))).padding([2, 8]).style(flat_button_style(p)),
            button(text(if which == Which::Ptt { "Reset" } else { "Clear" }).size(12))
                .on_press(Message::Keys(Msg::Clear(which)))
                .padding([2, 8])
                .style(flat_button_style(p)),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center)
    };
    let note = if keys.global {
        "Both keys work while Aflos is in the background."
    } else if cfg!(target_os = "linux") {
        "Both keys work inside Aflos; in the background once your desktop's global shortcuts allow it."
    } else {
        "Both keys work inside Aflos."
    };
    iced::widget::column![
        line("Mute key", Which::Mute, keys.mute.as_deref()),
        line("Push-to-talk key", Which::Ptt, Some(&keys.ptt)),
        ui::mono(note, 11.0, p.text_muted()),
    ]
    .spacing(6)
    .into()
}
