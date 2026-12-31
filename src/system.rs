//! The computer as a whole: processor, memory, disks, network.

use crate::proc::{Kept, kb, proc, sysfs, text};
use crate::sys;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const KEEP: usize = 400;

/// The last values of something, for its graph.
#[derive(Default, Clone)]
pub struct History(pub VecDeque<f32>);

impl History {
    fn push(&mut self, v: f64) {
        if self.0.len() == KEEP {
            self.0.pop_front();
        }
        self.0.push_back(v as f32);
    }

    /// The mean of the last few, so that one spike is not news.
    pub fn recent(&self, n: usize) -> f64 {
        let n = n.min(self.0.len()).max(1);
        self.0.iter().rev().take(n).sum::<f32>() as f64 / n as f64
    }
}

/// Shares of the time since the last look, 0 to 1.
#[derive(Default, Clone, Copy, Debug)]
pub struct Core {
    pub user: f64,
    pub system: f64,
    pub waiting: f64,
    pub interrupts: f64,
    pub stolen: f64,
}

impl Core {
    pub fn busy(&self) -> f64 {
        self.user + self.system + self.interrupts + self.stolen
    }
}

#[derive(Default, Clone, Debug)]
pub struct Memory {
    pub total: u64,
    pub free: u64,
    pub available: u64,
    pub cache: u64,
    pub shared: u64,
    pub programs: u64,
    pub kernel: u64,
    pub dirty: u64,
    pub swap_total: u64,
    pub swap_free: u64,
}

impl Memory {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }
    pub fn share(&self) -> f64 {
        self.used() as f64 / self.total.max(1) as f64
    }
    pub fn swap_used(&self) -> u64 {
        self.swap_total.saturating_sub(self.swap_free)
    }
}

#[derive(Default, Clone)]
pub struct Disk {
    pub name: String,
    pub read: f64,
    pub write: f64,
    pub requests: f64,
    pub busy: f64,
    pub wait_ms: f64,
    last: [u64; 7],
}

#[derive(Default, Clone)]
pub struct Card {
    pub name: String,
    pub down: f64,
    pub up: f64,
    pub errors: f64,
    pub dropped: f64,
    pub down_total: u64,
    pub up_total: u64,
    last: [u64; 4],
}

#[derive(Clone)]
pub struct Space {
    pub path: String,
    pub kind: String,
    pub size: u64,
    pub left: u64,
}

impl Space {
    pub fn full(&self) -> f64 {
        1.0 - self.left as f64 / self.size.max(1) as f64
    }
}

/// Share of the last ten seconds in which something had to wait. /proc/pressure
#[derive(Default, Clone, Copy)]
pub struct Pressure {
    pub some: f64,
    pub all: f64,
}

pub struct System {
    pub host: String,
    pub kernel: String,
    pub model: String,
    pub cores: Vec<Core>,
    pub all: Core,
    pub memory: Memory,
    pub disks: Vec<Disk>,
    pub cards: Vec<Card>,
    pub spaces: Vec<Space>,
    /// Processor, memory, disk. `None` on kernels that do not say.
    pub pressure: [Option<Pressure>; 3],
    pub load: [f64; 3],
    pub uptime: f64,
    pub switches: f64,
    pub started: f64,
    pub blocked: u64,
    pub swap_in: f64,
    pub swap_out: f64,
    pub killed_for_memory: u64,
    pub heat: Option<f64>,
    pub cpu_line: History,
    pub memory_line: History,
    pub swap_line: History,
    pub read_line: History,
    pub write_line: History,
    pub down_line: History,
    pub up_line: History,
    last_cores: Vec<[u64; 8]>,
    last_counts: [u64; 5],
    last: Option<Instant>,
    last_space: Option<Instant>,
    files: Files,
    buf: Vec<u8>,
}

struct Files {
    stat: Kept,
    memory: Kept,
    vm: Kept,
    disks: Kept,
    net: Kept,
    load: Kept,
    uptime: Kept,
    pressure: [Kept; 3],
    heat: Kept,
}

