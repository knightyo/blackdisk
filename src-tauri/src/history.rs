//! Keeps the folder sizes of earlier scans, to show what grew since then.

use crate::is_admin;
use scanner::Snapshot;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Storage::FileSystem::GetVolumeInformationW;
use windows_core::HSTRING;

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;

/// The earlier scans of one drive or folder.
#[derive(Clone)]
pub struct History {
    folder: PathBuf,
    /// Start of the file names
    key: String,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Tells two USB sticks apart that both get the letter E.
fn serial(root: &str) -> u32 {
    let Some(drive) = root.get(..2).filter(|d| d.ends_with(':')) else { return 0 };
    let mut serial = 0;
    // SAFETY: the target is valid for the whole call.
    let _ = unsafe { GetVolumeInformationW(&HSTRING::from(format!("{drive}\\")), None, Some(&mut serial), None, None, None) };
    serial
}

impl History {
    /// `fast` scans and those by an administrator see more, so they are only
    /// compared with their own kind.
    pub fn of(root: &str, fast: bool) -> Option<Self> {
        let folder = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("app.blackdisk.desktop").join("history");
        let path = root.trim_end_matches('\\').to_lowercase();
        let hash = path.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
        Some(Self { folder, key: format!("{hash:016x}-{:08x}-{}{}", serial(root), is_admin() as u8, fast as u8) })
    }

    fn file(&self, time: u64) -> PathBuf {
        self.folder.join(format!("{}-{time}.sizes", self.key))
    }

    /// When the earlier scans were, newest first.
    pub fn times(&self) -> Vec<u64> {
        let mut times: Vec<u64> = std::fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok()?.file_name().to_str()?.strip_prefix(&self.key)?.strip_prefix('-')?.strip_suffix(".sizes")?.parse().ok())
            .collect();
        times.sort_unstable_by(|a, b| b.cmp(a));
        times
    }

    pub fn load(&self, time: u64) -> Option<Snapshot> {
        Snapshot::from_bytes(std::fs::read(self.file(time)).ok()?)
    }

    pub fn save(&self, time: u64, snapshot: &Snapshot) {
        // Under another name first, so a crash can't leave half a file
        let (file, part) = (self.file(time), self.file(time).with_extension("part"));
        let written = std::fs::create_dir_all(&self.folder).and_then(|()| std::fs::write(&part, snapshot.bytes())).and_then(|()| std::fs::rename(&part, &file));
        if written.is_err() {
            let _ = std::fs::remove_file(part);
            return;
        }
        for old in outdated(&self.times()) {
            let _ = std::fs::remove_file(self.file(old));
        }
    }
}

/// Which of these times (newest first) are not needed anymore. The last two scans
/// stay, then the first of each day for a week and the first of each week for five.
fn outdated(times: &[u64]) -> Vec<u64> {
    let Some(&newest) = times.first() else { return Vec::new() };
    let slot = |t: u64| match newest - t {
        age if age < 7 * DAY => Some((0, t / DAY)),
        age if age < 35 * DAY => Some((1, t / (7 * DAY))),
        _ => None,
    };
    let first_in_slot = |i: usize| slot(times[i]).is_some_and(|s| times.get(i + 1).is_none_or(|&older| slot(older) != Some(s)));
    (2..times.len()).filter(|&i| !first_in_slot(i)).map(|i| times[i]).collect()
}

/// What to compare with when nothing was chosen: the last scan before today, more or
/// less, because one from a minute ago says little.
pub fn usual(times: &[u64], now: u64) -> Option<u64> {
    times.iter().copied().find(|t| now.saturating_sub(*t) >= 12 * HOUR).or(times.last().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_scans_make_room() {
        assert!(outdated(&[]).is_empty());
        // One scan every hour for 60 days, thinned out after each
        let mut kept: Vec<u64> = Vec::new();
        for hour in 0..60 * 24 {
            kept.insert(0, 20_000 * DAY + hour * HOUR);
            let old = outdated(&kept);
            kept.retain(|t| !old.contains(t));
        }
        assert!((11..=15).contains(&kept.len()), "{}", kept.len());
        let age: Vec<u64> = kept.iter().map(|t| (kept[0] - t) / HOUR).collect();
        assert_eq!(age[..2], [0, 1]);
        assert!(age.iter().any(|a| (24..48).contains(a)) && age.iter().any(|a| (24 * 7..24 * 15).contains(a)) && age.iter().any(|a| *a > 24 * 27), "{age:?}");
        assert!(age.iter().all(|a| *a < 24 * 35));
    }

    #[test]
    fn a_scan_from_just_now_is_not_the_usual_choice() {
        let now = 20_000 * DAY;
        assert_eq!(usual(&[now - 60, now - 20 * HOUR, now - 5 * DAY], now), Some(now - 20 * HOUR));
        assert_eq!(usual(&[now - 60, now - 2 * HOUR], now), Some(now - 2 * HOUR));
        assert_eq!(usual(&[], now), None);
    }

    #[test]
    fn scans_are_saved_and_found_again() {
        let folder = std::env::temp_dir().join(format!("blackdisk-history-{}", std::process::id()));
        let history = History { folder: folder.clone(), key: "k".into() };
        let other = History { folder: folder.clone(), key: "other".into() };
        assert!(history.times().is_empty() && history.load(5).is_none());
        let empty = || Snapshot::from_bytes([&b"STGSIZE1"[..], &7u64.to_le_bytes()].concat()).unwrap();
        for time in [100 * DAY, 101 * DAY, 101 * DAY + 5] {
            history.save(time, &empty());
        }
        other.save(3, &empty());
        assert_eq!(history.times(), [101 * DAY + 5, 101 * DAY, 100 * DAY]);
        assert_eq!(history.load(100 * DAY).unwrap().total(), 7);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 4, "no half files left");
        std::fs::remove_dir_all(folder).unwrap();
    }
}