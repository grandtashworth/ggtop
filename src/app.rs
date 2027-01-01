//! The pages, and the way down from one to the next.

mod devices;
mod now;

use crate::budget::{Job, Own};
use crate::canvas::{Area, Back, Canvas, Ink};
use crate::findings::{About, Finding, Level, findings};
use crate::gpu::Gpus;
use crate::input::{Colours, Event, Place};
use crate::inside::{self, Deepest, Inside, Link, ROOT_ONLY, waiting_for};
use crate::panels::Panel;
use crate::prefs::{Keep, Layout};
use crate::sensors::Sensors;
use crate::system::System;
use crate::table::{Program, Table};
use crate::text::{bytes, count, many, rate, span};
use crate::{prefs, sys};
use std::time::Duration;

/// Something that can be chosen, and where it leads.
#[derive(Clone, PartialEq, Debug)]
enum To {
    Cpu,
    Memory,
    Disk,
    Net,
    Gpu,
    Sensors,
    Panel(Panel),
    Program(String),
    Process(i32, u64),
    Thread(i32),
    Finding(usize),
    Row(usize),
    Tab(usize),
    Crumb(usize),
}

enum View {
    Now,
    Cpu,
    Memory,
    Disk,
    Net,
    Gpu,
    Sensors,
    Program(String),
    Process(Box<Inside>),
    Thread(i32, i32, Option<Box<Deepest>>),
}

struct Page {
    view: View,
    chosen: Option<To>,
    chosen_at: usize,
    top: usize,
    tab: usize,
    order: Vec<To>,
    by_memory: bool,
}

struct Col(&'static str, usize, bool, usize);

enum Ask {
    End {
        pid: i32,
        started: u64,
        name: String,
    },
    /// The name typed so far. None means: as ggtop starts.
    Save(String),
}

pub struct App {
    pub system: System,
    pub table: Table,
    pub gpus: Gpus,
    sensors: Sensors,
    pub panels: Vec<Panel>,
    /// The name of the layout on show.
    pub layout: String,
    /// Where the window is, if there is one.
    pub place: Option<Place>,
    /// Choosing panels, at this one.
    editing: Option<usize>,
    /// How fast each core runs, in GHz.
    speeds: Vec<f64>,
    pub colours: Colours,
    recoloured: bool,
    own: Own,
    pages: Vec<Page>,
    hits: Vec<(Area, To)>,
    found: Vec<Finding>,
    find: String,
    finding: bool,
    help: bool,
    single: bool,
    ask: Option<Ask>,
    say: Option<(String, u8)>,
    links: Vec<(Link, Option<(i32, String)>)>,
    look: Job,
    io: Job,
    deep: Job,
    dear: Job,
    warm: Job,
    soon: bool,
    /// The next look is the second one that shares need.
    again: bool,
    pub quit: bool,
    /// Looks come faster than they would: what that costs says nothing.
    pub hurried: bool,
}

const TABS: [&str; 5] = ["Threads", "Files", "Connections", "Memory", "Limits"];
pub const BEAT: Duration = Duration::from_millis(2000);

fn heat(share: f64) -> Ink {
    match share {
        s if s > 0.9 => Ink::Bad,
        s if s > 0.7 => Ink::Watch,
        _ => Ink::Accent,
    }
}

fn percent(v: f64) -> String {
    match v * 100.0 {
        p if p < 0.05 => "·".into(),
        p if p < 9.95 => format!("{p:.1}%"),
        p => format!("{p:.0}%"),
    }
}

/// In a sentence nothing is said as 0%.
fn part(v: f64) -> String {
    if v < 0.0005 { "0%".into() } else { percent(v) }
}

/// Fits the graph to its highest value, but never makes a mountain of a molehill.
fn scaled<'a>(line: impl Iterator<Item = &'a f32>, least: f32) -> Vec<f32> {
    let v: Vec<f32> = line.copied().collect();
    let most = v.iter().copied().fold(least, f32::max);
    v.into_iter().map(|x| x / most).collect()
}

impl App {
    pub fn new(colours: Colours) -> App {
        let gpus = Gpus::find();
        App {
            system: System::new(),
            table: Table::new(),
            panels: Panel::usual(!gpus.all.is_empty()),
            gpus,
            sensors: Sensors::default(),
            layout: String::new(),
            place: None,
            editing: None,
            speeds: vec![],
            colours,
            recoloured: false,
            own: Own::new(),
            pages: vec![Page::new(View::Now)],
            hits: vec![],
            found: vec![],
            find: String::new(),
            finding: false,
            help: false,
            single: false,
            ask: None,
            say: None,
            links: vec![],
            look: Job::new(2.0, 0.55),
            io: Job::new(2.0, 0.2),
            deep: Job::new(2.0, 0.15),
            dear: Job::new(6.0, 0.15),
            warm: Job::new(6.0, 0.1),
            soon: true,
            again: false,
            quit: false,
            hurried: false,
        }
    }

    fn page(&mut self) -> &mut Page {
        self.pages.last_mut().expect("the first page is never closed")
    }

    fn page_ref(&self) -> &Page {
        self.pages.last().expect("the first page is never closed")
    }

    // ---- looking

    /// How long until the next look.
    pub fn beat(&mut self) -> Duration {
        // Shares need two looks. After something was opened the second comes quickly.
        if std::mem::take(&mut self.soon) { Duration::from_millis(400) } else { BEAT }
    }

    pub fn tick(&mut self) {
        self.system.look();
        if std::mem::take(&mut self.again) {
            self.io.soon();
            self.deep.soon();
        }
        // Panels that are not on show cost nothing.
        let first = self.pages.len() == 1;
        let on = |p| first && self.panels.contains(&p);
        let (gpu, warm) = (matches!(self.page_ref().view, View::Gpu), matches!(self.page_ref().view, View::Sensors));
        let (summary, cores) = (on(Panel::Summary), on(Panel::Cores));
        let needs_table = !first || summary || on(Panel::Programs);
        let needs_gpu = gpu || warm || on(Panel::Gpu) || on(Panel::Heat);
        if needs_table {
            if self.table.looks() == 1 {
                self.look.soon();
            }
            if self.look.due() || self.table.looks() == 0 {
                self.look.run(|| sys::raised(|| self.table.look()));
            }
        }
        // Started outside of `raised`: NVIDIA's tool runs with the person's own rights.
        self.gpus.look(needs_gpu, gpu);
        if gpu && self.dear.due() {
            let pids: Vec<i32> = self.table.all.values().filter(|p| !p.kernel).map(|p| p.pid).collect();
            self.dear.run(|| sys::raised(|| self.gpus.look_users(&pids)));
        }
        if (warm || on(Panel::Heat)) && self.warm.due() {
            self.warm.run(|| sys::raised(|| self.sensors.look()));
        }
        if cores || matches!(self.page_ref().view, View::Cpu) {
            self.speeds = speeds(self.system.cores.len());
        }
        let page = self.pages.last_mut().expect("the first page is never closed");
        let tab = page.tab;
        match &mut page.view {
            View::Disk if self.io.due() => {
                self.io.run(|| sys::raised(|| self.table.look_io()));
            }
            View::Net if self.dear.due() => {
                let table = &self.table;
                self.links = self.dear.run(|| {
                    let owner = sys::raised(inside::owners);
                    let name = |i: &Link| {
                        let pid = *owner.get(&i.inode)?;
                        Some((pid, table.all.get(&pid)?.program.clone()))
                    };
                    let mut all: Vec<_> = inside::links(&crate::proc::proc("net"))
                        .into_iter()
                        .filter(|l| l.inode != 0 || l.state == "connected")
                        .map(|l| {
                            let n = name(&l);
                            (l, n)
                        })
                        .collect();
                    all.truncate(5000);
                    all
                });
            }
            View::Process(p) => {
                if self.deep.due() {
                    self.deep.run(|| {
                        sys::raised(|| {
                            p.read_facts();
                            if tab == 0 {
                                p.read_threads();
                            }
                        });
                    });
                }
                if self.dear.due() {
                    self.dear.run(|| {
                        sys::raised(|| {
                            p.read_share();
                            match tab {
                                1 => p.read_files(),
                                2 => p.read_links(),
                                3 => p.read_parts(),
                                4 => p.read_limits(),
                                _ => {}
                            }
                        });
                    });
                }
            }
            View::Thread(pid, tid, d) if self.deep.due() => {
                self.deep.run(|| {
                    *d = sys::raised(|| Deepest::look(*pid, *tid, d.take().map(|d| *d))).map(Box::new);
                });
            }
            _ => {}
        }
        if summary || !first {
            self.found = findings(&self.system, &self.table, &self.gpus);
        }
        self.own.look(&self.gpus.helpers(), self.gpus.spent);
        if let Some((_, left)) = &mut self.say {
            *left -= 1;
            if *left == 0 {
                self.say = None;
            }
        }
    }

