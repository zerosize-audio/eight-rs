//! File dialogs through rfd that can't take the host down on macOS.
//!
//! macOS draws the file panel in a process of its own. When that process doesn't answer, `openPanel`
//! blocks for about a minute and returns nil. That was seen on a slow cloud machine with an Intel CPU
//! and macOS 26, in a program without any plugin too. rfd panics on the nil, and a panic on the host's main queue ends the host.
//! So this asks for a panel first, and if there is none, has `osascript` show the dialog, which waits
//! for the panel for as long as it takes, and in a process of its own.
//!
//! Use [`open`] around the code that makes the rfd future: on macOS in the closure that goes to the
//! main queue. On other systems it only calls that code.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

pub type Pending<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// The dialog to show in place of rfd's.
#[derive(Clone, Debug)]
pub enum Ask {
    File { title: String },
    Files { title: String },
    Folder { title: String },
    Save { title: String, name: String },
}

/// The future of `make`, or without a panel that of the dialog `ask`. `picked` makes the same output
/// from the chosen paths; there are none if the dialog was cancelled or failed.
///
/// On macOS main thread only, and outside baseview's draw callback, like the rfd call itself.
#[cfg_attr(
    not(target_os = "macos"),
    allow(unused_variables, clippy::needless_pass_by_value)
)]
pub fn open<T: 'static>(
    make: impl FnOnce() -> Pending<T>,
    ask: Ask,
    picked: fn(Vec<PathBuf>) -> T,
) -> Pending<T> {
    #[cfg(target_os = "macos")]
    return mac::open(make, ask, picked);
    #[cfg(not(target_os = "macos"))]
    make()
}

/// True once a dialog had to fall back. It can take a while to appear then, so the editor may say so.
#[must_use]
pub fn is_slow() -> bool {
    #[cfg(target_os = "macos")]
    return mac::is_slow();
    #[cfg(not(target_os = "macos"))]
    false
}

#[cfg(target_os = "macos")]
mod mac {
    use std::future::Future;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::path::PathBuf;
    use std::pin::Pin;
    use std::process::Command;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::task::{Context, Poll, Waker};

    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    use super::{Ask, Pending};

    /// Set once macOS had no panel, so that the next dialog doesn't wait a minute for it again.
    static NO_PANEL: AtomicBool = AtomicBool::new(false);

