//! The page as pixels, for the window and for pictures of it.

use crate::canvas::{Area, Back, Canvas, Cell, Graph, Ink};
use crate::terminal::{back, ink};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use std::collections::HashMap;

struct Glyph {
    x: i32,
    y: i32,
    w: usize,
    cover: Vec<u8>,
}

pub struct Painter {
    pub w: usize,
    pub h: usize,
    /// 0x00RRGGBB
    pub pixels: Vec<u32>,
    /// Size of one cell.
    pub cw: usize,
    pub ch: usize,
    base: f32,
    size: PxScale,
    fonts: [FontRef<'static>; 2],
    glyphs: HashMap<(char, bool), Glyph>,
    cells: Vec<Cell>,
    graphs: Vec<Graph>,
    columns: usize,
}

fn mix(under: u32, over: u32, a: u32) -> u32 {
    let part = |s: u32| {
        let (u, o) = ((under >> s) & 255, (over >> s) & 255);
        ((u * (255 - a) + o * a + 127) / 255) << s
    };
    part(16) | part(8) | part(0)
}

impl Painter {
    pub fn new(scale: f32) -> Painter {
        let font = |b| FontRef::try_from_slice(b).expect("the font is part of the program");
        let fonts = [
            font(include_bytes!("../assets/IBMPlexMono-Regular.ttf").as_slice()),
            font(include_bytes!("../assets/IBMPlexMono-Bold.ttf").as_slice()),
        ];
        let size = PxScale::from(17.0 * scale);
        let f = fonts[0].as_scaled(size);
        let cw = f.h_advance(f.glyph_id('0')).round().max(4.0) as usize;
        let ch = (f.height() * 1.12).ceil().max(8.0) as usize;
        let base = (ch as f32 - f.height()) / 2.0 + f.ascent();
        Painter {
            w: 0,
            h: 0,
            pixels: vec![],
            cw,
            ch,
            base: base.round(),
            size,
            fonts,
            glyphs: HashMap::new(),
            cells: vec![],
            graphs: vec![],
            columns: 0,
        }
    }

    /// Paints what is different, and says where, in pixels.
    pub fn paint(&mut self, c: &Canvas) -> Vec<Area> {
        let all = self.columns != c.w || self.cells.len() != c.cells.len();
        if all {
            (self.w, self.h, self.columns) = (c.w * self.cw, c.h * self.ch, c.w);
            self.pixels = vec![back(Back::Page).0; self.w * self.h];
        }
        let mut dirty: Vec<Option<(usize, usize)>> = vec![all.then_some((0, c.w)); c.h];
        let mut mark = |y: usize, from: usize, to: usize| {
            let d = &mut dirty[y];
            *d = Some(d.map_or((from, to), |d| (d.0.min(from), d.1.max(to))));
        };
        if !all {
            for (i, (new, old)) in c.cells.iter().zip(&self.cells).enumerate() {
                // Under a graph only the ground shows.
                let same = if new.graph && old.graph { new.back == old.back } else { new == old };
                if !same {
                    let (x, y) = (i % c.w, i / c.w);
                    mark(y, x, x + 1);
                }
            }
        }
        for g in c.graphs.iter().filter(|g| !self.graphs.contains(g)) {
            (g.area.y..g.area.y + g.area.h).for_each(|y| mark(y, g.area.x, g.area.x + g.area.w));
        }
        // Part of a graph is never painted alone.
        for g in &c.graphs {
            let a = g.area;
            let hit = |d: &Option<(usize, usize)>| d.is_some_and(|d| d.0 < a.x + a.w && a.x < d.1);
            if dirty[a.y..a.y + a.h].iter().any(hit) {
                for d in &mut dirty[a.y..a.y + a.h] {
                    *d = Some(d.map_or((a.x, a.x + a.w), |d| (d.0.min(a.x), d.1.max(a.x + a.w))));
                }
            }
        }
        let mut out: Vec<Area> = vec![];
        for (y, d) in dirty.iter().enumerate() {
            let Some((from, to)) = *d else { continue };
            for x in from..to {
                self.cell(x, y, &c.cells[y * c.w + x]);
            }
            let new = Area::new(from * self.cw, y * self.ch, (to - from) * self.cw, self.ch);
            match out.last_mut() {
                Some(l) if l.y + l.h == new.y && l.x == new.x && l.w == new.w => l.h += new.h,
                _ => out.push(new),
            }
        }
        for g in &c.graphs {
            let a = g.area;
            if dirty[a.y..a.y + a.h].iter().any(|d| d.is_some_and(|d| d.0 < a.x + a.w && a.x < d.1)) {
                self.graph(g);
            }
        }
        self.cells.clone_from(&c.cells);
        self.graphs.clone_from(&c.graphs);
        out
    }