    // ---- moving

    fn open(&mut self, to: To) {
        let view = match to {
            To::Cpu => View::Cpu,
            To::Memory => View::Memory,
            To::Disk => View::Disk,
            To::Net | To::Panel(Panel::Net) => View::Net,
            To::Gpu | To::Panel(Panel::Gpu) => View::Gpu,
            To::Sensors | To::Panel(Panel::Heat) => View::Sensors,
            To::Panel(Panel::Memory) => View::Memory,
            To::Panel(Panel::Disk | Panel::Space) => View::Disk,
            To::Panel(_) => View::Cpu,
            To::Finding(i) => {
                let to = match self.found.get(i).map(|f| &f.about) {
                    Some(About::Memory) => To::Memory,
                    Some(About::Disk) => To::Disk,
                    Some(About::Net) => To::Net,
                    Some(About::Program(p)) => To::Program(p.clone()),
                    Some(About::Cpu) => To::Cpu,
                    Some(About::Gpu) => To::Gpu,
                    None => return,
                };
                return self.open(to);
            }
            To::Program(name) => {
                let mut of = self.table.all.values().filter(|p| p.program == name);
                match (of.next(), of.next()) {
                    (None, _) => return,
                    // Only one process: a list of one would be a step for nothing.
                    (Some(p), None) => View::Process(Box::new(Inside::new(p.pid, p.started))),
                    _ => View::Program(name),
                }
            }
            To::Process(pid, started) => View::Process(Box::new(Inside::new(pid, started))),
            To::Thread(tid) => match &self.page().view {
                View::Process(p) => View::Thread(p.pid, tid, None),
                _ => return,
            },
            To::Tab(i) => return self.go_tab(i),
            To::Crumb(i) => {
                self.pages.truncate(i + 1);
                return self.refresh();
            }
            To::Row(_) => return,
        };
        self.stop_finding();
        self.pages.push(Page::new(view));
        self.refresh();
    }

    fn go_tab(&mut self, i: usize) {
        let p = self.page();
        (p.tab, p.chosen, p.top) = (i, None, 0);
        self.refresh();
    }

    fn back(&mut self) {
        if self.pages.len() > 1 {
            self.stop_finding();
            self.pages.pop();
            self.refresh();
        }
    }

    fn stop_finding(&mut self) {
        self.finding = false;
        self.find.clear();
    }

    /// Something else is on the page now: look at it at once.
    fn refresh(&mut self) {
        self.deep.soon();
        self.dear.soon();
        self.io.soon();
        self.soon = true;
        let quick = std::mem::replace(&mut self.look, Job::new(1e6, 1.0));
        self.look.run(|| ());
        self.tick();
        self.look = quick;
        self.again = true;
    }

    fn step(&mut self, by: isize) {
        let p = self.page();
        if p.order.is_empty() {
            return;
        }
        let last = p.order.len() as isize - 1;
        let at = match p.chosen.as_ref().and_then(|c| p.order.iter().position(|o| o == c)) {
            Some(i) => (i as isize).saturating_add(by).clamp(0, last),
            None if by == isize::MAX => last,
            None => 0,
        };
        p.chosen = Some(p.order[at as usize].clone());
    }

    /// On the first page things stand beside each other.
    fn walk(&mut self, dx: isize, dy: isize) {
        let mid = |a: &Area| ((a.x * 2 + a.w) as isize, (a.y * 2 + a.h) as isize * 2);
        let chosen = self.page().chosen.clone();
        let free = |t: &To| !matches!(t, To::Crumb(_));
        let next = match self.hits.iter().find(|h| Some(&h.1) == chosen.as_ref()) {
            None => self.hits.iter().find(|h| free(&h.1)),
            Some((from, _)) => {
                let (fx, fy) = mid(from);
                self.hits
                    .iter()
                    .filter(|h| free(&h.1))
                    .filter_map(|h| {
                        let (x, y) = mid(&h.0);
                        let (ahead, aside) = if dx != 0 { ((x - fx) * dx, y - fy) } else { ((y - fy) * dy, x - fx) };
                        // Across: only what is on the same level.
                        let near = dx == 0 || h.0.y < from.y + from.h && from.y < h.0.y + h.0.h;
                        (ahead > 0 && near).then_some((ahead * 4 + aside.abs(), h))
                    })
                    .min_by_key(|h| h.0)
                    .map(|h| h.1)
            }
        };
        if let Some(h) = next {
            let to = Some(h.1.clone());
            self.page().chosen = to;
        }
    }

    pub fn handle(&mut self, e: Event) {
        if let Event::Hover(x, y) = e {
            let over = self.hits.iter().find(|h| h.0.has(x, y)).map(|h| h.1.clone());
            if let Some(to) = over.filter(|t| !matches!(t, To::Crumb(_) | To::Tab(_))) {
                self.page().chosen = Some(to);
            }
            return;
        }
        if e == Event::Quit {
            self.quit = true;
            return;
        }
        if let Some(ask) = self.ask.take() {
            return self.answer(ask, e);
        }
        self.say = None;
        if self.editing.is_some() {
            return self.edit(e);
        }
        if self.help {
            self.help = false;
            return;
        }
        if self.finding {
            match e {
                Event::Key(c) => {
                    self.find.push(c);
                    return;
                }
                Event::Erase => {
                    self.find.pop();
                    return;
                }
                Event::Back => return self.stop_finding(),
                Event::Enter if self.page().chosen.is_none() => self.step(0),
                _ => {}
            }
        }
        let first = matches!(self.page().view, View::Now);
        let tabs = matches!(self.page().view, View::Process(_));
        match e {
            Event::Up if first => self.walk(0, -1),
            Event::Down if first => self.walk(0, 1),
            Event::Left if first => self.walk(-1, 0),
            Event::Right if first => self.walk(1, 0),
            Event::Up => self.step(-1),
            Event::Down => self.step(1),
            Event::PageUp => self.step(-15),
            Event::PageDown => self.step(15),
            Event::Home => self.step(isize::MIN),
            Event::End => self.step(isize::MAX),
            Event::Left | Event::Right | Event::Tab if tabs => {
                let n = TABS.len();
                let by = if e == Event::Left { n - 1 } else { 1 };
                let t = (self.page().tab + by) % n;
                self.go_tab(t);
            }
            Event::Tab => {
                let n = self.page().order.len();
                let p = self.page();
                let last = p.chosen.as_ref() == p.order.last();
                if n > 0 && last { self.step(isize::MIN) } else { self.step(1) }
            }
            Event::Left | Event::Back | Event::Erase => self.back(),
            Event::Enter | Event::Right => {
                if let Some(to) = self.page().chosen.clone() {
                    self.open(to);
                }
            }
            Event::Click(x, y) => {
                let hit = self.hits.iter().find(|h| h.0.has(x, y)).map(|h| h.1.clone());
                if let Some(to) = hit {
                    if !matches!(to, To::Crumb(_) | To::Tab(_)) {
                        self.page().chosen = Some(to.clone());
                    }
                    self.open(to);
                }
            }
            Event::Key(c) => self.key(c),
            _ => {}
        }
    }

