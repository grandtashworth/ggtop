//! Every process, and what it uses. One small file per process and look.

use crate::proc::{bytes, proc, text};
use crate::{sys, text};
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::time::Instant;

pub const PAST: usize = 60;

pub struct Process {
    pub pid: i32,
    pub parent: i32,
    pub started: u64,
    pub state: u8,
    pub comm: String,
    pub program: String,
    pub threads: u32,
    pub nice: i32,
    /// Cores in use: 1.0 is one whole core.
    pub cpu: f64,
    pub memory: u64,
    pub kernel: bool,
    /// Thousandths of a core at each look, the newest last.
    pub past: Vec<u16>,
    ticks: u64,
    seen: u32,
}

/// All processes of one program together.
#[derive(Clone, Default)]
pub struct Program {
    pub name: String,
    pub cpu: f64,
    /// The same over the last three looks.
    pub steady: f64,
    pub memory: u64,
    pub count: usize,
    /// The busiest of them, to go to when there is only one.
    pub pid: i32,
    pub started: u64,
}

pub struct Table {
    pub all: HashMap<i32, Process>,
    pub programs: Vec<Program>,
    /// Bytes a second read and written, only of those that do.
    pub io: Vec<(i32, f64, f64)>,
    /// Looked at least twice, so `io` means something.
    pub io_known: bool,
    io_last: Option<Instant>,
    io_before: HashMap<i32, (u64, u64)>,
    users: HashMap<u32, String>,
    looks: u32,
    last: Option<Instant>,
    per_second: f64,
    page: u64,
}

pub struct Stat {
    pub comm: String,
    pub state: u8,
    pub parent: i32,
    pub flags: u64,
    pub major: u64,
    pub ticks: u64,
    pub nice: i32,
    pub threads: u32,
    pub started: u64,
    pub pages: u64,
    pub core: i32,
    pub disk_wait: u64,
}

pub fn read_stat(b: &[u8]) -> Option<Stat> {
    // A name may contain spaces and brackets: it ends at the last one.
    let (open, close) = (b.iter().position(|c| *c == b'(')?, b.iter().rposition(|c| *c == b')')?);
    let mut s = Stat {
        comm: String::from_utf8_lossy(b.get(open + 1..close)?).into_owned(),
        state: *b.get(close + 2)?,
        parent: 0,
        flags: 0,
        major: 0,
        ticks: 0,
        nice: 0,
        threads: 0,
        started: 0,
        pages: 0,
        core: 0,
        disk_wait: 0,
    };
    let rest = std::str::from_utf8(b.get(close + 4..)?).ok()?;
    for (i, w) in rest.split_ascii_whitespace().enumerate() {
        let n = || w.parse::<u64>().unwrap_or(0);
        // Numbered from 4, as in proc_pid_stat(5).
        match i + 4 {
            4 => s.parent = n() as i32,
            9 => s.flags = n(),
            12 => s.major = n(),
            14 | 15 => s.ticks += n(),
            19 => s.nice = w.parse().unwrap_or(0),
            20 => s.threads = n() as u32,
            22 => s.started = n(),
            24 => s.pages = n(),
            39 => s.core = n() as i32,
            42 => {
                s.disk_wait = n();
                break;
            }
            _ => {}
        }
    }
    Some(s)
}

impl Table {
    pub fn new() -> Table {
        let mut users = HashMap::new();
        for l in std::fs::read_to_string("/etc/passwd").unwrap_or_default().lines() {
            let w: Vec<&str> = l.split(':').collect();
            if let Some(id) = w.get(2).and_then(|n| n.parse().ok()) {
                users.entry(id).or_insert_with(|| text::clean(w[0]));
            }
        }
        Table {
            all: HashMap::new(),
            programs: vec![],
            io: vec![],
            io_known: false,
            io_last: None,
            io_before: HashMap::new(),
            users,
            looks: 0,
            last: None,
            per_second: sys::ticks(),
            page: sys::page(),
        }
    }

    pub fn looks(&self) -> u32 {
        self.looks
    }

    pub fn user(&self, id: u32) -> String {
        self.users.get(&id).cloned().unwrap_or_else(|| id.to_string())
    }