    pub(super) fn open<T: 'static>(
        make: impl FnOnce() -> Pending<T>,
        ask: Ask,
        picked: fn(Vec<PathBuf>) -> T,
    ) -> Pending<T> {
        if !NO_PANEL.load(Ordering::Relaxed) && has_panel() {
            // The panel can still be missing when rfd asks for one itself.
            if let Ok(future) = catch_unwind(AssertUnwindSafe(make)) {
                return future;
            }
        }
        NO_PANEL.store(true, Ordering::Relaxed);
        let asked = Asked::start(ask);
        Box::pin(async move { picked(asked.await) })
    }

    pub(super) fn is_slow() -> bool {
        NO_PANEL.load(Ordering::Relaxed)
    }

    /// Whether macOS gives this process a file panel.
    fn has_panel() -> bool {
        // SAFETY: `+[NSOpenPanel openPanel]` takes nothing and returns an object or nil, and `open` is
        // called on the main thread.
        let panel: Option<Retained<AnyObject>> =
            unsafe { msg_send![class!(NSOpenPanel), openPanel] };
        panel.is_some()
    }

    #[derive(Default)]
    struct Answer {
        paths: Option<Vec<PathBuf>>,
        waker: Option<Waker>,
    }

    /// The answer of an `osascript` that is already running.
    struct Asked(Arc<Mutex<Answer>>);

    impl Asked {
        fn start(ask: Ask) -> Self {
            let answer = Arc::new(Mutex::new(Answer::default()));
            let to = Arc::clone(&answer);
            std::thread::spawn(move || {
                let paths = run(&ask).unwrap_or_else(|why| {
                    eprintln!("macOS showed no file dialog: {why}");
                    vec![]
                });
                let mut answer = to.lock().unwrap_or_else(PoisonError::into_inner);
                answer.paths = Some(paths);
                if let Some(waker) = answer.waker.take() {
                    waker.wake();
                }
            });
            Self(answer)
        }
    }

    impl Future for Asked {
        type Output = Vec<PathBuf>;

        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Vec<PathBuf>> {
            let mut answer = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(paths) = answer.paths.take() {
                return Poll::Ready(paths);
            }
            answer.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }

    fn run(ask: &Ask) -> Result<Vec<PathBuf>, String> {
        let (script, args) = match ask {
            Ask::File { title } => (
                "set picked to {choose file with prompt (item 1 of argv)}",
                vec![title],
            ),
            Ask::Files { title } => (
                "set picked to choose file with prompt (item 1 of argv) with multiple selections allowed",
                vec![title],
            ),
            Ask::Folder { title } => (
                "set picked to {choose folder with prompt (item 1 of argv)}",
                vec![title],
            ),
            Ask::Save { title, name } => (
                "set picked to {choose file name with prompt (item 1 of argv) default name (item 2 of argv)}",
                vec![title, name],
            ),
        };
        osascript(script, &args)
    }

    /// Run `script`, which sets `picked` to a list of files, and give their paths. The titles and names go
    /// in as arguments, never into the script's text.
    fn osascript(script: &str, args: &[&String]) -> Result<Vec<PathBuf>, String> {
        let lines = [
            "on run argv",
            "activate",
            script,
            "set out to \"\"",
            "repeat with one in picked",
            "set out to out & POSIX path of one & linefeed",
            "end repeat",
            "return out",
            "end run",
        ];
        let out = Command::new("/usr/bin/osascript")
            .args(lines.iter().flat_map(|line| ["-e", line]))
            .args(args)
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            let paths = String::from_utf8_lossy(&out.stdout);
            return Ok(paths
                .lines()
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
                .collect());
        }
        let why = String::from_utf8_lossy(&out.stderr);
        // -128: the user cancelled.
        if why.contains("(-128)") {
            Ok(vec![])
        } else {
            Err(why.trim().to_owned())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_paths_from_osascript_open_the_picked_files() {
            // macOS may spell the ü differently in the path it gives back, but it is the same file.
            let paths = ["ü \"1\"", "it's 2"].map(|name| {
                std::env::temp_dir().join(format!("mac-dialog {} {name}.bin", std::process::id()))
            });
            for path in &paths {
                std::fs::write(path, path.to_str().unwrap()).unwrap();
            }
            let args = paths
                .each_ref()
                .map(|path| path.to_str().unwrap().to_owned());
            let script = "set picked to {POSIX file (item 1 of argv), POSIX file (item 2 of argv)}";
            let picked = osascript(script, &[&args[0], &args[1]]).unwrap();
            let read: Vec<_> = picked
                .iter()
                .map(|p| std::fs::read_to_string(p).unwrap())
                .collect();
            for path in &paths {
                std::fs::remove_file(path).unwrap();
            }
            assert_eq!(read, args);
        }

        #[test]
        fn a_cancelled_dialog_picks_nothing_and_an_error_is_told() {
            assert_eq!(osascript("error number -128", &[]), Ok(vec![]));
            assert!(
                osascript("error \"no screen\"", &[])
                    .unwrap_err()
                    .contains("no screen")
            );
        }

        #[test]
        fn every_dialog_is_a_script_that_compiles() {
            // `osacompile` checks the text without showing anything.
            for ask in [
                "choose file with prompt \"a\" with multiple selections allowed",
                "choose folder with prompt \"a\"",
                "choose file name with prompt \"a\" default name \"b\"",
            ] {
                let to =
                    std::env::temp_dir().join(format!("mac-dialog-{}.scpt", std::process::id()));
                let ok = Command::new("/usr/bin/osacompile")
                    .arg("-o")
                    .arg(&to)
                    .args(["-e", ask])
                    .status();
                assert!(ok.unwrap().success(), "{ask}");
                let _ = std::fs::remove_file(to);
            }
        }

        #[test]
        fn a_missing_panel_gives_the_scripts_answer_and_no_panic() {
            NO_PANEL.store(true, Ordering::Relaxed);
            let title = "mac_dialog test".to_owned();
            let mut future = open(
                || panic!("rfd was asked"),
                Ask::Folder { title },
                |paths| paths.len(),
            );
            let mut cx = Context::from_waker(Waker::noop());
            std::thread::sleep(std::time::Duration::from_secs(5));
            assert!(
                future.as_mut().poll(&mut cx).is_pending(),
                "the dialog should be up"
            );
            // Ending the dialog's process counts as a failure, which picks nothing.
            Command::new("/usr/bin/pkill")
                .args(["-f", "mac_dialog test"])
                .status()
                .unwrap();
            for _ in 0..100 {
                if let Poll::Ready(picked) = future.as_mut().poll(&mut cx) {
                    assert_eq!(picked, 0);
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            panic!("no answer");
        }
    }
}