    fn key(&mut self, c: char) {
        match c {
            'q' => self.quit = true,
            '?' | 'h' => self.help = true,
            '5' | 'u' => self.open_from_top(To::Gpu),
            '6' | 't' => self.open_from_top(To::Sensors),
            'e' => {
                self.stop_finding();
                self.pages.truncate(1);
                self.editing = Some(0);
            }
            'x' if self.pages.len() == 1 => self.remove_chosen(),
            'j' => self.handle(Event::Down),
            ' ' => self.handle(Event::Enter),
            '1' | 'p' => self.open_from_top(To::Cpu),
            '2' | 'm' => self.open_from_top(To::Memory),
            '3' | 'd' => self.open_from_top(To::Disk),
            '4' | 'n' => self.open_from_top(To::Net),
            '/' => {
                if matches!(self.page().view, View::Now) {
                    self.open(To::Cpu);
                }
                self.finding = true;
                self.page().chosen = None;
            }
            'o' => {
                let p = self.page();
                p.by_memory = !p.by_memory;
                (p.top, p.chosen) = (0, None);
            }
            'g' => {
                self.single = !self.single;
                (self.page().top, self.page().chosen) = (0, None);
            }
            'c' => {
                self.colours = self.colours.next();
                self.recoloured = true;
                self.say(format!("Colours: {}. Press s to keep them.", self.colours.name()));
            }
            's' => self.ask = Some(Ask::Save(String::new())),
            'k' => self.ask_end(),
            _ => {}
        }
    }

    fn open_from_top(&mut self, to: To) {
        self.stop_finding();
        self.pages.truncate(1);
        self.open(to);
    }

    fn say(&mut self, s: String) {
        self.say = Some((s, 4));
    }

    fn ask_end(&mut self) {
        let page = self.pages.last().expect("the first page is never closed");
        let target = match (&page.view, &page.chosen) {
            (View::Process(p), _) => Some((p.pid, p.started)),
            (_, Some(To::Process(pid, started))) => Some((*pid, *started)),
            (_, Some(To::Program(name))) => {
                let name = name.clone();
                let of: Vec<_> = self.table.all.values().filter(|p| p.program == name).collect();
                if of.len() > 1 {
                    return self.say(format!("{name} has {} processes. Open it and choose one.", of.len()));
                }
                of.first().map(|p| (p.pid, p.started))
            }
            _ => None,
        };
        let Some((pid, started)) = target else {
            return self.say("Choose a process first.".into());
        };
        let Some(p) = self.table.all.get(&pid) else { return };
        if pid == 1 || p.kernel || !crate::proc::is_real() {
            return self.say(format!("{} is not something ggtop will end.", p.program));
        }
        self.ask = Some(Ask::End { pid, started, name: p.program.clone() });
    }

    fn answer(&mut self, ask: Ask, e: Event) {
        match (ask, e) {
            (Ask::End { pid, started, name }, Event::Key(k @ ('y' | 'f'))) => {
                let sig = if k == 'f' { libc::SIGKILL } else { libc::SIGTERM };
                let r = sys::signal(pid, sig, || inside::same(pid, started));
                self.say(match r {
                    Ok(()) if k == 'f' => format!("{name} ({pid}) was ended by force."),
                    Ok(()) => format!("{name} ({pid}) was asked to end."),
                    Err(e) if e.raw_os_error() == Some(libc::EPERM) => {
                        format!("{name} ({pid}) belongs to somebody else. Ending it needs sudo.")
                    }
                    Err(e) if e.raw_os_error() == Some(libc::ESRCH) => format!("{name} ({pid}) had already ended."),
                    Err(e) => format!("{name} ({pid}): {e}"),
                });
            }
            (Ask::Save(mut name), Event::Key(k)) => {
                if name.len() < 24 {
                    name.extend(k.to_lowercase());
                }
                self.ask = Some(Ask::Save(name));
            }
            (Ask::Save(mut name), Event::Erase) => {
                name.pop();
                self.ask = Some(Ask::Save(name));
            }
            (Ask::Save(name), Event::Enter) => {
                let r = prefs::save(&self.keep(&name), true);
                if r.is_ok() {
                    self.layout.clone_from(&name);
                }
                self.say(match r {
                    Ok(t) if name.is_empty() => t,
                    Ok(t) => format!("Start it with: ggtop {name}   {t}"),
                    Err(e) => e,
                });
            }
            _ => self.say("Nothing was changed.".into()),
        }
    }

    /// What `s` keeps: the panels, the place of the window, and colours if they were changed.
    fn keep(&self, name: &str) -> Vec<Keep> {
        let mut all = vec![Keep::Layout(name.into(), Layout { panels: self.panels.clone(), place: self.place })];
        if self.recoloured {
            all.push(Keep::Colours(self.colours));
        }
        all
    }

    /// Opens a process by number or a program by name.
    pub fn start_at(&mut self, what: &str) -> Result<(), String> {
        let to = match what.parse::<i32>() {
            Ok(pid) => self.table.all.get(&pid).map(|p| To::Process(p.pid, p.started)),
            Err(_) => {
                let low = what.to_lowercase();
                let found = |f: &dyn Fn(&str) -> bool| self.table.programs.iter().find(|p| f(&p.name.to_lowercase()));
                let p = found(&|n| n == low).or_else(|| found(&|n| n.contains(&low)));
                p.map(|p| To::Program(p.name.clone()))
            }
        };
        let to = to.ok_or_else(|| format!("Nothing called \"{what}\" is running."))?;
        self.open(to);
        Ok(())
    }

    // ---- drawing