    pub fn look(&mut self) {
        let now = Instant::now();
        if self.last.is_some_and(|l| now - l < crate::budget::SHORTEST) {
            return;
        }
        let gap = self.last.map(|l| (now - l).as_secs_f64());
        self.last = Some(now);
        self.looks = self.looks.wrapping_add(1);
        let mut buf = [0u8; 1024];
        let root = proc("");
        let mut path = String::with_capacity(64);
        for e in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            let name = e.file_name();
            let Some(pid) = name.to_str().and_then(|n| n.parse::<i32>().ok()) else { continue };
            path.clear();
            path.push_str(&root);
            path.push_str(name.to_str().unwrap_or(""));
            path.push_str("/stat");
            // It may have ended since the folder was listed.
            let Ok(n) = File::open(&path).and_then(|mut f| f.read(&mut buf)) else { continue };
            if let Some(s) = read_stat(&buf[..n]) {
                self.note(pid, s, gap);
            }
        }
        let looks = self.looks;
        self.all.retain(|_, p| p.seen == looks);
        self.group();
    }

    fn note(&mut self, pid: i32, s: Stat, gap: Option<f64>) {
        let looks = self.looks;
        let old = self.all.get_mut(&pid).filter(|p| p.started == s.started);
        let (known, before) = (old.is_some(), old.as_ref().map(|p| p.ticks));
        if !known {
            let kernel = s.flags & 0x20_0000 != 0;
            self.all.insert(
                pid,
                Process {
                    pid,
                    parent: 0,
                    started: s.started,
                    state: 0,
                    comm: String::new(),
                    program: String::new(),
                    threads: 0,
                    nice: 0,
                    cpu: 0.0,
                    memory: 0,
                    kernel,
                    past: vec![],
                    ticks: s.ticks,
                    seen: 0,
                },
            );
        }
        let Some(p) = self.all.get_mut(&pid) else { return };
        // The first look has nothing to compare with. A process that is new since then
        // has used all its time since.
        let used = match (gap, before) {
            (None, _) => 0,
            (Some(_), Some(b)) => s.ticks.saturating_sub(b),
            (Some(_), None) => s.ticks,
        };
        p.cpu = used as f64 / self.per_second / gap.unwrap_or(1.0);
        p.ticks = s.ticks;
        if gap.is_some() {
            if p.past.len() == PAST {
                p.past.remove(0);
            }
            p.past.push((p.cpu * 1000.0).min(65535.0) as u16);
        }
        p.parent = s.parent;
        p.state = s.state;
        p.threads = s.threads;
        p.nice = s.nice;
        p.memory = s.pages * self.page;
        p.seen = looks;
        // Its name changes when it becomes another program.
        if p.comm != s.comm {
            let cmd = if p.kernel { vec![] } else { bytes(&proc(&format!("{pid}/cmdline")), 4096).unwrap_or_default() };
            p.program = text::program(&s.comm, &cmd);
            p.comm = s.comm;
        }
    }

    fn group(&mut self) {
        let mut by: HashMap<&str, Program> = HashMap::new();
        for p in self.all.values() {
            let g = by.entry(&p.program).or_default();
            if g.count == 0 || p.cpu > self.all[&g.pid].cpu {
                (g.pid, g.started) = (p.pid, p.started);
            }
            g.cpu += p.cpu;
            g.steady += p.past.iter().rev().take(3).map(|v| *v as f64).sum::<f64>() / 3000.0;
            g.memory += p.memory;
            g.count += 1;
        }
        let list = by.into_iter().map(|(name, g)| Program { name: name.into(), ..g }).collect();
        self.programs = list;
        // Whole tenths of a percent, then memory, then the name: idle rows stay where they are.
        let busy = |p: &Program| (p.cpu * 1000.0) as u64;
        self.programs.sort_unstable_by(|a, b| {
            busy(b).cmp(&busy(a)).then(b.memory.cmp(&a.memory)).then_with(|| a.name.cmp(&b.name))
        });
    }

    pub fn look_io(&mut self) {
        let now = Instant::now();
        let gap = self.io_last.replace(now).map_or(0.0, |l| (now - l).as_secs_f64());
        let mut seen = HashMap::new();
        self.io.clear();
        self.io_known = (0.1..30.0).contains(&gap);
        for p in self.all.values().filter(|p| !p.kernel) {
            // Linux only says it to the owner.
            let Ok(t) = text(&proc(&format!("{}/io", p.pid))) else { continue };
            let n = |f| crate::proc::field(&t, f).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            let now = (n("read_bytes"), n("write_bytes"));
            // After a long pause the difference says nothing about now.
            if let Some(b) = self.io_before.get(&p.pid).filter(|_| self.io_known) {
                let (r, w) = (now.0.saturating_sub(b.0) as f64 / gap, now.1.saturating_sub(b.1) as f64 / gap);
                if r + w > 0.0 {
                    self.io.push((p.pid, r, w));
                }
            }
            seen.insert(p.pid, now);
        }
        self.io_before = seen;
        self.io.sort_by(|a, b| (b.1 + b.2).total_cmp(&(a.1 + a.2)).then(a.0.cmp(&b.0)));
    }

    pub fn past_of(&self, program: &str) -> Vec<f32> {
        let mut sum = vec![0f32; PAST];
        for p in self.all.values().filter(|p| p.program == program) {
            let from = PAST - p.past.len();
            for (i, v) in p.past.iter().enumerate() {
                sum[from + i] += *v as f32 / 1000.0;
            }
        }
        // Before the oldest of them was seen there is nothing to say.
        let known = self.all.values().filter(|p| p.program == program).map(|p| p.past.len()).max().unwrap_or(0);
        sum.split_off(PAST - known)
    }

    /// It and what started it, the oldest first.
    pub fn family(&self, pid: i32) -> Vec<String> {
        let mut out = vec![];
        let mut at = pid;
        while let Some(p) = self.all.get(&at) {
            out.push(format!("{} {}", p.program, p.pid));
            if p.parent == at || out.len() > 12 {
                break;
            }
            at = p.parent;
        }
        out.reverse();
        out
    }
}

/// The whole command line, on one line.
pub fn command(pid: i32) -> String {
    let all = text(&proc(&format!("{pid}/cmdline"))).unwrap_or_default();
    text::clean(&all.trim_end_matches('\0').replace('\0', " "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_can_be_anything() {
        let s = read_stat(
            b"42 (a) R 1 (b) S 7 42 42 0 -1 4194304 10 0 3 0 100 50 0 0 20 -5 4 0 999 1000 25 1 0 0 0 0 0 0 0 0 0 0 0 0 17 2 0 0 6 0 0\n",
        )
        .unwrap();
        assert_eq!(s.comm, "a) R 1 (b");
        assert_eq!((s.state, s.parent, s.ticks, s.nice), (b'S', 7, 150, -5));
        assert_eq!((s.threads, s.started, s.pages, s.major), (4, 999, 25, 3));
        assert_eq!((s.core, s.disk_wait), (2, 6));
        assert!(read_stat(b"").is_none() && read_stat(b"1 (x)").is_none());
    }
}
