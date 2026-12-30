//! The fast scan on Linux needs rights the app doesn't have. A second copy of the app,
//! without a window, gets them after you typed your password. All it can do is read the
//! list of files on a drive and send it here. Then it's gone.

use scanner::{Progress, Tree};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio, exit};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::time::Duration;

const FLAG: &str = "--read-drive";

/// Whether to ask for the password. Not again after a no, until you want it yourself.
static ANSWER: AtomicU8 = AtomicU8::new(ASK);
const ASK: u8 = 0;
const NO: u8 = 1;
/// It can't work on this computer, so there is nothing to offer
const NEVER: u8 = 2;

pub fn was_refused() -> bool {
    ANSWER.load(Relaxed) == NO
}

pub fn ask_again() {
    let _ = ANSWER.compare_exchange(NO, ASK, Relaxed, Relaxed);
}

/// Runs before anything else. Doesn't come back in the copy that reads the drive.
pub fn take_over() {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some(FLAG) {
        exit(args.next().map_or(2, |root| serve(&root)));
    }
    // Older systems don't look at what the permission is for, so it is checked here too:
    // it is only for reading the list, never for the whole app
    if std::env::var_os("PKEXEC_UID").is_some() {
        exit(5);
    }
}

fn serve(root: &str) -> i32 {
    // Nobody is waiting anymore when this ends, also when the app crashed
    std::thread::spawn(|| {
        let mut some = [0; 16];
        while std::io::stdin().read(&mut some).is_ok_and(|n| n > 0) {}
        exit(4);
    });
    let progress = Progress::default();
    let mut out = std::io::BufWriter::with_capacity(1 << 16, std::io::stdout().lock());
    let sent = std::thread::scope(|s| {
        let scan = s.spawn(|| scanner::scan_fast(root, &progress));
        let mut told = std::time::Instant::now();
        while !scan.is_finished() {
            if told.elapsed() > Duration::from_millis(80) {
                told = std::time::Instant::now();
                let _ = scanner::send_progress(&mut out, &progress);
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        let tree = scan.join().ok().flatten()?;
        scanner::send(&mut out, &tree).and_then(|()| out.flush()).ok()
    });
    if sent.is_some() { 0 } else { 3 }
}

/// What to start as administrator. The files in a running AppImage can only be read by
/// you, so then it is the AppImage itself.
fn myself() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_absolute() && p.is_file()).or_else(|| std::env::current_exe().ok())
}

/// The fast way for a whole drive. `None` when it isn't possible or allowed.
pub fn scan(root: &str, progress: &Progress) -> Option<Tree> {
    // Maybe there are enough rights already
    if let Some(tree) = scanner::scan_fast(root, progress) {
        return Some(tree);
    }
    if ANSWER.load(Relaxed) != ASK || progress.cancel.load(Relaxed) || !scanner::is_fast(root) {
        return None;
    }
    let mut ask = Command::new("pkexec");
    ask.arg("--disable-internal-agent").arg(myself()?).arg(FLAG).arg(root);
    let (tree, code) = fetch(ask, progress);
    if tree.is_none() && !progress.cancel.load(Relaxed) {
        // 126: closed the question. 127: not allowed, or nothing here that can ask
        ANSWER.store(if matches!(code, Some(126 | 127)) { NO } else { NEVER }, Relaxed);
    }
    tree
}

/// Starts the other copy and takes what it sends. Also returns how it ended.
fn fetch(mut command: Command, progress: &Progress) -> (Option<Tree>, Option<i32>) {
    let Ok(mut child) = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { return (None, None) };
    let (line, mut from, id) = (child.stdin.take(), child.stdout.take(), child.id() as i32);
    let done = AtomicBool::new(false);
    let tree = std::thread::scope(|s| {
        s.spawn(|| {
            let line = line;
            while !done.load(Relaxed) {
                if progress.cancel.load(Relaxed) {
                    // Takes the question for the password away. Once it has more rights
                    // than we do it can't be stopped, but it stops when the line is cut
                    // SAFETY: two numbers, and this child isn't waited for yet.
                    unsafe { libc::kill(id, libc::SIGTERM) };
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            drop(line);
        });
        let tree = from.as_mut().and_then(|from| scanner::receive(from, progress));
        done.store(true, Relaxed);
        tree
    });
    drop(from);
    (tree, child.wait().ok().and_then(|s| s.code()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(script: &str) -> Command {
        let mut c = Command::new("sh");
        c.args(["-c", script]);
        c
    }

    #[test]
    fn a_no_is_just_a_no() {
        let quiet = Progress::default();
        for code in [126, 127, 3, 0] {
            let (tree, end) = fetch(shell(&format!("echo something else; exit {code}")), &quiet);
            assert!(tree.is_none() && end == Some(code));
        }
        assert!(fetch(Command::new("/there/is/no/such/program"), &quiet).1.is_none());
    }

    #[test]
    fn stopping_the_scan_stops_the_other_copy() {
        let stop = Progress::default();
        let start = std::time::Instant::now();
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(200));
                stop.cancel.store(true, Relaxed);
            });
            // One that can't be stopped, but notices that nobody listens
            assert!(fetch(shell("trap '' TERM; cat > /dev/null"), &stop).0.is_none());
        });
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}
