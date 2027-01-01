//! What a person does, from a keyboard, a mouse or a window.

use crate::canvas::Canvas;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event {
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    Enter,
    Back,
    Tab,
    Key(char),
    Erase,
    Click(usize, usize),
    #[cfg_attr(not(feature = "window"), allow(dead_code))]
    Hover(usize, usize),
    Resized,
    Suspend,
    Quit,
}

pub trait Screen {
    /// Columns and rows.
    fn size(&self) -> (usize, usize);
    fn show(&mut self, c: &Canvas, colours: Colours) -> std::io::Result<()>;
    fn wait(&mut self, longest: Duration) -> std::io::Result<Vec<Event>>;
    /// Where its window is.
    fn place(&self) -> Option<Place> {
        None
    }
    /// Nobody can see it now.
    fn hidden(&self) -> bool {
        false
    }
}

/// Columns, rows, and where on the screen: `60x14+1800+0`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub w: u16,
    pub h: u16,
    pub at: Option<(i16, i16)>,
}

impl Place {
    pub fn read(s: &str) -> Option<Place> {
        let (w, rest) = s.split_once('x')?;
        let end = rest.find(['+', '-']).unwrap_or(rest.len());
        let (h, at) = rest.split_at(end);
        let at = if at.is_empty() {
            None
        } else {
            let y = at[1..].find(['+', '-'])? + 1;
            let n = |s: &str| s.trim_start_matches('+').parse().ok();
            Some((n(&at[..y])?, n(&at[y..])?))
        };
        let (w, h) = (w.parse().ok()?, h.parse().ok()?);
        ((1..=1000).contains(&w) && (1..=1000).contains(&h)).then_some(Place { w, h, at })
    }
}

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}x{}", self.w, self.h)?;
        self.at.map_or(Ok(()), |(x, y)| write!(f, "{x:+}{y:+}"))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Colours {
    /// The sixteen of the terminal, as the person set them.
    Terminal,
    Grandt,
    None,
}

impl Colours {
    pub const ALL: [Colours; 3] = [Colours::Terminal, Colours::Grandt, Colours::None];

    pub fn name(self) -> &'static str {
        match self {
            Colours::Terminal => "terminal",
            Colours::Grandt => "grandt",
            Colours::None => "none",
        }
    }

    pub fn from_name(s: &str) -> Option<Colours> {
        Colours::ALL.into_iter().find(|c| c.name() == s)
    }

    pub fn next(self) -> Colours {
        let i = Colours::ALL.iter().position(|c| *c == self).unwrap_or(0);
        Colours::ALL[(i + 1) % Colours::ALL.len()]
    }
}

/// Takes complete keys from the front of `b`. What may still become one stays, unless
/// `last`: then nothing more is coming, and an escape is the Esc key.
pub fn keys(b: &mut Vec<u8>, last: bool) -> Vec<Event> {
    let mut out = vec![];
    let mut at = 0;
    while at < b.len() {
        match key(&b[at..], last) {
            Some((n, e)) => {
                at += n;
                out.extend(e);
            }
            None => break,
        }
    }
    b.drain(..at);
    out
}

fn key(b: &[u8], last: bool) -> Option<(usize, Option<Event>)> {
    let one = |e| Some((1, Some(e)));
    match b[0] {
        b'\r' | b'\n' => one(Event::Enter),
        b'\t' => one(Event::Tab),
        3 => one(Event::Quit),
        26 => one(Event::Suspend),
        8 | 127 => one(Event::Erase),
        27 => match b.get(1) {
            None if last => one(Event::Back),
            None => None,
            Some(b'[' | b'O') => sequence(b, last),
            Some(27) => one(Event::Back),
            // Alt and a key.
            Some(_) => Some((2, None)),
        },
        c if c < 32 => Some((1, None)),
        c => {
            let n = match c {
                0..=0x7f => 1,
                0xc0..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf7 => 4,
                _ => return Some((1, None)),
            };
            if b.len() < n {
                return last.then_some((b.len(), None));
            }
            Some((n, std::str::from_utf8(&b[..n]).ok().and_then(|s| s.chars().next()).map(Event::Key)))
        }
    }
}

fn sequence(b: &[u8], last: bool) -> Option<(usize, Option<Event>)> {
    let Some(end) = b[2..].iter().position(|c| (0x40..0x7f).contains(c)).map(|i| i + 2) else {
        return last.then_some((b.len(), None));
    };
    let inner = std::str::from_utf8(&b[2..end]).unwrap_or("");
    let e = match b[end] {
        b'A' => Some(Event::Up),
        b'B' => Some(Event::Down),
        b'C' => Some(Event::Right),
        b'D' => Some(Event::Left),
        b'H' => Some(Event::Home),
        b'F' => Some(Event::End),
        b'~' => match inner.split(';').next() {
            Some("1" | "7") => Some(Event::Home),
            Some("4" | "8") => Some(Event::End),
            Some("5") => Some(Event::PageUp),
            Some("6") => Some(Event::PageDown),
            _ => None,
        },
        b'M' if inner.starts_with('<') => {
            let n: Vec<usize> = inner[1..].split(';').flat_map(str::parse).collect();
            match n[..] {
                [0, x, y] if x > 0 && y > 0 => Some(Event::Click(x - 1, y - 1)),
                [64, ..] => Some(Event::Up),
                [65, ..] => Some(Event::Down),
                _ => None,
            }
        }
        _ => None,
    };
    Some((end + 1, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(b: &[u8]) -> Vec<Event> {
        keys(&mut b.to_vec(), true)
    }

    #[test]
    fn places() {
        for p in ["60x14+1800+0", "60x14-5+20", "80x24"] {
            assert_eq!(Place::read(p).unwrap().to_string(), p);
        }
        for p in ["", "x", "0x5", "5x5+", "5x5+1", "9999x3", "5x5+a+b", "5x5+99999+1"] {
            assert!(Place::read(p).is_none(), "{p}");
        }
    }

    #[test]
    fn known_keys() {
        assert_eq!(all(b"\x1b[A\x1bOB\r q"), [Event::Up, Event::Down, Event::Enter, Event::Key(' '), Event::Key('q')]);
        assert_eq!(all(b"\x1b"), [Event::Back]);
        assert_eq!(all(b"\x1b[5~\x1b[1;5C"), [Event::PageUp, Event::Right]);
        assert_eq!(all("é".as_bytes()), [Event::Key('é')]);
        assert_eq!(all(b"\x1b[<0;10;5M\x1b[<0;10;5m\x1b[<65;1;1M"), [Event::Click(9, 4), Event::Down]);
    }

    #[test]
    fn a_key_in_two_halves() {
        let mut b = b"\x1b[".to_vec();
        assert!(keys(&mut b, false).is_empty());
        b.push(b'A');
        assert_eq!(keys(&mut b, false), [Event::Up]);
        assert!(b.is_empty());
    }

    #[test]
    fn rubbish_does_no_harm() {
        let mut n = 7u32;
        for _ in 0..5000 {
            let mut b: Vec<u8> = (0..12)
                .map(|_| {
                    n = n.wrapping_mul(1664525).wrapping_add(1013904223);
                    if n >> 30 == 0 { 27 } else { (n >> 16) as u8 }
                })
                .collect();
            keys(&mut b, false);
            keys(&mut b, true);
            assert!(b.is_empty());
        }
    }
}