impl System {
    pub fn new() -> System {
        let line = |p: &str| text(&proc(p)).unwrap_or_default().trim().to_string();
        let cpu = line("cpuinfo");
        let model = cpu
            .lines()
            .find(|l| l.starts_with("model name"))
            .and_then(|l| l.split_once(": "))
            .map_or(String::new(), |m| m.1.split_whitespace().collect::<Vec<_>>().join(" "));
        System {
            host: crate::text::clean(&line("sys/kernel/hostname")),
            kernel: line("sys/kernel/osrelease"),
            model,
            cores: vec![],
            all: Core::default(),
            memory: Memory::default(),
            disks: vec![],
            cards: vec![],
            spaces: vec![],
            pressure: [None; 3],
            load: [0.0; 3],
            uptime: 0.0,
            switches: 0.0,
            started: 0.0,
            blocked: 0,
            swap_in: 0.0,
            swap_out: 0.0,
            killed_for_memory: 0,
            heat: None,
            cpu_line: History::default(),
            memory_line: History::default(),
            swap_line: History::default(),
            read_line: History::default(),
            write_line: History::default(),
            down_line: History::default(),
            up_line: History::default(),
            last_cores: vec![],
            last_counts: [0; 5],
            last: None,
            last_space: None,
            files: Files {
                stat: Kept::open(&proc("stat")),
                memory: Kept::open(&proc("meminfo")),
                vm: Kept::open(&proc("vmstat")),
                disks: Kept::open(&proc("diskstats")),
                net: Kept::open(&proc("net/dev")),
                load: Kept::open(&proc("loadavg")),
                uptime: Kept::open(&proc("uptime")),
                pressure: ["cpu", "memory", "io"].map(|n| Kept::open(&proc(&format!("pressure/{n}")))),
                heat: Kept::open(&thermometer().unwrap_or_default()),
            },
            buf: vec![],
        }
    }

    pub fn look(&mut self) {
        let now = Instant::now();
        // Opening a page asks again. Shares of almost no time would all be nothing.
        if self.last.is_some_and(|l| now - l < crate::budget::SHORTEST) {
            return;
        }
        let first = self.last.is_none();
        let gap = self.last.map_or(1.0, |l| (now - l).as_secs_f64()).max(0.001);
        self.last = Some(now);
        let mut buf = std::mem::take(&mut self.buf);

        if let Some(t) = self.files.stat.read(&mut buf) {
            self.read_stat(t, gap, first);
        }
        if let Some(t) = self.files.memory.read(&mut buf) {
            self.memory = read_memory(t);
        }
        if let Some(t) = self.files.vm.read(&mut buf) {
            self.read_vm(t, gap, first);
        }
        if let Some(t) = self.files.disks.read(&mut buf) {
            self.read_disks(t, gap);
        }
        if let Some(t) = self.files.net.read(&mut buf) {
            self.read_net(t, gap);
        }
        if let Some(t) = self.files.load.read(&mut buf) {
            let mut n = t.split_whitespace().flat_map(str::parse);
            self.load = std::array::from_fn(|_| n.next().unwrap_or(0.0));
        }
        if let Some(t) = self.files.uptime.read(&mut buf) {
            self.uptime = t.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(0.0);
        }
        for (i, f) in self.files.pressure.iter().enumerate() {
            self.pressure[i] = f.read(&mut buf).map(read_pressure);
        }
        self.heat = self.files.heat.read(&mut buf).and_then(|t| t.trim().parse::<f64>().ok()).map(|m| m / 1000.0);
        self.buf = buf;

        if self.last_space.is_none_or(|l| now - l > Duration::from_secs(30)) {
            self.last_space = Some(now);
            self.spaces = spaces();
        }
        if first {
            return;
        }
        self.cpu_line.push(self.all.busy());
        self.memory_line.push(self.memory.share());
        self.swap_line.push(self.memory.swap_used() as f64 / self.memory.swap_total.max(1) as f64);
        let sum = |f: fn(&Disk) -> f64| self.disks.iter().filter(|d| d.is_real()).map(f).sum::<f64>();
        let (read, write) = (sum(|d| d.read), sum(|d| d.write));
        self.read_line.push(read);
        self.write_line.push(write);
        let (down, up) = self.traffic();
        self.down_line.push(down);
        self.up_line.push(up);
    }

    /// What came in and went out through real network cards. Bridges and tunnels carry
    /// the same bytes a second time.
    pub fn traffic(&self) -> (f64, f64) {
        self.cards.iter().filter(|c| c.is_real()).fold((0.0, 0.0), |s, c| (s.0 + c.down, s.1 + c.up))
    }