    pub fn draw(&mut self, c: &mut Canvas, w: usize, h: usize) {
        c.clear(w, h);
        self.hits.clear();
        if self.is_bare(w, h) && w >= 12 && h >= 1 {
            let mut page = self.pages.pop().expect("the first page is never closed");
            self.draw_now(c, Area::new(0, 0, w, h), &mut page);
            self.pages.push(page);
            return;
        }
        if self.pages.len() == 1 && self.editing.is_none() && !self.help && w >= 12 && h >= 2 && (w < 46 || h < 12) {
            // A question or an answer takes the last line.
            let mut page = self.pages.pop().expect("the first page is never closed");
            self.draw_now(c, Area::new(0, 0, w, h - 1), &mut page);
            self.pages.push(page);
            return self.draw_foot(c);
        }
        if w < 46 || h < 12 {
            let s = format!("ggtop needs 46 x 12, this is {w} x {h}");
            c.put(0, 0, w, &s, Ink::Watch, false);
            return;
        }
        if self.help {
            self.draw_head(c);
            help(c);
            self.draw_foot(c);
            return;
        }
        self.draw_head(c);
        let body = Area::new(1, 2, w - 2, h - 3);
        if self.editing.is_some() {
            self.draw_edit(c, body);
            return self.draw_foot(c);
        }
        // The page is taken out while it is drawn, and put back.
        let mut page = self.pages.pop().expect("the first page is never closed");
        match &page.view {
            View::Now => self.draw_now(c, body, &mut page),
            View::Cpu => self.draw_cpu(c, body, &mut page),
            View::Memory => self.draw_memory(c, body, &mut page),
            View::Disk => self.draw_disk(c, body, &mut page),
            View::Net => self.draw_net(c, body, &mut page),
            View::Gpu => self.draw_gpu(c, body, &mut page),
            View::Sensors => self.draw_sensors(c, body, &mut page),
            View::Program(_) => self.draw_program(c, body, &mut page),
            View::Process(_) => self.draw_process(c, body, &mut page),
            View::Thread(..) => self.draw_thread(c, body, &mut page),
        }
        self.pages.push(page);
        self.draw_foot(c);
    }

    fn draw_head(&mut self, c: &mut Canvas) {
        let s = &self.system;
        let mut x = 1 + c.put(1, 0, 8, "ggtop", Ink::Accent, true);
        for (i, p) in self.pages.iter().enumerate() {
            let last = i + 1 == self.pages.len();
            let name = match &p.view {
                View::Now if !self.layout.is_empty() => self.layout.clone(),
                View::Now => "now".to_string(),
                View::Cpu => "processor".into(),
                View::Memory => "memory".into(),
                View::Disk => "disk".into(),
                View::Net => "network".into(),
                View::Gpu => "graphics".into(),
                View::Sensors => "sensors".into(),
                View::Program(n) => n.clone(),
                View::Process(p) => {
                    let n = self.table.all.get(&p.pid).map_or("ended", |p| &p.program);
                    format!("{n} {}", p.pid)
                }
                View::Thread(_, t, _) => format!("thread {t}"),
            };
            x += c.put(x, 0, 4, if i == 0 { "  " } else { " › " }, Ink::Dim, false);
            let n = c.put(x, 0, 30, &name, if last { Ink::Text } else { Ink::Dim }, last);
            if !last {
                self.hits.push((Area::new(x, 0, n, 1), To::Crumb(i)));
            }
            x += n;
        }
        let right = format!("{} · up {} · load {:.2}", s.host, span(s.uptime), s.load[0]);
        if x + 3 + right.chars().count() < c.w {
            c.put_right(x + 2, 0, c.w - x - 3, &right, Ink::Dim, false);
        }
    }

    fn draw_foot(&mut self, c: &mut Canvas) {
        let y = c.h - 1;
        let (text, ink) = match (&self.ask, &self.say) {
            (Some(Ask::End { pid, name, .. }), _) => {
                (format!("End {name} ({pid})?  y yes   f by force   any other key: no"), Ink::Watch)
            }
            (Some(Ask::Save(n)), _) => {
                let file = prefs::file().map_or("nowhere".into(), |f| f.to_string_lossy().into_owned());
                (
                    format!(
                        "Name for this layout: {n}_   Enter writes it in {file}   no name: the usual start   Esc no"
                    ),
                    Ink::Watch,
                )
            }
            (_, Some((s, _))) => (s.clone(), Ink::Watch),
            _ if self.editing.is_some() => {
                ("Space show or hide   Left Right move   s keep   Esc done".into(), Ink::Dim)
            }
            _ if self.finding => (format!("Find: {}_   Esc stop", self.find), Ink::Accent),
            _ => {
                let more = match self.page().view {
                    View::Now => "e panels   / find   s keep   ? help   q quit",
                    View::Process(_) => "Esc back   Tab next   k end it   ? help",
                    View::Thread(..) => "Esc back   ? help",
                    _ => "Esc back   / find   o order   g group   k end   ? help",
                };
                (format!("Enter open   {more}"), Ink::Dim)
            }
        };
        let share =
            if self.own.known { format!("{:.2}% of a core", self.own.share * 100.0) } else { "measuring".into() };
        let own = format!("ggtop itself {share}, {}", bytes(self.own.memory));
        let room = c.w - 2;
        let n = c.put(1, y, room, &text, ink, false);
        if n + own.len() + 3 < room {
            let ink = if self.own.share > crate::budget::BUDGET * 1.5 { Ink::Watch } else { Ink::Dim };
            c.put_right(n + 2, y, room - n - 1, &own, ink, false);
        }
    }

    fn draw_cpu(&mut self, c: &mut Canvas, a: Area, page: &mut Page) {
        let s = &self.system;
        let n = s.cores.len();
        let k = s.all;
        let parts = format!(
            "programs {}   kernel {}   devices {}   waiting for disk {}",
            part(k.user),
            part(k.system),
            part(k.interrupts),
            part(k.waiting)
        );
        let mut y = a.y;
        c.put(a.x, y, a.w, &format!("{} busy", part(k.busy())), heat(k.busy()), true);
        c.put_right(a.x + 14, y, a.w - 14, &format!("{} · Linux {}", s.model, s.kernel), Ink::Dim, false);
        y += 1;
        c.put(a.x, y, a.w, &parts, Ink::Dim, false);
        y += 1;
        let tall = (a.h / 5).clamp(2, 8);
        let line: Vec<f32> = s.cpu_line.0.iter().copied().collect();
        c.graph(Area::new(a.x, y, a.w, tall), &line, heat(s.cpu_line.recent(3)));
        y += tall + 1;
        // As many columns as the cores need, in at most a quarter of the page.
        let rows_most = (a.h / 4).max(1);
        let columns = n.div_ceil(rows_most).max(4.min(n.max(1))).min(a.w / 14);
        let wide = a.w / columns.max(1);
        let rows = n.div_ceil(columns.max(1)).min(rows_most);
        for (i, core) in s.cores.iter().enumerate().take(rows * columns) {
            let (x, y) = (a.x + i % columns * wide, y + i / columns);
            c.put(x, y, 4, &format!("{i:>2}"), Ink::Dim, false);
            c.bar(x + 3, y, wide.saturating_sub(10), core.busy(), heat(core.busy()));
            c.put_right(x + wide - 7, y, 5, &percent(core.busy()), Ink::Text, false);
        }
        y += rows;
        let wait =
            s.pressure[0].map_or(String::new(), |p| format!("   ready but no core free {} of the time", part(p.some)));
        let fast = self.speeds.iter().copied().fold(0.0, f64::max);
        let fast = if fast > 0.0 { format!("   up to {fast:.1} GHz now") } else { String::new() };
        let facts = format!(
            "{} switches a second   {:.0} new processes a second   load {:.2} {:.2} {:.2}{wait}{fast}   {} open files",
            count(s.switches as u64),
            s.started,
            s.load[0],
            s.load[1],
            s.load[2],
            count(s.open_files)
        );
        c.put(a.x, y, a.w, &facts, Ink::Dim, false);
        self.list_all(c, below(a, y + 2), page);
    }

