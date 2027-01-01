//! Preferences live where the person keeps theirs: in the dotfile of their shell.
//! Nothing is written unless they ask, and only between two marks. ggtop reads those
//! lines itself, so what was saved counts at once and not only in new terminals.

use crate::input::{Colours, Place};
use crate::panels::{self, Panel};
use std::path::PathBuf;

const START: &str = "# >>> ggtop >>>";
const END: &str = "# <<< ggtop <<<";

/// Which panels, and for a window also where.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Layout {
    pub panels: Vec<Panel>,
    pub place: Option<Place>,
}

#[derive(Default, PartialEq, Debug)]
pub struct Saved {
    pub colours: Option<Colours>,
    /// How ggtop starts when nothing else is asked for.
    pub usual: Option<Layout>,
    pub layouts: Vec<(String, Layout)>,
}

impl Layout {
    fn write(&self) -> String {
        let names: Vec<_> = self.panels.iter().map(|p| p.name()).collect();
        let place = self.place.map_or(String::new(), |p| format!("@{p}"));
        format!("{}{place}", names.join(","))
    }

    fn read(s: &str) -> Option<Layout> {
        let (names, place) = s.split_once('@').map_or((s, None), |(n, p)| (n, Place::read(p)));
        // A panel of a newer ggtop is left out, the rest still works.
        let panels: Vec<Panel> = names.split(',').filter_map(Panel::from_name).collect();
        (!panels.is_empty()).then_some(Layout { panels, place })
    }
}

/// Short, and not to be taken for a panel or a process.
pub fn name_problem(name: &str) -> Option<&'static str> {
    if name.is_empty()
        || name.len() > 24
        || !name.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    {
        return Some("A name has up to 24 small letters, digits and dashes.");
    }
    if name.starts_with('-') || name.bytes().all(|c| c.is_ascii_digit()) {
        return Some("A name needs a letter, and no dash in front.");
    }
    panels::Panel::from_name(name).map(|_| "That is the name of a panel. Choose another one.")
}

impl Saved {
    fn read(file: &str) -> Saved {
        let mut s = Saved::default();
        let Some(block) = file.split_once(START).and_then(|f| f.1.split_once(END)).map(|f| f.0) else { return s };
        for l in block.lines() {
            let l = l.trim().trim_start_matches("export ").trim_start_matches("set -gx ").trim_start_matches("set -g ");
            let Some((name, v)) = l.split_once(['=', ' ']) else { continue };
            let v = v.trim_matches('\'');
            match name {
                "GGTOP_COLOURS" => s.colours = Colours::from_name(v),
                "GGTOP_PANELS" => s.usual = Layout::read(v),
                "GGTOP_LAYOUTS" => {
                    s.layouts = v
                        .split(' ')
                        .filter_map(|l| l.split_once('='))
                        .filter(|l| name_problem(l.0).is_none())
                        .filter_map(|(n, l)| Some((n.to_string(), Layout::read(l)?)))
                        .collect();
                }
                _ => {}
            }
        }
        s
    }

    fn write(&self, fish: bool) -> String {
        let line = |n: &str, v: String| if fish { format!("set -g {n} '{v}'\n") } else { format!("{n}='{v}'\n") };
        let mut out = String::new();
        if let Some(c) = self.colours {
            out += &line("GGTOP_COLOURS", c.name().into());
        }
        if let Some(l) = &self.usual {
            out += &line("GGTOP_PANELS", l.write());
        }
        if !self.layouts.is_empty() {
            let all: Vec<_> = self.layouts.iter().map(|(n, l)| format!("{n}={}", l.write())).collect();
            out += &line("GGTOP_LAYOUTS", all.join(" "));
        }
        out
    }

    pub fn layout(&self, name: &str) -> Option<&Layout> {
        self.layouts.iter().find(|l| l.0 == name).map(|l| &l.1)
    }
}