    fn read_stat(&mut self, t: &str, gap: f64, first: bool) {
        let mut cores = 0;
        for l in t.lines() {
            let mut w = l.split_ascii_whitespace();
            let Some(name) = w.next() else { continue };
            if name.starts_with("cpu") {
                let now: [u64; 8] = std::array::from_fn(|_| w.next().and_then(|n| n.parse().ok()).unwrap_or(0));
                if self.last_cores.len() <= cores {
                    self.last_cores.push(now);
                }
                let c = shares(&self.last_cores[cores], &now);
                self.last_cores[cores] = now;
                if cores == 0 {
                    self.all = c;
                } else if self.cores.len() < cores {
                    self.cores.push(c);
                } else {
                    self.cores[cores - 1] = c;
                }
                cores += 1;
                continue;
            }
            let mut n = || w.next().and_then(|n| n.parse::<u64>().ok()).unwrap_or(0);
            match name {
                "ctxt" => self.switches = self.per_second(0, n(), gap, first),
                "processes" => self.started = self.per_second(1, n(), gap, first),
                "procs_blocked" => self.blocked = n(),
                _ => {}
            }
        }
        // A core was taken away.
        self.cores.truncate(cores.saturating_sub(1));
        self.last_cores.truncate(cores);
    }

    fn per_second(&mut self, i: usize, now: u64, gap: f64, first: bool) -> f64 {
        let was = std::mem::replace(&mut self.last_counts[i], now);
        if first { 0.0 } else { now.saturating_sub(was) as f64 / gap }
    }

    fn read_vm(&mut self, t: &str, gap: f64, first: bool) {
        let page = sys::page() as f64;
        for l in t.lines() {
            let Some((name, n)) = l.split_once(' ') else { continue };
            let Ok(n) = n.trim().parse() else { continue };
            match name {
                "pswpin" => self.swap_in = self.per_second(2, n, gap, first) * page,
                "pswpout" => self.swap_out = self.per_second(3, n, gap, first) * page,
                "oom_kill" => {
                    let was = std::mem::replace(&mut self.last_counts[4], n);
                    if !first {
                        self.killed_for_memory += n.saturating_sub(was);
                    }
                }
                _ => {}
            }
        }
    }

    fn read_disks(&mut self, t: &str, gap: f64) {
        let mut seen = vec![];
        for l in t.lines() {
            let w: Vec<&str> = l.split_ascii_whitespace().collect();
            if w.len() < 14 || ["loop", "ram", "sr", "fd"].iter().any(|p| w[2].starts_with(p)) {
                continue;
            }
            let n = |i: usize| w[i].parse::<u64>().unwrap_or(0);
            // reads, read sectors, read ms, writes, written sectors, write ms, busy ms
            let now = [n(3), n(5), n(6), n(7), n(9), n(10), n(12)];
            let known = self.disks.iter().position(|d| d.name == w[2]);
            // Only whole disks have a folder there; partitions are inside it.
            if known.is_none() && !std::path::Path::new(&sysfs(&format!("block/{}", w[2]))).exists() {
                continue;
            }
            let mut d = known
                .map_or_else(|| Disk { name: w[2].into(), last: now, ..Disk::default() }, |i| self.disks[i].clone());
            let grew = |i: usize| now[i].saturating_sub(d.last[i]) as f64;
            let requests = grew(0) + grew(3);
            d.read = grew(1) * 512.0 / gap;
            d.write = grew(4) * 512.0 / gap;
            d.requests = requests / gap;
            d.wait_ms = if requests > 0.0 { (grew(2) + grew(5)) / requests } else { 0.0 };
            d.busy = (grew(6) / 1000.0 / gap).min(1.0);
            d.last = now;
            seen.push(d);
        }
        self.disks = seen;
    }

    fn read_net(&mut self, t: &str, gap: f64) {
        let mut seen = vec![];
        for l in t.lines().skip(2) {
            let Some((name, rest)) = l.split_once(':') else { continue };
            let name = name.trim();
            let n: Vec<u64> = rest.split_ascii_whitespace().flat_map(str::parse).collect();
            if n.len() < 12 || name == "lo" {
                continue;
            }
            let now = [n[0], n[8], n[2] + n[10], n[3] + n[11]];
            let last = self.cards.iter().find(|c| c.name == name).map_or(now, |c| c.last);
            let grew = |i: usize| now[i].saturating_sub(last[i]) as f64 / gap;
            seen.push(Card {
                name: name.into(),
                down: grew(0),
                up: grew(1),
                errors: grew(2),
                dropped: grew(3),
                down_total: now[0],
                up_total: now[1],
                last: now,
            });
        }
        self.cards = seen;
    }
}