    fn draw_memory(&mut self, c: &mut Canvas, a: Area, page: &mut Page) {
        let s = &self.system;
        let m = &s.memory;
        let mut y = a.y;
        let head =
            format!("{} of {} in use, {} can be had at once", bytes(m.used()), bytes(m.total), bytes(m.available));
        c.put(a.x, y, a.w, &head, heat(m.share() - 0.05), true);
        y += 1;
        let tall = (a.h / 6).clamp(1, 6);
        let line: Vec<f32> = s.memory_line.0.iter().copied().collect();
        c.graph(Area::new(a.x, y, a.w, tall), &line, heat(m.share() - 0.05));
        y += tall + 1;
        let swap_note = format!("in {} out {}", rate(s.swap_in), rate(s.swap_out));
        let rows = [
            ("Programs", m.programs, m.total, "what they work with"),
            ("Shared", m.shared, m.total, "used by several at once, and files kept in memory"),
            ("Cache", m.cache, m.total, "copies of files, given back when needed"),
            ("Kernel", m.kernel, m.total, "Linux itself"),
            ("Free", m.free, m.total, "used for nothing"),
            ("Swap", m.swap_used(), m.swap_total, &swap_note),
        ];
        for (name, n, of, note) in rows {
            let share = n as f64 / of.max(1) as f64;
            let bar = (a.w / 4).clamp(8, 40);
            c.put(a.x, y, 9, name, Ink::Text, false);
            c.put_right(a.x + 9, y, 9, &bytes(n), Ink::Text, false);
            c.bar(a.x + 20, y, bar, share, if name == "Swap" { heat(share) } else { Ink::Accent });
            c.put(a.x + 22 + bar, y, a.w.saturating_sub(22 + bar), note, Ink::Dim, false);
            y += 1;
        }
        let wait = s.pressure[1]
            .map_or(String::new(), |p| format!("   programs wait for memory {} of the time", part(p.some)));
        c.put(a.x, y, a.w, &format!("{} still to be written to disk{wait}", bytes(m.dirty)), Ink::Dim, false);
        self.list_all(c, below(a, y + 2), page);
    }

    fn draw_disk(&mut self, c: &mut Canvas, a: Area, page: &mut Page) {
        let s = &self.system;
        let mut y = a.y;
        let most = (a.h / 4).max(2);
        for d in s.disks.iter().filter(|d| d.is_real()).take(most) {
            c.put(a.x, y, 10, &d.name, Ink::Text, true);
            c.bar(a.x + 11, y, 12, d.busy, heat(d.busy));
            let t = format!(
                "{:>4} busy   read {:>9}   written {:>9}   {:.0} requests a second, {:.1} ms each",
                format!("{:.0}%", d.busy * 100.0),
                rate(d.read),
                rate(d.write),
                d.requests,
                d.wait_ms
            );
            c.put(a.x + 24, y, a.w - 24, &t, Ink::Dim, false);
            y += 1;
        }
        y += 1;
        for f in s.spaces.iter().take(most) {
            c.bar(a.x, y, 22, f.full(), heat(f.full()));
            let t = format!(
                "{:>4} full   {:>8} left of {:>8}   {}",
                format!("{:.0}%", f.full() * 100.0),
                bytes(f.left),
                bytes(f.size),
                f.kind
            );
            let n = c.put(a.x + 24, y, a.w - 24, &t, Ink::Dim, false);
            c.put(a.x + 27 + n, y, a.w.saturating_sub(27 + n), &f.path, Ink::Text, false);
            y += 1;
        }
        if let Some(p) = s.pressure[2] {
            let t = format!("Something waits for a disk {} of the time, everything does {}", part(p.some), part(p.all));
            c.put(a.x, y, a.w, &t, Ink::Dim, false);
            y += 1;
        }
        let area = below(a, y + 1);
        let low = self.find.to_lowercase();
        let list: Vec<_> = self
            .table
            .io
            .iter()
            .filter_map(|(pid, r, w)| Some((self.table.all.get(pid)?, *r, *w)))
            .filter(|(p, ..)| p.program.to_lowercase().contains(&low))
            .map(|(p, r, w)| (p.program.clone(), p.pid, p.started, r, w))
            .collect();
        if list.is_empty() {
            let t = if sys::sees_all() {
                "Nothing reads or writes right now."
            } else {
                "None of your own programs reads or writes right now. To see everybody's, see: ggtop --help"
            };
            c.put(area.x, area.y, area.w, t, Ink::Dim, false);
        }
        let to = list.iter().map(|r| To::Process(r.1, r.2)).collect();
        self.list(
            c,
            area,
            &[
                Col("Program", 0, false, 0),
                Col("Process", 9, true, 0),
                Col("Read", 12, true, 0),
                Col("Written", 12, true, 0),
            ],
            to,
            page,
            |i| {
                let r = &list[i];
                vec![
                    (r.0.clone(), Ink::Text),
                    (r.1.to_string(), Ink::Dim),
                    (rate(r.3), Ink::Text),
                    (rate(r.4), Ink::Text),
                ]
            },
        );
    }

    fn draw_net(&mut self, c: &mut Canvas, a: Area, page: &mut Page) {
        let mut y = a.y;
        let mut cards: Vec<_> = self.system.cards.iter().filter(|k| k.down_total + k.up_total > 0).collect();
        cards.sort_by_key(|k| (!k.is_real(), std::cmp::Reverse(k.down_total)));
        for k in cards.into_iter().take((a.h / 4).max(2)) {
            c.put(a.x, y, 16, &k.name, Ink::Text, k.is_real());
            let bad = if k.errors + k.dropped > 0.0 {
                format!("   {:.0} errors, {:.0} dropped a second", k.errors, k.dropped)
            } else {
                String::new()
            };
            let t = format!(
                "↓ {:>9}   ↑ {:>9}   since start ↓ {} ↑ {}{bad}",
                rate(k.down),
                rate(k.up),
                bytes(k.down_total),
                bytes(k.up_total)
            );
            c.put(a.x + 17, y, a.w - 17, &t, Ink::Dim, false);
            y += 1;
        }
        let sig =
            self.system.signal.as_ref().map(|(n, d)| format!("Wi-Fi signal on {n}: {} ({d:.0} dBm)", now::hears(*d)));
        let again = (self.system.resent > 0.001)
            .then(|| format!("{} of what was sent had to be sent again", part(self.system.resent)));
        let t: Vec<String> = [sig, again].into_iter().flatten().collect();
        if !t.is_empty() {
            c.put(a.x, y, a.w, &t.join("   "), Ink::Dim, false);
            y += 1;
        }
        let low = self.find.to_lowercase();
        let links = std::mem::take(&mut self.links);
        let list: Vec<_> = links
            .iter()
            .filter(|(l, p)| {
                low.is_empty()
                    || p.as_ref().is_some_and(|p| p.1.to_lowercase().contains(&low))
                    || l.here.contains(&low)
                    || l.there.contains(&low)
            })
            .collect();
        let started = |pid| self.table.all.get(&pid).map_or(0, |p| p.started);
        let to = list
            .iter()
            .enumerate()
            .map(|(i, l)| l.1.as_ref().map_or(To::Row(i), |p| To::Process(p.0, started(p.0))))
            .collect();
        let hidden = list.iter().any(|l| l.1.is_none() && l.0.inode != 0) && !sys::sees_all();
        if hidden {
            c.put(a.x, y, a.w, "Whose the others are only root sees. See: ggtop --help", Ink::Dim, false);
            y += 1;
        }
        self.list(c, below(a, y + 1), &LINKS, to, page, |i| {
            let (l, p) = list[i];
            // Seeing all and finding nobody: the NFS server is such a one.
            let nobody = match sys::sees_all() {
                false => "not visible",
                true if l.state == "listens" => "Linux itself",
                true => "no process",
            };
            let mut r = vec![p.as_ref().map_or((nobody.into(), Ink::Dim), |p| (p.1.clone(), Ink::Text))];
            r.extend(link_row(l));
            r
        });
        self.links = links;
    }

