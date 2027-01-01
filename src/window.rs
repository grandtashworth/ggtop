//! A window of its own. It talks to the X server directly, so there is no toolkit to
//! install and none to load. On Wayland, XWayland answers.

use crate::canvas::{Area, Canvas};
use crate::input::{Colours, Event, Place, Screen};
use crate::paint::Painter;
use crate::sys;
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::time::Duration;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::properties::WmSizeHints;
use x11rb::protocol::Event as X;
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

pub struct Window {
    x: RustConnection,
    id: u32,
    root: u32,
    gc: u32,
    depth: u8,
    close: u32,
    signals: RawFd,
    painter: Painter,
    size: (usize, usize),
    keys: Vec<u32>,
    per_key: usize,
    first_key: u8,
    covered: bool,
    hover: (usize, usize),
}

fn bad(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(format!("the window: {e}"))
}

impl Window {
    pub fn new(title: &str, place: Option<Place>) -> io::Result<Window> {
        let signals = sys::signals()?;
        let (x, n) = x11rb::connect(None).map_err(|e| {
            io::Error::other(format!("no graphical desktop was found ({e}). Use ggtop without --window."))
        })?;
        let s = x.setup().roots[n].clone();
        let format = x.setup().pixmap_formats.iter().find(|f| f.depth == s.root_depth);
        let plain =
            x.setup().image_byte_order == ImageOrder::LSB_FIRST && format.is_some_and(|f| f.bits_per_pixel == 32);
        if !plain || s.root_depth < 24 {
            return Err(bad("this screen has too few colours"));
        }
        let dpi = x11rb::resource_manager::new_from_default(&x)
            .ok()
            .and_then(|r| r.get_value::<f32>("Xft.dpi", "").ok().flatten())
            .unwrap_or(96.0);
        let painter = Painter::new((dpi / 96.0).clamp(0.75, 4.0));
        let (columns, rows) = place.map_or((116, 36), |p| (p.w as usize, p.h as usize));
        let w = (columns * painter.cw).min(s.width_in_pixels as usize) as u16;
        let h = (rows * painter.ch).min(s.height_in_pixels as usize) as u16;
        // A screen that was unplugged since must not take the window with it.
        let at = place.and_then(|p| p.at).map(|(x, y)| {
            let most = |screen: u16, own: u16| i32::from(screen) - i32::from(own).min(40);
            (i32::from(x).min(most(s.width_in_pixels, w)), i32::from(y).min(most(s.height_in_pixels, h)))
        });
        let (x0, y0) = at.unwrap_or((0, 0));
        let (id, gc) = (x.generate_id().map_err(bad)?, x.generate_id().map_err(bad)?);
        let events = EventMask::KEY_PRESS
            | EventMask::BUTTON_PRESS
            | EventMask::POINTER_MOTION
            | EventMask::STRUCTURE_NOTIFY
            | EventMask::EXPOSURE
            | EventMask::VISIBILITY_CHANGE;
        let look = CreateWindowAux::new().background_pixel(0x0f1115).event_mask(events);
        x.create_window(s.root_depth, id, s.root, x0 as i16, y0 as i16, w, h, 0, WindowClass::INPUT_OUTPUT, 0, &look)
            .map_err(bad)?;
        x.create_gc(gc, id, &CreateGCAux::new()).map_err(bad)?;
        let atom =
            |n: &str| Ok::<_, io::Error>(x.intern_atom(false, n.as_bytes()).map_err(bad)?.reply().map_err(bad)?.atom);
        let close = atom("WM_DELETE_WINDOW")?;
        let put = |p: u32, t: u32, v: &[u8]| x.change_property8(PropMode::REPLACE, id, p, t, v).map(drop).map_err(bad);
        put(AtomEnum::WM_NAME.into(), AtomEnum::STRING.into(), title.as_bytes())?;
        put(atom("_NET_WM_NAME")?, atom("UTF8_STRING")?, title.as_bytes())?;
        put(AtomEnum::WM_CLASS.into(), AtomEnum::STRING.into(), b"ggtop\0ggtop\0")?;
        x.change_property32(PropMode::REPLACE, id, atom("WM_PROTOCOLS")?, AtomEnum::ATOM, &[close]).map_err(bad)?;
        if let Some((x0, y0)) = at {
            // The place is that of what is inside the frame, as `place` reads it.
            let hints = WmSizeHints {
                position: Some((x11rb::properties::WmSizeHintsSpecification::UserSpecified, x0, y0)),
                win_gravity: Some(Gravity::STATIC),
                ..WmSizeHints::default()
            };
            hints.set_normal_hints(&x, id).map_err(bad)?;
        }
        let first_key = x.setup().min_keycode;
        let map = x
            .get_keyboard_mapping(first_key, x.setup().max_keycode - first_key + 1)
            .map_err(bad)?
            .reply()
            .map_err(bad)?;
        x.map_window(id).map_err(bad)?;
        x.flush().map_err(bad)?;
        let size = (w as usize / painter.cw, h as usize / painter.ch);
        Ok(Window {
            id,
            root: s.root,
            gc,
            depth: s.root_depth,
            close,
            signals,
            painter,
            size,
            keys: map.keysyms,
            per_key: map.keysyms_per_keycode as usize,
            first_key,
            covered: false,
            hover: (0, 0),
            x,
        })
    }