impl Disk {
    /// Not one that is made of others, or its bytes would count twice.
    pub fn is_real(&self) -> bool {
        !["dm-", "md", "zram", "nbd", "zd"].iter().any(|p| self.name.starts_with(p))
    }
}

impl Card {
    pub fn is_real(&self) -> bool {
        !["veth", "br-", "docker", "virbr", "tun", "tap", "wg", "cni", "flannel", "cali", "vnet", "tailscale"]
            .iter()
            .any(|p| self.name.starts_with(p))
    }
}

/// user nice system idle iowait irq softirq steal
fn shares(was: &[u64; 8], now: &[u64; 8]) -> Core {
    let d: [f64; 8] = std::array::from_fn(|i| now[i].saturating_sub(was[i]) as f64);
    let all = d.iter().sum::<f64>().max(1.0);
    Core {
        user: (d[0] + d[1]) / all,
        system: d[2] / all,
        waiting: d[4] / all,
        interrupts: (d[5] + d[6]) / all,
        stolen: d[7] / all,
    }
}

fn read_memory(t: &str) -> Memory {
    let n = |name| kb(t, name).unwrap_or(0);
    let (shared, free) = (n("Shmem"), n("MemFree"));
    Memory {
        total: n("MemTotal"),
        free,
        available: kb(t, "MemAvailable").unwrap_or(free + n("Cached")),
        cache: (n("Cached") + n("Buffers") + n("SReclaimable")).saturating_sub(shared),
        shared,
        programs: n("AnonPages"),
        kernel: n("SUnreclaim") + n("KernelStack") + n("PageTables"),
        dirty: n("Dirty") + n("Writeback"),
        swap_total: n("SwapTotal"),
        swap_free: n("SwapFree"),
    }
}

fn read_pressure(t: &str) -> Pressure {
    let get = |kind: &str| {
        t.lines()
            .find(|l| l.starts_with(kind))
            .and_then(|l| l.split_once("avg10=")?.1.split(' ').next()?.parse::<f64>().ok())
            .unwrap_or(0.0)
            / 100.0
    };
    Pressure { some: get("some"), all: get("full") }
}

fn thermometer() -> Option<String> {
    let mut found = None;
    for d in std::fs::read_dir(sysfs("class/hwmon")).ok()?.flatten() {
        let d = d.path();
        let name = std::fs::read_to_string(d.join("name")).unwrap_or_default();
        if ["coretemp", "k10temp", "zenpower", "cpu_thermal"].contains(&name.trim()) {
            found = Some(d.join("temp1_input").to_string_lossy().into_owned());
        }
    }
    found
}

/// Disks of this computer only: asking a network share that is gone would hang.
fn spaces() -> Vec<Space> {
    const KINDS: [&str; 13] = [
        "ext2", "ext3", "ext4", "xfs", "btrfs", "zfs", "f2fs", "vfat", "exfat", "ntfs3", "jfs", "bcachefs", "reiserfs",
    ];
    let mut out: Vec<Space> = vec![];
    let mut devices = vec![];
    for l in text(&proc("mounts")).unwrap_or_default().lines() {
        let w: Vec<&str> = l.split(' ').collect();
        if w.len() < 3 || !KINDS.contains(&w[2]) || devices.contains(&w[0].to_string()) {
            continue;
        }
        let path = w[1].replace("\\040", " ");
        if let Some((size, left)) = sys::space(&path).filter(|s| s.0 > 0) {
            devices.push(w[0].to_string());
            out.push(Space { path: crate::text::clean(&path), kind: w[2].into(), size, left });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processor_shares() {
        let c = shares(&[0; 8], &[50, 0, 10, 30, 10, 0, 0, 0]);
        assert!((c.busy() - 0.6).abs() < 1e-9 && (c.waiting - 0.1).abs() < 1e-9);
        // Counters of a core can go backwards.
        assert_eq!(shares(&[9; 8], &[0; 8]).busy(), 0.0);
    }

    #[test]
    fn memory() {
        let m = read_memory(
            "MemTotal: 1000 kB\nMemFree: 100 kB\nMemAvailable: 400 kB\nSwapTotal: 50 kB\nSwapFree: 20 kB\n",
        );
        assert_eq!((m.used(), m.swap_used()), (600 * 1024, 30 * 1024));
    }

    #[test]
    fn waiting() {
        let p = read_pressure(
            "some avg10=12.50 avg60=1.00 avg300=0.10 total=5\nfull avg10=3.00 avg60=0 avg300=0 total=1\n",
        );
        assert_eq!((p.some, p.all), (0.125, 0.03));
    }
}
