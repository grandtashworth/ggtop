//! The first page: whichever panels the person wants, and choosing them.

use super::*;
use crate::findings::calm;
use crate::panels::{Panel, grid};

/// A number of a list of bars.
type Bar = (String, f64, String, Ink);

impl App {
    /// Small, and only panels: then they get all the room, without a title or keys.
    pub(super) fn is_bare(&self, w: usize, h: usize) -> bool {
        let first = self.pages.len() == 1 && self.editing.is_none();
        let quiet = self.ask.is_none() && self.say.is_none() && !self.help;
        first && quiet && (h < 14 || w < 46)
    }

    pub(super) fn draw_now(&mut self, c: &mut Canvas, a: Area, page: &mut Page) {
        let mut y = a.y;
        let gap = usize::from(a.h > 12);
        if self.panels.contains(&Panel::Summary) {
            y = self.draw_summary(c, a, page) + gap;
        }
        let cards: Vec<Panel> = self.panels.iter().copied().filter(|p| p.is_card()).collect();
        let list = self.panels.contains(&Panel::Programs);
        let (places, used) = grid(below(a, y), cards.len(), list);
        for (p, place) in cards.iter().zip(&places) {
            self.draw_panel(c, *place, *p, page);
        }
        y += used;
        page.order = self.hits.iter().map(|h| h.1.clone()).filter(|t| !matches!(t, To::Crumb(_))).collect();
        let gap = if used > 0 { gap } else { 0 };
        let left = (a.y + a.h).saturating_sub(y + gap);
        if list && left >= 2 {
            let list: Vec<Program> = self.table.programs.iter().take(left - 1).cloned().collect();
            self.programs(c, Area::new(a.x, y + gap, a.w, left), &list, page, false);
        }
        if self.panels.is_empty() {
            c.put(a.x, a.y, a.w, "No panels. Press e to choose some.", Ink::Dim, false);
        }
    }

    fn draw_summary(&mut self, c: &mut Canvas, a: Area, page: &Page) -> usize {
        let mut y = a.y;
        if self.found.is_empty() {
            c.put(a.x, y, 2, "●", Ink::Good, false);
            c.put(a.x + 2, y, a.w.saturating_sub(2), &calm(&self.system), Ink::Text, false);
            return y + 1;
        }
        let most = match a.h {
            0..8 => 1,
            8..20 => 2,
            _ => 4,
        };
        for i in 0..self.found.len().min(most) {
            let f = &self.found[i];
            let ink = if f.level == Level::Bad { Ink::Bad } else { Ink::Watch };
            let to = To::Finding(i);
            let line = Area::new(a.x, y, a.w, 1);
            c.put(a.x, y, 2, "▲", ink, false);
            c.put(a.x + 2, y, a.w.saturating_sub(4), &f.text, Ink::Text, false);
            c.put(a.x + a.w - 1, y, 1, "›", Ink::Dim, false);
            if page.chosen.as_ref() == Some(&to) {
                c.fill(line, Back::Chosen);
            }
            self.hits.push((line, to));
            y += 1;
        }
        y
    }