    fn send(&self, a: Area) -> io::Result<()> {
        let most = (self.x.maximum_request_bytes().saturating_sub(64) / (a.w * 4).max(1)).max(1);
        for from in (a.y..a.y + a.h).step_by(most) {
            let rows = most.min(a.y + a.h - from);
            let mut data = vec![0; rows * a.w * 4];
            for (line, y) in data.chunks_exact_mut(a.w * 4).zip(from..) {
                let row = &self.painter.pixels[y * self.painter.w + a.x..][..a.w];
                line.as_chunks_mut().0.iter_mut().zip(row).for_each(|(to, p)| *to = p.to_le_bytes());
            }
            let (w, h, x, y) = (a.w as u16, rows as u16, a.x as i16, from as i16);
            self.x.put_image(ImageFormat::Z_PIXMAP, self.id, self.gc, w, h, x, y, 0, self.depth, &data).map_err(bad)?;
        }
        Ok(())
    }

    fn event(&mut self, e: X) -> io::Result<Option<Event>> {
        let cell = |x: i16, y: i16, p: &Painter| (x.max(0) as usize / p.cw, y.max(0) as usize / p.ch);
        Ok(match e {
            X::KeyPress(k) => self.key(k.detail, u16::from(k.state)),
            X::ButtonPress(b) => {
                let (x, y) = cell(b.event_x, b.event_y, &self.painter);
                match b.detail {
                    1 => Some(Event::Click(x, y)),
                    4 => Some(Event::Up),
                    5 => Some(Event::Down),
                    // The back button of a mouse.
                    8 => Some(Event::Back),
                    _ => None,
                }
            }
            X::MotionNotify(m) => {
                let at = cell(m.event_x, m.event_y, &self.painter);
                let moved = std::mem::replace(&mut self.hover, at) != at;
                moved.then_some(Event::Hover(at.0, at.1))
            }
            X::ConfigureNotify(c) => {
                let new = (c.width as usize / self.painter.cw, c.height as usize / self.painter.ch);
                (std::mem::replace(&mut self.size, new) != new).then_some(Event::Resized)
            }
            X::Expose(_) => {
                if self.painter.w > 0 {
                    self.send(Area::new(0, 0, self.painter.w, self.painter.h))?;
                }
                None
            }
            X::VisibilityNotify(v) => {
                let was = std::mem::replace(&mut self.covered, v.state == Visibility::FULLY_OBSCURED);
                (was && !self.covered).then_some(Event::Resized)
            }
            X::UnmapNotify(_) => {
                self.covered = true;
                None
            }
            X::ClientMessage(m) if m.data.as_data32()[0] == self.close => Some(Event::Quit),
            X::DestroyNotify(_) => Some(Event::Quit),
            _ => None,
        })
    }