/// What was saved, and above it what this shell says.
pub fn load() -> Saved {
    let text = file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    let mut s = Saved::read(&text);
    let set = |n: &str| std::env::var(n).ok().filter(|v| !v.is_empty());
    if let Some(c) = set("GGTOP_COLOURS").and_then(|v| Colours::from_name(&v)) {
        s.colours = Some(c);
    } else if s.colours.is_none() && set("NO_COLOR").is_some() {
        s.colours = Some(Colours::None);
    }
    if let Some(l) = set("GGTOP_PANELS").and_then(|v| Layout::read(&v)) {
        s.usual = Some(l);
    }
    s
}

/// What is to be kept.
#[derive(Clone)]
pub enum Keep {
    Colours(Colours),
    /// Without a name it is how ggtop starts.
    Layout(String, Layout),
    Forget(String),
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

fn with(old: &str, lines: &str) -> Result<String, String> {
    let block = if lines.is_empty() { String::new() } else { format!("{START}\n{lines}{END}\n") };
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
pub fn save(what: &[Keep], execute: bool) -> Result<String, String> {
    let file = file().ok_or("There is no home folder to save in.")?;
    let name = file.to_string_lossy().into_owned();
    let bad = |e: std::io::Error| format!("{name}: {e}");
    let old = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(bad(e)),
    };
    let mut saved = Saved::read(&old);
    for k in what {
        match k {
            Keep::Colours(c) => saved.colours = Some(*c),
            Keep::Layout(n, l) if n.is_empty() => saved.usual = Some(l.clone()),
            Keep::Layout(n, l) => {
                if let Some(p) = name_problem(n) {
                    return Err(p.into());
                }
                saved.layouts.retain(|l| l.0 != *n);
                saved.layouts.push((n.clone(), l.clone()));
            }
            Keep::Forget(n) => {
                if saved.layout(n).is_none() {
                    return Err(format!("There is no layout called {n}."));
                }
                saved.layouts.retain(|l| l.0 != *n);
            }
        }
    }
    let lines = saved.write(name.ends_with(".fish"));
    let new = with(&old, &lines)?;
    if !execute {
        return Ok(format!("Would write in {name}:\n{lines}"));
    }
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
    Ok(format!("Saved in {name}."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_its_own_lines() {
        let one = with("alias x=y", "A=1\n").unwrap();
        assert_eq!(one, format!("alias x=y\n{START}\nA=1\n{END}\n"));
        let more = format!("{one}last\n");
        assert_eq!(with(&more, "A=2\n").unwrap(), more.replace("A=1", "A=2"));
        assert_eq!(with(&more, "").unwrap(), "alias x=y\nlast\n");
        assert!(with(&format!("{START}\nrest of the file"), "x").is_err());
    }

    #[test]
    fn what_is_written_is_read_again() {
        let corner = Layout { panels: vec![Panel::Gpu, Panel::Heat], place: Place::read("60x14+1800-5") };
        assert!(corner.place.is_some());
        let s = Saved {
            colours: Some(Colours::Grandt),
            usual: Some(Layout { panels: vec![Panel::Cpu], place: None }),
            layouts: vec![("corner".into(), corner), ("b2".into(), Layout { panels: vec![Panel::Disk], place: None })],
        };
        for fish in [true, false] {
            assert_eq!(Saved::read(&with("x\n", &s.write(fish)).unwrap()), s);
        }
        // As version 0.1 wrote it.
        let old = format!("{START}\nexport GGTOP_COLOURS=grandt\n{END}\n");
        assert_eq!(Saved::read(&old).colours, Some(Colours::Grandt));
        assert_eq!(
            Saved::read(&format!("{START}\nGGTOP_PANELS='nonsense'\nGGTOP_LAYOUTS='a b= =c 7=cpu'\n{END}")),
            Saved::default()
        );
    }

    #[test]
    fn names() {
        assert!(name_problem("corner-2").is_none());
        for n in ["", "gpu", "42", "-x", "A", "a b", "a'b", "a=b"] {
            assert!(name_problem(n).is_some(), "{n}");
        }
    }
}