    /// `notes` in order of weight: what does not fit is left out from the end.
    #[allow(clippy::too_many_arguments)]
    fn card(
        &mut self,
        c: &mut Canvas,
        a: Area,
        p: Panel,
        title: &str,
        value: &str,
        notes: &[String],
        page: &Page,
    ) -> Area {
        let to = To::Panel(p);
        c.frame(a, page.chosen.as_ref() == Some(&to));
        let end = a.x + a.w - 2;
        let mut x = a.x + 2;
        x += c.put(x, a.y, a.w - 4, &format!(" {title} "), Ink::Text, true);
        if !value.is_empty() {
            x += c.put(x, a.y, end.saturating_sub(x), &format!("{value} "), Ink::Accent, true);
        }
        let notes: Vec<&String> = notes.iter().filter(|n| !n.is_empty()).collect();
        for n in (1..=notes.len()).rev() {
            let note = format!(" {} ", notes[..n].iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" · "));
            let wide = note.chars().count();
            if x + wide <= end {
                c.put(end - wide, a.y, wide, &note, Ink::Dim, false);
                break;
            }
        }
        self.hits.push((a, to));
        Area::new(a.x + 2, a.y + 1, a.w - 4, a.h - 2)
    }

    fn draw_panel(&mut self, c: &mut Canvas, a: Area, p: Panel, page: &Page) {
        let s = &self.system;
        let all = |h: &crate::system::History| h.0.iter().copied().collect::<Vec<f32>>();
        match p {
            Panel::Cpu => {
                let notes = [
                    s.heat.map_or(String::new(), |h| format!("{h:.0}°C")),
                    many(s.cores.len(), "core", "cores"),
                    format!("load {:.2}", s.load[0]),
                ];
                let (value, line, ink) = (part(s.all.busy()), all(&s.cpu_line), heat(s.cpu_line.recent(3)));
                let g = self.card(c, a, p, "Processor", &value, &notes, page);
                c.graph(g, &line, ink);
            }
            Panel::Memory => {
                let m = &s.memory;
                let swap = if m.swap_used() > 0 { format!("{} in swap", bytes(m.swap_used())) } else { String::new() };
                let notes = [format!("{} of {}", bytes(m.used()), bytes(m.total)), swap];
                let (value, line, ink) = (part(m.share()), all(&s.memory_line), heat(m.share() - 0.05));
                let g = self.card(c, a, p, "Memory", &value, &notes, page);
                c.graph(g, &line, ink);
            }
            Panel::Disk => {
                let real = || s.disks.iter().filter(|d| d.is_real());
                let busiest = real().max_by(|a, b| a.busy.total_cmp(&b.busy));
                let name = |d: &crate::system::Disk| if d.busy > 0.01 { d.name.clone() } else { String::new() };
                let notes = busiest.map_or(vec![], |d| vec![format!("{:.0}% busy", d.busy * 100.0), name(d)]);
                let two = [
                    ("read", real().map(|d| d.read).sum(), scaled(s.read_line.0.iter(), 1e6)),
                    ("written", real().map(|d| d.write).sum(), scaled(s.write_line.0.iter(), 1e6)),
                ];
                let g = self.card(c, a, p, "Disk", "", &notes, page);
                pair(c, g, two);
            }
            Panel::Net => {
                let (down, up) = s.traffic();
                let two =
                    [("↓ in", down, scaled(s.down_line.0.iter(), 1e5)), ("↑ out", up, scaled(s.up_line.0.iter(), 1e5))];
                let notes = [s.signal.as_ref().map_or(String::new(), |(_, d)| format!("Wi-Fi {}", hears(*d)))];
                let g = self.card(c, a, p, "Network", "", &notes, page);
                pair(c, g, two);
            }
            Panel::Gpu => self.draw_gpu_panel(c, a, page),
            Panel::Cores => {
                let speed = self.speeds.iter().sum::<f64>() / self.speeds.len().max(1) as f64;
                let notes = [if speed > 0.0 { format!("{speed:.1} GHz") } else { String::new() }];
                let bars: Vec<Bar> = (s.cores.iter().enumerate())
                    .map(|(i, k)| (format!("{i:>2}"), k.busy(), part(k.busy()), heat(k.busy())))
                    .collect();
                let value = part(s.all.busy());
                let g = self.card(c, a, p, "Cores", &value, &notes, page);
                bar_list(c, g, &bars, 2);
            }
            Panel::Heat => {
                let bars = self.sensor_bars(false);
                let notes = [self.sensors.power.map_or(String::new(), |w| format!("processor {w:.0} W"))];
                let g = self.card(c, a, p, "Sensors", "", &notes, page);
                bar_list(c, g, &bars, 12);
            }
            Panel::Space => {
                let bars: Vec<Bar> = (s.spaces.iter())
                    .map(|f| (f.path.clone(), f.full(), format!("{} left", bytes(f.left)), heat(f.full())))
                    .collect();
                let g = self.card(c, a, p, "Space", "", &[], page);
                if bars.is_empty() {
                    c.put(g.x, g.y, g.w, "No disks are in use here.", Ink::Dim, false);
                }
                bar_list(c, g, &bars, 14);
            }
            Panel::Waiting => {
                let bars: Vec<Bar> = ["Processor", "Memory", "Disk"]
                    .iter()
                    .zip(s.pressure)
                    .filter_map(|(n, p)| Some((n.to_string(), p?.some, part(p?.some), heat(p?.some * 2.5))))
                    .collect();
                let g = self.card(c, a, p, "Waiting for", "", &["share of the last 10 s".into()], page);
                if bars.is_empty() {
                    c.put(g.x, g.y, g.w, "This kernel does not say.", Ink::Dim, false);
                }
                bar_list(c, g, &bars, 9);
            }
            Panel::Summary | Panel::Programs => {}
        }
    }

    fn draw_gpu_panel(&mut self, c: &mut Canvas, a: Area, page: &Page) {
        let Some(g) = self.gpus.all.first() else {
            let g = self.card(c, a, Panel::Gpu, "Graphics", "", &[], page);
            c.put(g.x, g.y, g.w, "No graphics card was found.", Ink::Dim, false);
            return;
        };
        let unit = |v: Option<f64>, u: &str| v.map_or(String::new(), |v| format!("{v:.0}{u}"));
        let memory = if g.total > 0 { format!("{} of {}", bytes(g.used), bytes(g.total)) } else { String::new() };
        let notes = [unit(g.heat, "°C"), memory, unit(g.power, " W"), g.fan_note(), unit(g.clock, " MHz")];
        let value = match g.busy {
            _ if g.asleep => "asleep".into(),
            Some(b) => part(b),
            None => String::new(),
        };
        let busy: Vec<f32> = g.line.0.iter().copied().collect();
        let held: Vec<f32> = g.memory_line.0.iter().copied().collect();
        let (ink, share, total) = (heat(g.line.recent(3) - 0.2), g.memory_share(), g.total);
        let none = g.busy.is_none();
        let name = g.name.clone();
        let others: Vec<Bar> = (self.gpus.all.iter().skip(1))
            .map(|g| {
                (
                    g.name.clone(),
                    g.busy.unwrap_or(0.0),
                    if g.asleep { "asleep".into() } else { part(g.busy.unwrap_or(0.0)) },
                    Ink::Accent,
                )
            })
            .collect();
        let missing = self.gpus.no_tool;
        let mut g = self.card(c, a, Panel::Gpu, if a.w < 50 { "GPU" } else { &name }, &value, &notes, page);
        if none {
            let t = if missing { "NVIDIA's own tool, nvidia-smi, is not installed." } else { "Measuring." };
            c.put(g.x, g.y, g.w, t, Ink::Dim, false);
            return;
        }
        // A second card, where there is room, as one line.
        let extra = others.len().min(g.h.saturating_sub(3));
        if extra > 0 {
            bar_list(c, Area::new(g.x, g.y + g.h - extra, g.w, extra), &others[..extra], 16);
            g.h -= extra;
        }
        if total > 0 && g.w >= 24 && g.h >= 2 {
            let half = (g.w - 2) / 2;
            c.put(g.x, g.y, half, "busy", Ink::Dim, false);
            let n = c.put(g.x + half + 2, g.y, half, "memory ", Ink::Dim, false);
            c.put(g.x + half + 2 + n, g.y, half - n.min(half), &part(share), Ink::Text, false);
            c.graph(Area::new(g.x, g.y + 1, half, g.h - 1), &busy, ink);
            c.graph(Area::new(g.x + half + 2, g.y + 1, half, g.h - 1), &held, heat(share - 0.05));
        } else {
            c.graph(g, &busy, ink);
        }
    }

    // ---- choosing panels

    /// The panels that are shown, in their order, then the rest.
    fn choices(&self) -> Vec<Panel> {
        let rest = Panel::ALL.into_iter().filter(|p| !self.panels.contains(p));
        self.panels.iter().copied().chain(rest).collect()
    }

    pub(super) fn edit(&mut self, e: Event) {
        let Some(at) = self.editing else { return };
        let all = self.choices();
        let p = all[at.min(all.len() - 1)];
        let shown = self.panels.iter().position(|q| *q == p);
        let mut go = at;
        match e {
            Event::Up => go = at.saturating_sub(1),
            Event::Down => go = (at + 1).min(all.len() - 1),
            Event::Key(' ') | Event::Enter => self.toggle(p),
            Event::Left | Event::Key('-') => {
                if let Some(i) = shown.filter(|i| *i > 0) {
                    self.panels.swap(i, i - 1);
                    go = i - 1;
                }
            }
            Event::Right | Event::Key('+') => {
                if let Some(i) = shown.filter(|i| i + 1 < self.panels.len()) {
                    self.panels.swap(i, i + 1);
                    go = i + 1;
                }
            }
            Event::Click(x, y) => match self.hits.iter().find(|h| h.0.has(x, y)).map(|h| h.1.clone()) {
                Some(To::Row(i)) => {
                    self.toggle(all[i]);
                    // It has moved: the hand stays on what it chose.
                    go = self.choices().iter().position(|q| *q == all[i]).unwrap_or(0);
                }
                _ => return self.editing = None,
            },
            Event::Back | Event::Erase | Event::Key('e' | 'q') => return self.editing = None,
            Event::Key('s') => {
                self.editing = None;
                return self.ask = Some(Ask::Save(String::new()));
            }
            _ => {}
        }
        if matches!(e, Event::Enter | Event::Key(' ')) {
            go = self.choices().iter().position(|q| *q == p).unwrap_or(0);
        }
        self.editing = Some(go);
    }

    fn toggle(&mut self, p: Panel) {
        if self.panels.contains(&p) {
            self.panels.retain(|q| *q != p);
        } else {
            self.panels.push(p);
            // What it shows was perhaps never looked at.
            self.refresh();
        }
    }

    pub(super) fn remove_chosen(&mut self) {
        match self.page().chosen.clone() {
            Some(To::Panel(p)) => {
                self.panels.retain(|q| *q != p);
                self.page().chosen = None;
                self.say(format!("Removed {}. e brings it back, s keeps it so.", p.name()));
            }
            _ => self.say("Choose a panel first, or press e.".into()),
        }
    }

    pub(super) fn draw_edit(&mut self, c: &mut Canvas, a: Area) {
        let at = self.editing.unwrap_or(0);
        let top = (at + 4).saturating_sub(a.h);
        c.put(a.x, a.y, a.w, "Panels on the first page", Ink::Text, true);
        for (i, p) in self.choices().into_iter().enumerate().skip(top) {
            let y = a.y + 2 + i - top;
            if y >= a.y + a.h {
                break;
            }
            let on = self.panels.contains(&p);
            c.put(a.x, y, 4, if on { "[x]" } else { "[ ]" }, if on { Ink::Accent } else { Ink::Dim }, on);
            c.put(a.x + 4, y, 10, p.name(), if on { Ink::Text } else { Ink::Dim }, on);
            c.put(a.x + 15, y, a.w.saturating_sub(15), p.about(), Ink::Dim, false);
            let line = Area::new(a.x, y, a.w, 1);
            if i == at {
                c.fill(line, Back::Chosen);
            }
            self.hits.push((line, To::Row(i)));
        }
    }
}