    fn dot(&mut self, x: usize, y: usize, colour: u32, a: f32) {
        if x < self.w && y < self.h && a > 0.0 {
            let p = &mut self.pixels[y * self.w + x];
            *p = mix(*p, colour, (a.min(1.0) * 255.0) as u32);
        }
    }

    fn cell(&mut self, x: usize, y: usize, c: &Cell) {
        let (px, py) = (x * self.cw, y * self.ch);
        let ground = back(c.back).0;
        // A card ends at its line, which goes through the middle of the cells.
        let edge = c.back == Back::Card && c.edge != 0;
        let around = if edge { back(Back::Page).0 } else { ground };
        for r in py..py + self.ch {
            self.pixels[r * self.w + px..r * self.w + px + self.cw].fill(around);
        }
        if edge {
            let [l, r, t, b] = [1, 2, 4, 8].map(|side| c.edge & side == 0);
            let (mx, my) = (self.cw / 2, self.ch / 2);
            let (x0, x1) = (if l { 0 } else { mx }, if r { self.cw } else { mx });
            let (y0, y1) = (if t { 0 } else { my }, if b { self.ch } else { my });
            for y in py + y0..py + y1 {
                self.pixels[y * self.w + px + x0..y * self.w + px + x1].fill(ground);
            }
        }
        if c.graph || c.ch == ' ' || c.ch == '\0' {
            return;
        }
        let colour = ink(c.ink).0;
        let (cw, ch) = (self.cw as f32, self.ch as f32);
        let (mx, my) = ((cw / 2.0).floor(), (ch / 2.0).floor());
        let round = mx.min(my);
        match c.ch {
            '─' => self.block(px, py, (0.0, my, cw, 1.0), colour),
            '━' => self.block(px, py, (0.0, my - (ch / 14.0).round(), cw, (ch / 7.0).round()), colour),
            '│' => self.block(px, py, (mx, 0.0, 1.0, ch), colour),
            '╭' | '╮' | '╰' | '╯' => {
                let right = matches!(c.ch, '╭' | '╰');
                let down = matches!(c.ch, '╭' | '╮');
                // A quarter of a circle, and straight on to the next cell.
                let (ox, oy) = (mx + if right { round } else { -round }, my + if down { round } else { -round });
                for ry in 0..self.ch {
                    for rx in 0..self.cw {
                        let (dx, dy) = (rx as f32 - ox, ry as f32 - oy);
                        let corner = (dx < 0.0) == right && (dy < 0.0) == down;
                        let a = if corner {
                            1.0 - (dx.hypot(dy) - round).abs()
                        } else {
                            let on = rx as f32 == mx && (dy >= 0.0) == down || ry as f32 == my && (dx >= 0.0) == right;
                            f32::from(u8::from(on))
                        };
                        self.dot(px + rx, py + ry, colour, a);
                    }
                }
            }
            // Not in the font.
            '●' | '▲' => {
                let (ox, oy, r) = (cw / 2.0 - 0.5, ch / 2.0, cw * 0.42);
                for ry in 0..self.ch {
                    for rx in 0..self.cw {
                        let (dx, dy) = (rx as f32 - ox, ry as f32 - oy);
                        let out =
                            if c.ch == '●' { dx.hypot(dy) - r } else { (dx.abs() - (dy + r) * 0.58).max(dy - r) };
                        self.dot(px + rx, py + ry, colour, 0.5 - out);
                    }
                }
            }
            _ => self.letter(px, py, c.ch, c.bold, colour),
        }
    }

    fn block(&mut self, px: usize, py: usize, (x, y, w, h): (f32, f32, f32, f32), colour: u32) {
        for r in py + y as usize..py + (y + h) as usize {
            for q in px + x as usize..px + (x + w) as usize {
                self.dot(q, r, colour, 1.0);
            }
        }
    }

