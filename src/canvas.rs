//! A page as cells. The terminal prints it as text, the window paints it.

use crate::text::{safe, width};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Ink {
    #[default]
    Text,
    Dim,
    Edge,
    Accent,
    Good,
    Watch,
    Bad,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Back {
    #[default]
    Page,
    Card,
    Chosen,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Cell {
    /// 0 is the second half of a wide character.
    pub ch: char,
    pub ink: Ink,
    pub back: Back,
    pub bold: bool,
    /// Belongs to a graph: the window paints a smooth one over it.
    pub graph: bool,
    /// The sides on which a card ends here: 1 left, 2 right, 4 top, 8 bottom.
    pub edge: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Area {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl Area {
    pub fn new(x: usize, y: usize, w: usize, h: usize) -> Area {
        Area { x, y, w, h }
    }
    pub fn has(&self, x: usize, y: usize) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

#[derive(Clone, PartialEq)]
pub struct Graph {
    pub area: Area,
    pub values: Vec<f32>,
    pub ink: Ink,
}

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub cells: Vec<Cell>,
    pub graphs: Vec<Graph>,
    /// Lines and blocks may be used. Not in a terminal without UTF-8.
    pub rich: bool,
}

const BLOCKS: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

impl Canvas {
    pub fn new(rich: bool) -> Canvas {
        Canvas { w: 0, h: 0, cells: vec![], graphs: vec![], rich }
    }

    pub fn clear(&mut self, w: usize, h: usize) {
        (self.w, self.h) = (w, h);
        self.cells.clear();
        self.cells.resize(w * h, Cell { ch: ' ', ..Cell::default() });
        self.graphs.clear();
    }

    /// Writes at most `room` cells and says how many it took. The background stays.
    pub fn put(&mut self, x: usize, y: usize, room: usize, s: &str, ink: Ink, bold: bool) -> usize {
        let end = (x + room).min(self.w);
        if y >= self.h || x >= end {
            return 0;
        }
        let all: usize = s.chars().map(width).sum();
        let cut = x + all > end;
        let stop = if cut { end - 1 } else { end };
        let mut at = x;
        // The last gate before the terminal: whatever a page forgot stops here.
        for c in s.chars().map(safe) {
            let n = width(c);
            if n == 0 {
                continue;
            }
            if at + n > stop {
                break;
            }
            self.set(at, y, c, ink, bold);
            if n == 2 {
                self.set(at + 1, y, '\0', ink, bold);
            }
            at += n;
        }
        if cut {
            self.set(at, y, '…', ink, bold);
            at += 1;
        }
        at - x
    }

    pub fn put_right(&mut self, x: usize, y: usize, room: usize, s: &str, ink: Ink, bold: bool) {
        let n = s.chars().map(width).sum::<usize>().min(room);
        self.put(x + room - n, y, n, s, ink, bold);
    }

    fn set(&mut self, x: usize, y: usize, ch: char, ink: Ink, bold: bool) {
        let ch = if self.rich { ch } else { plain(ch) };
        let c = &mut self.cells[y * self.w + x];
        *c = Cell { ch, ink, bold, back: c.back, graph: false, edge: c.edge };
    }

    pub fn fill(&mut self, a: Area, back: Back) {
        for y in a.y..(a.y + a.h).min(self.h) {
            for x in a.x..(a.x + a.w).min(self.w) {
                self.cells[y * self.w + x].back = back;
            }
        }
    }

    pub fn frame(&mut self, a: Area, chosen: bool) {
        if a.w < 2 || a.h < 2 {
            return;
        }
        let ink = if chosen { Ink::Accent } else { Ink::Edge };
        let line = "─".repeat(a.w - 2);
        self.fill(a, Back::Card);
        self.put(a.x, a.y, a.w, &format!("╭{line}╮"), ink, false);
        self.put(a.x, a.y + a.h - 1, a.w, &format!("╰{line}╯"), ink, false);
        for y in a.y..(a.y + a.h).min(self.h) {
            for x in a.x..(a.x + a.w).min(self.w) {
                let side = |yes: bool, bit: u8| if yes { bit } else { 0 };
                self.cells[y * self.w + x].edge =
                    side(x == a.x, 1) | side(x == a.x + a.w - 1, 2) | side(y == a.y, 4) | side(y == a.y + a.h - 1, 8);
            }
        }
        for y in a.y + 1..a.y + a.h - 1 {
            self.put(a.x, y, 1, "│", ink, false);
            self.put(a.x + a.w - 1, y, 1, "│", ink, false);
        }
    }

    /// `values` from 0 to 1, the newest on the right.
    pub fn graph(&mut self, a: Area, values: &[f32], ink: Ink) {
        let a = Area { w: a.w.min(self.w.saturating_sub(a.x)), h: a.h.min(self.h.saturating_sub(a.y)), ..a };
        if a.w == 0 || a.h == 0 {
            return;
        }
        let shown = &values[values.len().saturating_sub(a.w)..];
        for (i, v) in shown.iter().enumerate() {
            let x = a.x + a.w - shown.len() + i;
            // Something is never drawn as nothing.
            let full = (v.clamp(0.0, 1.0) * (a.h * 8) as f32).round() as usize;
            let full = if *v > 0.0 { full.max(1) } else { 0 };
            for row in 0..a.h {
                let level = full.saturating_sub((a.h - 1 - row) * 8).min(8);
                self.set(x, a.y + row, BLOCKS[level], ink, false);
            }
        }
        for y in a.y..a.y + a.h {
            for x in a.x..a.x + a.w {
                self.cells[y * self.w + x].graph = true;
            }
        }
        self.graphs.push(Graph { area: a, values: shown.to_vec(), ink });
    }

    pub fn bar(&mut self, x: usize, y: usize, room: usize, share: f64, ink: Ink) {
        let full = (share.clamp(0.0, 1.0) * room as f64).round() as usize;
        self.put(x, y, room, &"━".repeat(full), ink, false);
        self.put(x + full, y, room - full, &"─".repeat(room - full), Ink::Edge, false);
    }

    pub fn line(&self, y: usize) -> String {
        let s: String = self.cells[y * self.w..(y + 1) * self.w].iter().map(|c| c.ch).filter(|c| *c != '\0').collect();
        s.trim_end().into()
    }
}

/// For terminals that only know ASCII.
fn plain(c: char) -> char {
    match c {
        '\0'..='~' => c,
        '─' => '-',
        '│' => '|',
        '╭' | '╮' | '╰' | '╯' => '+',
        '━' | '▄' | '▅' | '▆' | '▇' | '█' => '#',
        '▁' => '_',
        '▂' | '▃' => '=',
        '…' => '~',
        '›' | '▸' => '>',
        '●' | '▲' => '*',
        '·' => '-',
        '↓' => 'v',
        '↑' => '^',
        '°' => ' ',
        _ => '?',
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(w: usize, h: usize) -> Canvas {
        let mut c = Canvas::new(true);
        c.clear(w, h);
        c
    }

    #[test]
    fn text_stays_in_its_room() {
        let mut c = page(10, 1);
        assert_eq!(c.put(0, 0, 5, "abcdefgh", Ink::Text, false), 5);
        assert_eq!(c.line(0), "abcd…");
        c.put(8, 0, 50, "xyz", Ink::Text, false);
        assert_eq!(c.line(0), "abcd…   x…");
        c.put(0, 9, 5, "off the page", Ink::Text, false);
        assert_eq!(c.put(20, 0, 5, "off", Ink::Text, false), 0);
    }

    #[test]
    fn wide_characters_take_two_cells() {
        let mut c = page(6, 1);
        assert_eq!(c.put(0, 0, 6, "日本", Ink::Text, false), 4);
        assert_eq!(c.cells[1].ch, '\0');
        let mut c = page(3, 1);
        c.put(0, 0, 3, "日本", Ink::Text, false);
        assert_eq!(c.line(0), "日…");
    }

    #[test]
    fn graphs() {
        let mut c = page(4, 2);
        c.graph(Area::new(0, 0, 4, 2), &[9.0, 0.0, 0.001, 0.5, 1.0], Ink::Accent);
        assert_eq!((c.line(0), c.line(1)), ("   █".into(), " ▁██".into()));
    }

    #[test]
    fn no_control_code_gets_through() {
        let mut c = page(20, 1);
        c.put(0, 0, 20, "\x1b[2J\u{9b}\0a\u{202e}b\r", Ink::Text, false);
        assert_eq!(c.line(0), "?[2J??a?b?");
    }

    #[test]
    fn ascii() {
        let mut c = Canvas::new(false);
        c.clear(5, 3);
        c.frame(Area::new(0, 0, 5, 3), true);
        c.graph(Area::new(1, 1, 3, 1), &[1.0], Ink::Text);
        assert!((0..3).all(|y| c.line(y).is_ascii()));
    }
}
