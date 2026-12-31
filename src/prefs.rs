//! Preferences live where the person keeps theirs: in the dotfile of their shell.
//! Nothing is written unless they ask, and only between two marks.

use crate::input::Colours;
use std::path::PathBuf;

const START: &str = "# >>> ggtop >>>";
const END: &str = "# <<< ggtop <<<";
pub const VARIABLE: &str = "GGTOP_COLOURS";

pub fn colours() -> Colours {
    if let Some(c) = std::env::var(VARIABLE).ok().and_then(|v| Colours::from_name(&v)) {
        return c;
    }
    let off = std::env::var("NO_COLOR").is_ok_and(|v| !v.is_empty());
    if off { Colours::None } else { Colours::Terminal }
}

/// The file a new terminal of this person reads.
pub fn file() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").filter(|h| !h.is_empty())?);
    let shell = std::env::var("SHELL").unwrap_or_default();
    let name = match shell.rsplit('/').next() {
        Some("zsh") => ".zshrc",
        Some("bash") if home.join(".bashrc").exists() => ".bashrc",
        // It has a language of its own.
        Some("fish") => ".config/fish/conf.d/ggtop.fish",
        _ => ".profile",
    };
    Some(home.join(name))
}

fn line(file: &str, c: Colours) -> String {
    if file.ends_with(".fish") {
        format!("set -gx {VARIABLE} {}", c.name())
    } else {
        format!("export {VARIABLE}={}", c.name())
    }
}

fn with(old: &str, line: &str) -> Result<String, String> {
    let block = format!("{START}\n{line}\n{END}\n");
    match (old.find(START), old.find(END)) {
        (Some(a), Some(b)) if a < b => {
            let after = old[b + END.len()..].strip_prefix('\n').unwrap_or(&old[b + END.len()..]);
            Ok(format!("{}{block}{after}", &old[..a]))
        }
        (None, None) => {
            let gap = if old.is_empty() || old.ends_with('\n') { "" } else { "\n" };
            Ok(format!("{old}{gap}{block}"))
        }
        _ => Err("One of the two ggtop marks is missing in it. Nothing was changed.".into()),
    }
}

/// Says what would be written, or writes it.
pub fn save(c: Colours, execute: bool) -> Result<String, String> {
    let file = file().ok_or("There is no home folder to save in.")?;
    let name = file.to_string_lossy().into_owned();
    let line = line(&name, c);
    if !execute {
        return Ok(format!("{line}  in {name}"));
    }
    let bad = |e: std::io::Error| format!("{name}: {e}");
    let old = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(bad(e)),
    };
    let new = with(&old, &line)?;
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d).map_err(bad)?;
    }
    // Where a dotfile is a link into somebody's collection, the link stays. The new
    // file is complete before it takes the place of the old one.
    let real = std::fs::canonicalize(&file).unwrap_or(file);
    let part = PathBuf::from(format!("{}.ggtop-new", real.display()));
    std::fs::write(&part, new).map_err(bad)?;
    if let Ok(m) = std::fs::metadata(&real) {
        std::fs::set_permissions(&part, m.permissions()).map_err(bad)?;
    }
    std::fs::rename(&part, &real).map_err(bad)?;
    Ok(format!("Saved in {name}. New terminals use it."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_its_own_lines() {
        let one = with("alias x=y", "export A=1").unwrap();
        assert_eq!(one, format!("alias x=y\n{START}\nexport A=1\n{END}\n"));
        let more = format!("{one}last\n");
        assert_eq!(with(&more, "export A=2").unwrap(), more.replace("A=1", "A=2"));
        assert_eq!(with("", "export A=1").unwrap(), format!("{START}\nexport A=1\n{END}\n"));
        assert!(with(&format!("{START}\nrest of the file"), "x").is_err());
    }
}