    fn letter(&mut self, px: usize, py: usize, ch: char, bold: bool, colour: u32) {
        let (size, base, font) = (self.size, self.base, &self.fonts[bold as usize]);
        // Names can hold any character there is. The store of drawn ones stays small.
        if self.glyphs.len() > 600 {
            self.glyphs.clear();
        }
        let g = self.glyphs.entry((ch, bold)).or_insert_with(|| {
            let id = font.glyph_id(ch);
            let g = id.with_scale_and_position(size, ab_glyph::point(0.0, base));
            let Some(o) = font.outline_glyph(g) else { return Glyph { x: 0, y: 0, w: 1, cover: vec![] } };
            let b = o.px_bounds();
            let (w, h) = (b.width().ceil() as usize + 1, b.height().ceil() as usize + 1);
            let mut cover = vec![0; w * h];
            o.draw(|x, y, a| {
                if let Some(p) = cover.get_mut(y as usize * w + x as usize) {
                    *p = (a * 255.0) as u8;
                }
            });
            Glyph { x: b.min.x as i32, y: b.min.y as i32, w, cover }
        });
        for (i, a) in g.cover.iter().enumerate().filter(|a| *a.1 > 0) {
            // Kept inside its cell, which is repainted as a whole.
            let (x, y) = (g.x + (i % g.w) as i32, g.y + (i / g.w) as i32);
            if (0..self.cw as i32).contains(&x) && (0..self.ch as i32).contains(&y) {
                let p = &mut self.pixels[(py + y as usize) * self.w + px + x as usize];
                *p = mix(*p, colour, *a as u32);
            }
        }
    }

    fn graph(&mut self, g: &Graph) {
        let a = Area::new(g.area.x * self.cw, g.area.y * self.ch, g.area.w * self.cw, g.area.h * self.ch);
        let colour = ink(g.ink).0;
        let edge = ink(Ink::Edge).0;
        let marks = |p: &mut Painter| {
            for x in (a.x..a.x + a.w).step_by(4) {
                p.dot(x, a.y + a.h / 2, edge, 0.8);
                p.dot(x, a.y + a.h - 1, edge, 0.8);
            }
        };
        if g.values.len() < 2 {
            return marks(self);
        }
        // Lighter towards the ground. One colour for each row, so that it costs little.
        let under = self.pixels[a.y * self.w + a.x];
        let fill: Vec<u32> =
            (0..a.h).map(|y| mix(under, colour, ((0.34 - 0.26 * (y as f32 / a.h as f32)) * 255.0) as u32)).collect();
        let tall = a.h as f32 - 3.0;
        let n = g.values.len();
        let step = self.cw as f32;
        let from = a.x + a.w - ((n - 1) as f32 * step) as usize;
        let at = |x: f32| {
            let p = (x / step).clamp(0.0, (n - 1) as f32);
            let i = (p as usize).min(n - 2);
            let v = g.values[i] + (g.values[i + 1] - g.values[i]) * (p - i as f32);
            1.0 + tall * (1.0 - v.clamp(0.0, 1.0))
        };
        let curve: Vec<f32> = (from..=a.x + a.w).map(|x| at((x - from) as f32)).collect();
        for (r, shade) in fill.iter().enumerate() {
            let row = &mut self.pixels[(a.y + r) * self.w + from..][..a.x + a.w - from];
            for (p, y) in row.iter_mut().zip(&curve) {
                if r as f32 > *y {
                    *p = *shade;
                }
            }
        }
        marks(self);
        for (i, y) in curve.windows(2).enumerate() {
            let (top, low) = (y[0].min(y[1]), y[0].max(y[1]));
            for r in (top - 1.0).max(0.0) as usize..=(low as usize + 2).min(a.h - 1) {
                let y = r as f32;
                self.dot(from + i, a.y + r, colour, 1.35 - (top - y).max(y - low).max(0.0));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_changed() {
        let mut p = Painter::new(1.0);
        let mut c = Canvas::new(true);
        c.clear(30, 6);
        c.put(0, 0, 30, "hello", Ink::Text, false);
        c.graph(Area::new(2, 2, 20, 3), &[0.1, 0.9, 0.4], Ink::Accent);
        assert_eq!(p.paint(&c), [Area::new(0, 0, 30 * p.cw, 6 * p.ch)]);
        assert!(p.paint(&c).is_empty());
        c.put(4, 0, 1, "y", Ink::Text, false);
        assert_eq!(p.paint(&c), [Area::new(4 * p.cw, 0, p.cw, p.ch)]);

        // A page painted in steps is the same as one painted at once.
        c.clear(30, 6);
        c.put(0, 0, 30, "help", Ink::Bad, true);
        c.graph(Area::new(2, 2, 20, 3), &[0.1, 0.9, 0.4, 1.0], Ink::Watch);
        p.paint(&c);
        let mut fresh = Painter::new(1.0);
        fresh.paint(&c);
        assert!(p.pixels == fresh.pixels);
    }
}