    /// All programs, or all processes, found and in order.
    fn list_all(&mut self, c: &mut Canvas, a: Area, page: &mut Page) {
        let by_memory = page.by_memory != matches!(page.view, View::Memory);
        let low = self.find.to_lowercase();
        if self.single {
            let pids = self.pids(by_memory, |p| p.program.to_lowercase().contains(&low) || p.pid.to_string() == low);
            return self.processes(c, a, &pids, page);
        }
        let mut list: Vec<Program> =
            self.table.programs.iter().filter(|p| p.name.to_lowercase().contains(&low)).cloned().collect();
        if by_memory {
            list.sort_by(|a, b| b.memory.cmp(&a.memory).then_with(|| a.name.cmp(&b.name)));
        }
        self.programs(c, a, &list, page, true);
    }

    fn pids(&self, by_memory: bool, keep: impl Fn(&crate::table::Process) -> bool) -> Vec<i32> {
        let mut l: Vec<_> = self.table.all.values().filter(|p| keep(p)).collect();
        let busy = |p: &crate::table::Process| (p.cpu * 1000.0) as u64;
        l.sort_unstable_by(|a, b| {
            let first = if by_memory { std::cmp::Ordering::Equal } else { busy(b).cmp(&busy(a)) };
            first.then(b.memory.cmp(&a.memory)).then(a.pid.cmp(&b.pid))
        });
        l.iter().map(|p| p.pid).collect()
    }

    fn programs(&mut self, c: &mut Canvas, a: Area, list: &[Program], page: &mut Page, whole: bool) {
        let before = std::mem::take(&mut page.order);
        let to = list.iter().map(|p| To::Program(p.name.clone())).collect();
        let total = self.system.memory.total.max(1) as f64;
        let cols = [
            Col("Program", 0, false, 0),
            Col("Processes", 10, true, 60),
            Col("% of a core", 12, true, 0),
            Col("Memory", 10, true, 0),
            Col("% of all", 9, true, 70),
        ];
        self.list(c, a, &cols, to, page, |i| {
            let p = &list[i];
            vec![
                (p.name.clone(), Ink::Text),
                (if p.count > 1 { count(p.count as u64) } else { String::new() }, Ink::Dim),
                (percent(p.cpu), if p.cpu > 0.9 { Ink::Watch } else { Ink::Text }),
                (bytes(p.memory), Ink::Text),
                (percent(p.memory as f64 / total), Ink::Dim),
            ]
        });
        if !whole {
            let mine = std::mem::replace(&mut page.order, before);
            page.order.extend(mine);
        }
    }

    fn processes(&mut self, c: &mut Canvas, a: Area, pids: &[i32], page: &mut Page) {
        let list: Vec<_> = pids.iter().filter_map(|p| self.table.all.get(p)).collect();
        let to = list.iter().map(|p| To::Process(p.pid, p.started)).collect();
        let rows: Vec<_> =
            list.iter().map(|p| (p.pid, p.program.clone(), p.kernel, p.state, p.threads, p.cpu, p.memory)).collect();
        let cols = [
            Col("Process", 9, true, 0),
            Col("Command", 0, false, 0),
            Col("State", 14, false, 80),
            Col("Threads", 8, true, 70),
            Col("% of a core", 12, true, 0),
            Col("Memory", 10, true, 0),
        ];
        self.list(c, a, &cols, to, page, |i| {
            let (pid, name, kernel, state, threads, cpu, memory) = &rows[i];
            let cmd = if *kernel { String::new() } else { crate::table::command(*pid) };
            vec![
                (pid.to_string(), Ink::Dim),
                (if cmd.is_empty() { name.clone() } else { cmd }, Ink::Text),
                (inside::state(*state).into(), if *state == b'D' { Ink::Watch } else { Ink::Dim }),
                (threads.to_string(), Ink::Dim),
                (percent(*cpu), if *cpu > 0.9 { Ink::Watch } else { Ink::Text }),
                (bytes(*memory), Ink::Text),
            ]
        });
    }

    fn draw_program(&mut self, c: &mut Canvas, a: Area, page: &mut Page) {
        let View::Program(name) = &page.view else { return };
        let name = name.clone();
        let of = self.table.programs.iter().find(|p| p.name == name).cloned().unwrap_or_default();
        let t = format!(
            "{} in {}, about {} of memory",
            part(of.cpu),
            many(of.count, "process", "processes"),
            bytes(of.memory)
        );
        c.put(a.x, a.y, a.w, &t, Ink::Text, true);
        let past = self.table.past_of(&name);
        let tall = (a.h / 5).clamp(2, 6);
        let g = Area::new(a.x, a.y + 1, a.w, tall);
        c.graph(g, &stretched(&scaled(past.iter(), 0.5), a.w), Ink::Accent);
        let low = self.find.to_lowercase();
        let pids = self.pids(page.by_memory, |p| {
            p.program == name && (low.is_empty() || crate::table::command(p.pid).to_lowercase().contains(&low))
        });
        self.processes(c, below(a, a.y + tall + 2), &pids, page);
    }

