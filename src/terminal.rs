//! The page in a terminal. Only what changed is sent.

use crate::canvas::{Back, Canvas, Cell, Ink};
use crate::input::{Colours, Event, Screen, keys};
use crate::sys;
use std::io::{self, Write};
use std::os::fd::RawFd;
use std::time::Duration;

pub struct Terminal {
    signals: RawFd,
    shown: Vec<Cell>,
    size: (usize, usize),
    colours: Colours,
    true_colour: bool,
    pending: Vec<u8>,
    out: Vec<u8>,
}

const ENTER: &[u8] = b"\x1b[?1049h\x1b[?25l\x1b[?1000h\x1b[?1006h";
const LEAVE: &[u8] = b"\x1b[0m\x1b[?1006l\x1b[?1000l\x1b[?25h\x1b[?1049l";

/// The terminal as it was. Also called when the program breaks.
pub fn restore() {
    let mut o = io::stdout().lock();
    let _ = o.write_all(LEAVE).and_then(|()| o.flush());
    sys::cooked();
}

impl Terminal {
    pub fn new() -> io::Result<Terminal> {
        let signals = sys::signals()?;
        sys::raw()?;
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |i| {
            restore();
            before(i);
        }));
        write(ENTER)?;
        let deep = std::env::var("COLORTERM").is_ok_and(|v| v == "truecolor" || v == "24bit");
        Ok(Terminal {
            signals,
            shown: vec![],
            size: sys::terminal_size(),
            colours: Colours::Terminal,
            true_colour: deep,
            pending: vec![],
            out: vec![],
        })
    }

    pub fn suspend(&mut self) -> io::Result<()> {
        restore();
        sys::stop_self();
        sys::raw()?;
        self.shown.clear();
        self.size = sys::terminal_size();
        write(ENTER)
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        restore();
    }
}

fn write(b: &[u8]) -> io::Result<()> {
    let mut o = io::stdout().lock();
    o.write_all(b)?;
    o.flush()
}

impl Screen for Terminal {
    fn size(&self) -> (usize, usize) {
        self.size
    }

    fn show(&mut self, c: &Canvas, colours: Colours) -> io::Result<()> {
        let all = self.shown.len() != c.cells.len() || self.colours != colours;
        self.colours = colours;
        self.out.clear();
        // Shown at once, where the terminal knows how to.
        self.out.extend(b"\x1b[?2026h");
        if all {
            self.out.extend(b"\x1b[0m\x1b[2J");
        }
        let empty = self.out.len();
        let mut style = None;
        for y in 0..c.h {
            let mut at = usize::MAX;
            for x in 0..c.w {
                let i = y * c.w + x;
                let cell = c.cells[i];
                if cell.ch == '\0'
                    || !all
                        && looks_same(&cell, &self.shown[i])
                        && !(x + 1 < c.w && c.cells[i + 1].ch == '\0' && self.shown[i + 1].ch != '\0')
                {
                    continue;
                }
                if at != x {
                    let _ = write!(self.out, "\x1b[{};{}H", y + 1, x + 1);
                }
                let s = (cell.ink, cell.back, cell.bold);
                if style != Some(s) {
                    style = Some(s);
                    paint(&mut self.out, &cell, colours, self.true_colour);
                }
                let mut b = [0; 4];
                self.out.extend(cell.ch.encode_utf8(&mut b).as_bytes());
                at = x + crate::text::width(cell.ch);
            }
        }
        self.shown.clone_from(&c.cells);
        if self.out.len() == empty && !all {
            return Ok(());
        }
        self.out.extend(b"\x1b[0m\x1b[?2026l");
        write(&self.out)
    }