    fn key(&self, code: u8, state: u16) -> Option<Event> {
        let at = code.checked_sub(self.first_key)? as usize * self.per_key;
        let row = self.keys.get(at..at + self.per_key)?;
        // Shift is the second sign on a key, another layout the third and fourth.
        let group = (state >> 13 & 3) as usize * 2;
        let shift = (state & 1) as usize;
        let sym = |i: usize| row.get(i).copied().filter(|s| *s != 0);
        let s = sym(group + shift).or_else(|| sym(group)).or_else(|| sym(shift)).or_else(|| sym(0))?;
        if state & 4 != 0 {
            return matches!(s, 0x63 | 0x71).then_some(Event::Quit);
        }
        Some(match s {
            0xff0d | 0xff8d => Event::Enter,
            0xff1b => Event::Back,
            0xff08 => Event::Erase,
            0xff09 => Event::Tab,
            0xff50 | 0xff95 => Event::Home,
            0xff51 | 0xff96 => Event::Left,
            0xff52 | 0xff97 => Event::Up,
            0xff53 | 0xff98 => Event::Right,
            0xff54 | 0xff99 => Event::Down,
            0xff55 | 0xff9a => Event::PageUp,
            0xff56 | 0xff9b => Event::PageDown,
            0xff57 | 0xff9c => Event::End,
            0x20..=0x7e | 0xa0..=0xff => Event::Key(char::from_u32(s)?),
            0x0100_0100..=0x0110_ffff => Event::Key(char::from_u32(s - 0x0100_0000)?),
            _ => return None,
        })
    }
}

impl Screen for Window {
    fn size(&self) -> (usize, usize) {
        self.size
    }

    fn place(&self) -> Option<Place> {
        let t = self.x.translate_coordinates(self.id, self.root, 0, 0).ok()?.reply().ok()?;
        Some(Place { w: self.size.0 as u16, h: self.size.1 as u16, at: Some((t.dst_x, t.dst_y)) })
    }

    fn hidden(&self) -> bool {
        self.covered
    }

    fn show(&mut self, c: &Canvas, _: Colours) -> io::Result<()> {
        let before = (self.painter.w, self.painter.h);
        for a in self.painter.paint(c) {
            self.send(a)?;
        }
        if before != (self.painter.w, self.painter.h) {
            // What is left over at the right and below after a change of size.
            let (w, h) = (self.painter.w as i16, self.painter.h as i16);
            self.x.clear_area(false, self.id, w, 0, 0, 0).map_err(bad)?;
            self.x.clear_area(false, self.id, 0, h, 0, 0).map_err(bad)?;
        }
        self.x.flush().map_err(bad)
    }

    fn wait(&mut self, longest: Duration) -> io::Result<Vec<Event>> {
        let mut out: Vec<Event> = vec![];
        let mut first = self.x.poll_for_event().map_err(bad)?;
        if first.is_none() {
            let ms = longest.as_millis().min(60_000) as i32 + 1;
            let [_, signal] = sys::wait([self.x.stream().as_raw_fd(), self.signals], ms);
            if signal.read && sys::next_signal(self.signals).is_some_and(|s| s != libc::SIGCONT && s != libc::SIGWINCH)
            {
                return Ok(vec![Event::Quit]);
            }
            first = self.x.poll_for_event().map_err(bad)?;
        }
        while let Some(e) = first {
            if let Some(e) = self.event(e)? {
                // Of a mouse on its way only where it is now matters.
                if matches!((out.last(), e), (Some(Event::Hover(..)), Event::Hover(..))) {
                    out.pop();
                }
                out.push(e);
            }
            first = self.x.poll_for_event().map_err(bad)?;
        }
        Ok(out)
    }
}