    fn draw_process(&mut self, c: &mut Canvas, a: Area, page: &mut Page) {
        let View::Process(p) = &page.view else { return };
        let f = &p.facts;
        let mut y = a.y;
        let seen = self.table.all.get(&p.pid).filter(|t| t.started == p.started);
        let (Some(t), false) = (seen, f.gone) else {
            c.put(a.x, y, a.w, "This process has ended.", Ink::Watch, true);
            page.order.clear();
            return;
        };
        let cmd = match f.command.as_str() {
            "" if t.kernel => format!("{} (part of the kernel)", t.comm),
            "" => t.comm.clone(),
            c => c.to_string(),
        };
        c.put(a.x, y, a.w, &cmd, Ink::Text, true);
        y += 1;
        let age = self.system.uptime - p.started as f64 / sys::ticks();
        let why = waiting_for(&f.waits_in);
        let why = if t.state != b'R' && !why.is_empty() { format!(" for {why}") } else { String::new() };
        let line = format!("{}{why} · {} · started {} ago", inside::state(t.state), self.table.user(f.user), span(age));
        c.put(a.x, y, a.w, &line, if t.state == b'D' { Ink::Watch } else { Ink::Dim }, false);
        y += 1;
        let tall = (a.h / 7).clamp(1, 5);
        let past: Vec<f32> = t.past.iter().map(|v| *v as f32 / 1000.0).collect();
        c.graph(Area::new(a.x, y, a.w, tall), &stretched(&scaled(past.iter(), 0.5), a.w), Ink::Accent);
        y += tall;

        let hidden = || "only root sees it".to_string();
        let files = match (f.files, &f.file_limit) {
            (Some(n), Some(l)) => format!("{n} open, at most {l}"),
            (Some(n), None) => format!("{n} open"),
            _ => hidden(),
        };
        let disk = match (f.read, f.write) {
            (Some(r), Some(w)) => format!("reads {}, writes {}", rate(r), rate(w)),
            _ if p.files.is_err() || f.files.is_none() => hidden(),
            _ => "measuring".into(),
        };
        let mut memory = bytes(t.memory);
        if let Some(s) = f.share {
            memory = format!("{memory}, its fair share {}", bytes(s));
        }
        let facts = [
            ("Processor", format!("{} of a core", part(t.cpu))),
            ("Memory", memory),
            ("No core free", format!("{} of the time", part(f.waited))),
            ("At most", format!("{} · {} in swap", bytes(f.peak), bytes(f.swap))),
            ("Disk", disk),
            ("Files", files),
            ("Service", f.service.clone()),
            ("From swap", format!("{:.0} pages a second", f.major)),
            ("Program", f.program.clone().unwrap_or_else(hidden)),
            ("Folder", f.folder.clone().unwrap_or_else(hidden)),
            ("Started by", self.table.family(p.pid).join(" › ")),
            ("Out of memory", format!("risk to be ended {} of 1000 · nice {}", f.oom, t.nice)),
        ];
        let half = a.w / 2;
        let rows = (facts.len() / 2).min(a.h.saturating_sub(y - a.y + 5));
        for (i, (name, v)) in facts.iter().enumerate().take(rows * 2) {
            let (x, y) = (a.x + i % 2 * half, y + i / 2);
            c.put(x, y, 14, name, Ink::Dim, false);
            c.put(x + 15, y, half - 16, v, Ink::Text, false);
        }
        y += rows + 1;
        let mut x = a.x;
        for (i, name) in TABS.iter().enumerate() {
            let on = i == page.tab;
            let n = c.put(x, y, a.x + a.w - x, &format!(" {name} "), if on { Ink::Accent } else { Ink::Dim }, on);
            if on {
                c.fill(Area::new(x, y, n, 1), Back::Chosen);
            }
            self.hits.push((Area::new(x, y, n, 1), To::Tab(i)));
            x += n + 1;
        }
        self.draw_tab(c, below(a, y + 1), page);
    }

    fn draw_tab(&mut self, c: &mut Canvas, a: Area, page: &mut Page) {
        // Taken out while the list is drawn, which needs the rest of the page.
        let view = std::mem::replace(&mut page.view, View::Now);
        let View::Process(p) = &view else { return };
        let rows = |n: usize| (0..n).map(To::Row).collect::<Vec<_>>();
        let problem = match page.tab {
            1 => p.files.as_ref().err(),
            2 => p.links.as_ref().err(),
            3 => p.parts.as_ref().err(),
            _ => None,
        };
        let empty = match page.tab {
            1 => p.files.as_ref().is_ok_and(Vec::is_empty).then_some("It has no files open."),
            2 => p.links.as_ref().is_ok_and(Vec::is_empty).then_some("It has no connections."),
            3 => p.parts.as_ref().is_ok_and(Vec::is_empty).then_some("It has no memory of its own."),
            _ => None,
        };
        if let Some(t) = problem.map(String::as_str).or(empty) {
            c.put(a.x, a.y + 1, a.w, t, if problem.is_some() { Ink::Watch } else { Ink::Dim }, false);
            page.order.clear();
            page.view = view;
            return;
        }
        match page.tab {
            0 => {
                let cols = [
                    Col("Thread", 9, true, 0),
                    Col("Name", 0, false, 0),
                    Col("State", 18, false, 60),
                    Col("Core", 5, true, 60),
                    Col("% of a core", 12, true, 0),
                ];
                let to = p.threads.iter().map(|t| To::Thread(t.tid)).collect();
                self.list(c, a, &cols, to, page, |i| {
                    let t = &p.threads[i];
                    vec![
                        (t.tid.to_string(), Ink::Dim),
                        (t.name.clone(), Ink::Text),
                        (inside::state(t.state).into(), if t.state == b'D' { Ink::Watch } else { Ink::Dim }),
                        (t.core.to_string(), Ink::Dim),
                        (percent(t.cpu), if t.cpu > 0.9 { Ink::Watch } else { Ink::Text }),
                    ]
                });
            }
            1 => {
                let l = p.files.as_deref().unwrap_or(&[]);
                let cols = [Col("Number", 7, true, 0), Col("Kind", 9, false, 0), Col("What", 0, false, 0)];
                self.list(c, a, &cols, rows(l.len()), page, |i| {
                    let ink = if l[i].kind == "deleted" { Ink::Watch } else { Ink::Dim };
                    vec![(l[i].fd.to_string(), Ink::Dim), (l[i].kind.into(), ink), (l[i].what.clone(), Ink::Text)]
                });
            }
            2 => {
                let l = p.links.as_deref().unwrap_or(&[]);
                self.list(c, a, &LINKS[1..], rows(l.len()), page, |i| link_row(&l[i]));
            }
            3 => {
                let l = p.parts.as_deref().unwrap_or(&[]);
                let cols = [
                    Col("What", 0, false, 0),
                    Col("Fair share", 11, true, 0),
                    Col("Only its own", 13, true, 60),
                    Col("In swap", 10, true, 0),
                    Col("Reserved", 10, true, 70),
                ];
                self.list(c, a, &cols, rows(l.len()), page, |i| {
                    let m = &l[i];
                    vec![
                        (m.name.clone(), Ink::Text),
                        (bytes(m.share), Ink::Text),
                        (bytes(m.own), Ink::Text),
                        (bytes(m.swap), Ink::Dim),
                        (bytes(m.size), Ink::Dim),
                    ]
                });
            }
            _ => {
                let cols = [Col("What", 0, false, 0), Col("Value", 40, false, 0)];
                self.list(c, a, &cols, rows(p.limits.len()), page, |i| {
                    vec![(p.limits[i].0.clone(), Ink::Text), (p.limits[i].1.clone(), Ink::Dim)]
                });
            }
        }
        page.view = view;
    }

    fn draw_thread(&mut self, c: &mut Canvas, a: Area, page: &mut Page) {
        page.order.clear();
        let View::Thread(_, _, d) = &page.view else { return };
        let Some(d) = d else {
            c.put(a.x, a.y, a.w, "This thread has ended.", Ink::Watch, true);
            return;
        };
        c.put(a.x, a.y, a.w, &d.name, Ink::Text, true);
        let why = match waiting_for(&d.waits_in) {
            "" => d.call.as_deref().map_or("", waiting_for),
            w => w,
        };
        let now = if d.state == b'R' || why.is_empty() {
            inside::state(d.state).to_string()
        } else {
            format!("waiting for {why}")
        };
        let place = if d.waits_in.is_empty() || d.waits_in == "0" { "nowhere".into() } else { d.waits_in.clone() };
        let call = match (&d.call, &d.on) {
            (Some(c), Some(f)) => format!("{c} on {f}"),
            (Some(c), None) => c.clone(),
            _ if d.state == b'R' => "none, it is computing".into(),
            _ => ROOT_ONLY.into(),
        };
        let rows = [
            ("Now", now),
            ("Asked the kernel", call),
            ("Waits in", place),
            ("Processor", format!("{} of core {}", part(d.cpu), d.core)),
            ("No core free", format!("{} of the time", part(d.queued))),
            ("Gave way itself", format!("{} times a second", count(d.gave_way as u64))),
            ("Was pushed out", format!("{} times a second", count(d.pushed_out as u64))),
        ];
        let mut y = a.y + 2;
        for (name, v) in rows {
            c.put(a.x, y, 17, name, Ink::Dim, false);
            c.put(a.x + 18, y, a.w - 18, &v, Ink::Text, false);
            y += 1;
        }
        y += 1;
        if d.stack.is_empty() {
            let t = if sys::sees_all() {
                "It is not inside the kernel."
            } else {
                "Root also sees the way through the kernel here."
            };
            c.put(a.x, y, a.w, t, Ink::Dim, false);
            return;
        }
        c.put(a.x, y, a.w, "Inside the kernel, the newest first", Ink::Dim, false);
        for (i, s) in d.stack.iter().enumerate().take((a.y + a.h).saturating_sub(y + 1)) {
            c.put(a.x + 2, y + 1 + i, a.w - 2, s, Ink::Text, false);
        }
    }