    fn wait(&mut self, longest: Duration) -> io::Result<Vec<Event>> {
        // Half a key is waiting: the rest comes at once, or it was the Esc key.
        let ms = if self.pending.is_empty() { longest.as_millis().min(60_000) as i32 + 1 } else { 40 };
        let [key, signal] = sys::wait([0, self.signals], ms);
        let mut out = vec![];
        if key.read || key.gone {
            let mut b = [0; 512];
            match sys::keyboard(&mut b) {
                // Ready and yet nothing: the terminal was closed.
                None | Some(0) => return Ok(vec![Event::Quit]),
                Some(n) => self.pending.extend(&b[..n]),
            }
        }
        let more = key.read;
        out.extend(keys(&mut self.pending, !more));
        while let Some(s) = signal.read.then(|| sys::next_signal(self.signals)).flatten() {
            match s {
                libc::SIGWINCH => {
                    self.size = sys::terminal_size();
                    self.shown.clear();
                    out.push(Event::Resized);
                }
                libc::SIGCONT => self.shown.clear(),
                _ => out.push(Event::Quit),
            }
        }
        Ok(out)
    }
}

/// The mark for graphs means nothing here.
fn looks_same(a: &Cell, b: &Cell) -> bool {
    let blank = a.ch == ' ' && b.ch == ' ' && a.back == b.back;
    blank || (a.ch, a.ink, a.back, a.bold) == (b.ch, b.ink, b.back, b.bold)
}

fn paint(out: &mut Vec<u8>, c: &Cell, colours: Colours, deep: bool) {
    out.extend(b"\x1b[0");
    if c.bold {
        out.extend(b";1");
    }
    match colours {
        Colours::Terminal => {
            // Faint, and not "bright black": that is invisible in Solarized.
            let code: &[u8] = match c.ink {
                Ink::Text => b"",
                Ink::Dim | Ink::Edge => b";2",
                Ink::Accent => b";36",
                Ink::Good => b";32",
                Ink::Watch => b";33",
                Ink::Bad => b";31",
            };
            // On the chosen row everything is readable, whatever the colours are.
            out.extend(if c.back == Back::Chosen { b";7" } else { code });
        }
        Colours::None => {
            if c.back == Back::Chosen {
                out.extend(b";7");
            } else if matches!(c.ink, Ink::Dim | Ink::Edge) {
                out.extend(b";2");
            }
        }
        Colours::Grandt => {
            let (f, b) = (ink(c.ink), back(c.back));
            let _ = if deep {
                let [r, g, bl] = rgb(f.0);
                let [x, y, z] = rgb(b.0);
                write!(out, ";38;2;{r};{g};{bl};48;2;{x};{y};{z}")
            } else {
                write!(out, ";38;5;{};48;5;{}", f.1, b.1)
            };
        }
    }
    out.push(b'm');
}

fn rgb(c: u32) -> [u8; 3] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

/// Grandt Gruppe's colours, and the nearest of the 256.
pub fn ink(i: Ink) -> (u32, u8) {
    match i {
        Ink::Text => (0xdfe2e7, 254),
        Ink::Dim => (0x8d95a1, 246),
        Ink::Edge => (0x3a414c, 238),
        Ink::Accent => (0x4c9ff2, 75),
        Ink::Good => (0x2fae54, 35),
        Ink::Watch => (0xd9a514, 178),
        Ink::Bad => (0xf0524f, 203),
    }
}

pub fn back(b: Back) -> (u32, u8) {
    match b {
        Back::Page => (0x0f1115, 233),
        Back::Card => (0x171a1f, 234),
        Back::Chosen => (0x26364a, 237),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_follow_the_terminal() {
        let c = |ink, back, colours, deep| {
            let mut o = vec![];
            paint(&mut o, &Cell { ch: 'x', ink, back, ..Cell::default() }, colours, deep);
            String::from_utf8(o).unwrap()
        };
        assert_eq!(c(Ink::Bad, Back::Page, Colours::Terminal, true), "\x1b[0;31m");
        assert_eq!(c(Ink::Bad, Back::Chosen, Colours::Terminal, true), "\x1b[0;7m");
        assert_eq!(c(Ink::Bad, Back::Page, Colours::None, true), "\x1b[0m");
        assert_eq!(c(Ink::Text, Back::Page, Colours::Grandt, false), "\x1b[0;38;5;254;48;5;233m");
        assert_eq!(c(Ink::Text, Back::Page, Colours::Grandt, true), "\x1b[0;38;2;223;226;231;48;2;15;17;21m");
    }
}
