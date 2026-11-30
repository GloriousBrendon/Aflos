//! When an integration breaks Aflos (PLAN-integrations Task 12b, spec T8 to
//! T10): while Aflos handles anything from one, it notes which; a crash in
//! that moment writes its name down, and the next start asks about it before
//! it runs. Start-up crashes nobody can name bring a safe start.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// The integration being handled right now, if any.
static HANDLING: Mutex<Option<String>> = Mutex::new(None);

/// Where the crash note goes (set once at start).
static NOTE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Holds the "handling" note for one integration until dropped (nesting
/// puts the outer one back).
pub(crate) struct Handling(Option<String>);

pub(crate) fn handling(id: &str) -> Handling {
    let mut now = HANDLING.lock().unwrap_or_else(|e| e.into_inner());
    Handling(now.replace(id.to_owned()))
}

impl Drop for Handling {
    fn drop(&mut self) {
        *HANDLING.lock().unwrap_or_else(|e| e.into_inner()) = self.0.take();
    }
}

/// The crash note's file in `dir` (`<data>/integrations`).
fn crashed_file(dir: &Path) -> PathBuf {
    dir.join("crashed")
}

fn starting_file(dir: &Path) -> PathBuf {
    dir.join("starting")
}

/// Writes down the integration being handled, if any (what the panic hook
/// does; a crash elsewhere writes nothing).
pub(crate) fn record_panic(dir: &Path) {
    let id = HANDLING.try_lock().ok().and_then(|g| g.clone());
    if let Some(id) = id {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(crashed_file(dir), id);
    }
}

/// Chains a panic hook that writes the crash note, then does what Rust
/// would have done.
pub(crate) fn install_hook(dir: PathBuf) {
    *NOTE.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir);
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(dir) = NOTE.try_lock().ok().and_then(|g| g.clone()) {
            record_panic(&dir);
        }
        default(info);
    }));
}

/// How this start should go.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct StartUp {
    /// The integration Aflos was handling when it last crashed: asked about
    /// before it runs.
    pub crashed: Option<String>,
    /// Integrations start paused (two unnamed start-up crashes, or `--safe`).
    pub safe: bool,
}

/// Reads (and clears) the crash note, and counts this start: one that
/// hasn't been declared fine ([`started_fine`]) by the next counts as a
/// start-up crash.
pub(crate) fn on_start(dir: &Path, asked_safe: bool) -> StartUp {
    let crashed = std::fs::read_to_string(crashed_file(dir))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let _ = std::fs::remove_file(crashed_file(dir));
    let unfinished: u32 = std::fs::read_to_string(starting_file(dir))
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(starting_file(dir), (unfinished + 1).to_string());
    // A named crash is asked about instead; two unnamed ones in a row, safe.
    let safe = asked_safe || (crashed.is_none() && unfinished >= 2);
    StartUp { crashed, safe }
}

/// Aflos has run long enough after starting: not a start-up crash.
pub(crate) fn started_fine(dir: &Path) {
    let _ = std::fs::remove_file(starting_file(dir));
}

/// How long after starting Aflos counts as having started fine.
pub(crate) const STEADY: Duration = Duration::from_secs(30);

#[cfg(test)]
mod tests {
    use super::*;

    /// The note is one for the whole process: these take turns.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aflos-rescue-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_crash_while_handling_one_names_it_on_the_next_start() {
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("named");
        {
            let _h = handling("org.example.bad");
            // What the panic hook does, as the panic happens.
            record_panic(&dir);
        }
        let start = on_start(&dir, false);
        assert_eq!(start.crashed.as_deref(), Some("org.example.bad"));
        assert!(
            !start.safe,
            "a named crash is asked about, not a safe start"
        );
        // Asked once: the start after doesn't ask again.
        started_fine(&dir);
        assert_eq!(on_start(&dir, false).crashed, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_crash_while_handling_nothing_names_nothing() {
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("unnamed");
        record_panic(&dir);
        assert_eq!(on_start(&dir, false).crashed, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nesting_puts_the_outer_one_back() {
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("nest");
        let outer = handling("org.example.outer");
        drop(handling("org.example.inner"));
        record_panic(&dir);
        drop(outer);
        assert_eq!(
            on_start(&dir, false).crashed.as_deref(),
            Some("org.example.outer")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_unnamed_start_up_crashes_bring_a_safe_start() {
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("safe");
        assert!(!on_start(&dir, false).safe); // first start: crashes before it's fine
        assert!(!on_start(&dir, false).safe); // second start: crashes too
        assert!(on_start(&dir, false).safe, "the third start is safe");
        started_fine(&dir);
        assert!(
            !on_start(&dir, false).safe,
            "once it ran fine, the count starts over"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn asking_for_safe_is_safe() {
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp("asked");
        assert!(on_start(&dir, true).safe);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
