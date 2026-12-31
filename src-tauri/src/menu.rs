//! "Open in Blackdisk" when a folder or drive is right-clicked in Explorer.

use crate::registry::{Root, forget_key, save, text};

const PLACES: [&str; 2] = [r"Software\Classes\Directory\shell\Blackdisk", r"Software\Classes\Drive\shell\Blackdisk"];
/// Remembers that someone turned it off, so it stays off
const SETTINGS: &str = r"Software\Blackdisk\Settings";
const NAME: &str = "RightClick";

fn line() -> Option<(String, String)> {
    let exe = std::env::current_exe().ok()?.to_str()?.to_string();
    Some((format!("\"{exe}\" \"%V\""), format!("\"{exe}\"")))
}

pub fn is_on() -> bool {
    text(Root::Mine, &format!(r"{}\command", PLACES[0]), "").is_some()
}

pub fn turn(on: bool) -> Result<(), String> {
    save(SETTINGS, NAME, if on { "on" } else { "off" })?;
    if !on {
        PLACES.iter().for_each(|p| forget_key(p));
        return Ok(());
    }
    let (command, icon) = line().ok_or("Blackdisk can't find itself.")?;
    for place in PLACES {
        save(place, "", "Open in Blackdisk")?;
        save(place, "Icon", &icon)?;
        save(&format!(r"{place}\command"), "", &command)?;
    }
    Ok(())
}

/// Puts it there after installing, and again when the app has moved. A copy that wasn't
/// installed leaves no traces.
pub fn start() {
    let installed = std::env::current_exe().is_ok_and(|e| e.with_file_name("uninstall.exe").is_file());
    let off = text(Root::Mine, SETTINGS, NAME).is_some_and(|t| t == "off");
    if installed && !off && text(Root::Mine, &format!(r"{}\command", PLACES[0]), "") != line().map(|l| l.0) {
        let _ = turn(true);
    }
}