    /// A list with a title row. `cell` is only asked for what is visible.
    fn list(
        &mut self,
        c: &mut Canvas,
        a: Area,
        cols: &[Col],
        to: Vec<To>,
        page: &mut Page,
        cell: impl Fn(usize) -> Vec<(String, Ink)>,
    ) {
        page.order = to;
        if a.h < 2 || page.order.is_empty() {
            return;
        }
        let shown: Vec<bool> = cols.iter().map(|k| a.w >= k.3).collect();
        let fixed: usize = cols.iter().zip(&shown).filter(|k| *k.1).map(|k| k.0.1 + 2).sum();
        let wide = |k: &Col| if k.1 == 0 { (a.w + 2).saturating_sub(fixed + 2) } else { k.1 };
        let row = |c: &mut Canvas, y: usize, cells: &[(String, Ink)]| {
            let mut x = a.x;
            for ((k, on), (t, ink)) in cols.iter().zip(&shown).zip(cells) {
                if !on {
                    continue;
                }
                let w = wide(k);
                if k.2 {
                    c.put_right(x, y, w, t, *ink, false);
                } else {
                    c.put(x, y, w, t, *ink, false);
                }
                x += w + 2;
            }
        };
        let (n, room) = (page.order.len(), a.h - 1);
        // The chosen row stays chosen wherever it moves. When it ended, its place is.
        match page.chosen.as_ref().map(|t| page.order.iter().position(|o| o == t)) {
            Some(Some(i)) => {
                page.chosen_at = i;
                page.top = page.top.clamp((i + 1).saturating_sub(room), i);
            }
            Some(None) if !matches!(page.view, View::Now) || matches!(page.chosen, Some(To::Program(_))) => {
                page.chosen_at = page.chosen_at.min(n - 1);
                page.chosen = Some(page.order[page.chosen_at].clone());
            }
            _ => {}
        }
        page.top = page.top.min(n.saturating_sub(room));
        let title = |k: &Col| {
            // The widest column also says where in the list this is.
            let more = k.1 == 0 && n > room && wide(k) > 34 && !matches!(page.view, View::Now);
            let place = format!("   {} to {} of {n}", page.top + 1, page.top + room);
            (if more { format!("{}{place}", k.0) } else { k.0.to_string() }, Ink::Dim)
        };
        row(c, a.y, &cols.iter().map(title).collect::<Vec<_>>());
        for i in page.top..(page.top + room).min(n) {
            let y = a.y + 1 + i - page.top;
            row(c, y, &cell(i));
            let line = Area::new(a.x, y, a.w, 1);
            if page.chosen.as_ref() == Some(&page.order[i]) {
                c.fill(line, Back::Chosen);
            }
            self.hits.push((line, page.order[i].clone()));
        }
    }
}

const LINKS: [Col; 6] = [
    Col("Program", 18, false, 0),
    Col("Kind", 4, false, 60),
    Col("State", 15, false, 0),
    Col("Here", 24, false, 0),
    Col("There", 0, false, 0),
    Col("Unread", 9, true, 90),
];

fn link_row(l: &Link) -> Vec<(String, Ink)> {
    vec![
        (l.kind.into(), Ink::Dim),
        (l.state.into(), if l.listens { Ink::Good } else { Ink::Dim }),
        (l.here.clone(), Ink::Text),
        (l.there.clone(), Ink::Text),
        (if l.waiting > 0 { bytes(l.waiting) } else { String::new() }, Ink::Watch),
    ]
}

/// What each core runs at, in GHz.
fn speeds(cores: usize) -> Vec<f64> {
    (0..cores)
        .filter_map(|i| {
            let f = crate::proc::sysfs(&format!("devices/system/cpu/cpu{i}/cpufreq/scaling_cur_freq"));
            Some(std::fs::read_to_string(f).ok()?.trim().parse::<f64>().ok()? / 1e6)
        })
        .collect()
}

fn below(a: Area, y: usize) -> Area {
    Area { y, h: (a.y + a.h).saturating_sub(y), ..a }
}

/// The whole width stands for as many looks as are kept.
fn stretched(v: &[f32], w: usize) -> Vec<f32> {
    let n = v.len() * w / crate::table::PAST;
    (0..n).map(|i| v[i * v.len() / n]).collect()
}

fn pair(c: &mut Canvas, a: Area, two: [(&str, f64, Vec<f32>); 2]) {
    let half = a.w.saturating_sub(2) / 2;
    for (i, (name, now, line)) in two.iter().enumerate() {
        let x = a.x + i * (half + 2);
        let n = c.put(x, a.y, half, name, Ink::Dim, false);
        c.put(x + n + 1, a.y, half.saturating_sub(n + 1), &rate(*now), Ink::Text, false);
        if a.h > 1 {
            c.graph(Area::new(x, a.y + 1, half, a.h - 1), line, Ink::Accent);
        }
    }
}

fn help(c: &mut Canvas) {
    const HELP: [(&str, &str); 18] = [
        ("arrows, mouse", "choose"),
        ("Enter, click", "open: one step further down"),
        ("Esc, Left", "one step back up"),
        ("Tab", "next part of a process"),
        ("1 to 6", "processor, memory, disk, network, graphics, sensors"),
        ("e", "choose the panels of the first page"),
        ("x", "remove the chosen panel"),
        ("/", "find by name"),
        ("o", "order: by processor or by memory"),
        ("g", "programs, or each process on its own"),
        ("k", "end a process (asks first)"),
        ("c", "colours: your terminal's, Grandt Gruppe's, none"),
        ("s", "keep panels, colours and place, with a name (asks first)"),
        ("q", "quit"),
        ("", ""),
        ("% of a core", "100% is one core working all the time"),
        ("Fair share", "memory shared by three counts a third for each"),
        ("ggtop itself", "looks less often when looking gets dear"),
    ];
    for (i, (k, t)) in HELP.iter().enumerate() {
        if i + 2 < c.h - 1 {
            c.put(2, i + 2, 15, k, Ink::Accent, false);
            c.put(18, i + 2, c.w - 19, t, Ink::Text, false);
        }
    }
}

impl Page {
    fn new(view: View) -> Page {
        Page { view, chosen: None, chosen_at: 0, top: 0, tab: 0, order: vec![], by_memory: false }
    }
}