/// How well a radio hears, in words.
pub(super) fn hears(dbm: f64) -> &'static str {
    match dbm {
        d if d > -60.0 => "strong",
        d if d > -72.0 => "good",
        d if d > -80.0 => "weak",
        _ => "very weak",
    }
}

/// Names, bars and numbers, in as many columns as they need.
fn bar_list(c: &mut Canvas, a: Area, bars: &[Bar], name: usize) {
    if a.h == 0 || bars.is_empty() {
        return;
    }
    let longest = bars.iter().map(|b| b.0.chars().count()).max().unwrap_or(0);
    let name = longest.min(a.w * 2 / 5).max(name);
    let value = bars.iter().map(|b| b.2.chars().count()).max().unwrap_or(4).max(4);
    let least = name + value + 7;
    let columns = bars.len().div_ceil(a.h).min((a.w / least).max(1));
    let wide = a.w / columns;
    for (i, (n, share, v, ink)) in bars.iter().enumerate().take(columns * a.h) {
        let (x, y) = (a.x + i / a.h * wide, a.y + i % a.h);
        let w = wide - usize::from(columns > 1) * 2;
        c.put(x, y, name.min(w), n, Ink::Dim, false);
        let bar = w.saturating_sub(name + value + 2);
        if bar >= 3 {
            c.bar(x + name + 1, y, bar, *share, *ink);
        }
        c.put_right(x + w - value.min(w), y, value.min(w), v, Ink::Text, false);
    }
}
