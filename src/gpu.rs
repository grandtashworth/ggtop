//! Graphics cards. AMD and Intel say what they do in /sys. NVIDIA only says it to its own
//! tool, which is kept running and held still in between. What a question costs depends on
//! the card and on how hot it is, by a factor of twenty, so each one is asked as often as
//! its measured cost allows.

use crate::proc::{proc, sysfs};
use crate::system::History;
use crate::text::clean;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read};
use std::os::fd::AsRawFd;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Maker {
    Nvidia,
    Amd,
    Intel,
}

pub struct Gpu {
    pub name: String,
    pub maker: Maker,
    pub busy: Option<f64>,
    pub used: u64,
    pub total: u64,
    pub heat: Option<f64>,
    pub fan: Option<String>,
    pub power: Option<f64>,
    pub limit: Option<f64>,
    pub clock: Option<f64>,
    pub memory_clock: Option<f64>,
    pub encoder: Option<f64>,
    pub decoder: Option<f64>,
    pub link: String,
    /// Why it runs slower than it could.
    pub slowed: &'static str,
    /// Switched off to save power. Asking would wake it.
    pub asleep: bool,
    pub line: History,
    pub memory_line: History,
    dir: String,
    hwmon: Option<String>,
    idle: Option<(u64, Instant)>,
}

/// A process that uses a card.
#[derive(Clone)]
pub struct User {
    pub pid: i32,
    pub gpu: usize,
    pub busy: Option<f64>,
    pub memory: u64,
    pub what: &'static str,
}

/// Another program that keeps talking.
struct Talk {
    child: Child,
    /// Seconds between two answers, if it is cheap.
    least: f64,
    /// The share of a core it may use.
    share: f64,
    wait: f64,
    woken: Instant,
    spent: u64,
    held: bool,
    ended: bool,
    out: ChildStdout,
    rest: Vec<u8>,
    head: Vec<String>,
}

#[derive(Default)]
pub struct Gpus {
    pub all: Vec<Gpu>,
    pub users: Vec<User>,
    /// NVIDIA's tool is not there.
    pub no_tool: bool,
    often: Option<Talk>,
    seldom: Option<Talk>,
    who: Option<Talk>,
    /// Power and clocks are dear. Asked for by themselves, by a program that ends again.
    dear: Option<Talk>,
    dear_again: Option<Instant>,
    /// What those that ended have used, in nanoseconds.
    pub spent: u64,
    engines: HashMap<(i32, u64), u64>,
    engines_at: Option<Instant>,
    fresh: Vec<User>,
}

const ASK: &str = "--query-gpu=index,name,memory.total,fan.speed,power.limit,pcie.link.gen.current,pcie.link.width.current,\
                   clocks_throttle_reasons.active,temperature.gpu";
const ASK_DEAR: &str = "--query-gpu=index,power.draw,clocks.gr,clocks.mem";
const PLAIN: &str = "--format=csv,noheader,nounits";

fn read(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|t| t.trim().to_string())
}

fn number(path: &str) -> Option<f64> {
    read(path)?.parse().ok()
}

impl Talk {
    fn start(args: &[&str], least: f64, share: f64) -> Option<Talk> {
        let mut c = Command::new("nvidia-smi");
        c.args(args).stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped());
        crate::sys::tie(&mut c);
        let mut child = c.spawn().ok()?;
        let out = child.stdout.take()?;
        crate::sys::never_wait(out.as_raw_fd());
        Some(Talk {
            child,
            least,
            share,
            wait: least,
            woken: Instant::now(),
            spent: 0,
            held: false,
            ended: false,
            out,
            rest: vec![],
            head: vec![],
        })
    }

    fn cost(&self) -> u64 {
        crate::proc::used_by(self.child.id())
    }

    /// After an answer: still, for as long as the answer was dear.
    fn rest_if_dear(&mut self) {
        let now = self.cost();
        // Starting takes some 25 ms, once, which says nothing about an answer.
        let used = now.saturating_sub(if self.spent == 0 { 25_000_000 } else { self.spent });
        self.spent = now;
        self.wait = (used as f64 / 1e9 / self.share).clamp(self.least, 300.0);
        self.woken = Instant::now();
        if self.wait > self.least * 1.2 {
            self.held = true;
            crate::sys::hold(&self.child, true);
        }
    }

    fn lines(&mut self) -> Vec<String> {
        if self.held && self.woken.elapsed().as_secs_f64() > self.wait {
            self.held = false;
            crate::sys::hold(&self.child, false);
        }
        let mut b = [0; 4096];
        while let Ok(n) = self.out.read(&mut b) {
            if n == 0 {
                self.ended = true;
                break;
            }
            self.rest.extend(&b[..n]);
            if self.rest.len() > 1 << 20 {
                break;
            }
        }
        let Some(end) = self.rest.iter().rposition(|c| *c == b'\n') else { return vec![] };
        let all: Vec<u8> = self.rest.drain(..=end).collect();
        if !self.ended {
            self.rest_if_dear();
        }
        String::from_utf8_lossy(&all).lines().map(str::to_string).collect()
    }

    /// Lines under a title line that begins with `#`, as names and values.
    fn rows(&mut self) -> Vec<HashMap<String, String>> {
        let mut out = vec![];
        for l in self.lines() {
            let w = l.split_whitespace();
            if let Some(t) = l.strip_prefix('#') {
                // The second title line has the units.
                if t.trim_start().starts_with("gpu") {
                    self.head = t.split_whitespace().map(str::to_string).collect();
                }
            } else {
                out.push(self.head.iter().cloned().zip(w.map(str::to_string)).collect());
            }
        }
        out
    }
}

impl Drop for Talk {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Gpus {
    pub fn find() -> Gpus {
        let mut all = vec![];
        for e in std::fs::read_dir(sysfs("class/drm")).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.strip_prefix("card").is_some_and(|n| n.bytes().all(|c| c.is_ascii_digit())) {
                continue;
            }
            let dir = e.path().to_string_lossy().into_owned();
            let maker = match read(&format!("{dir}/device/vendor")).as_deref() {
                Some("0x10de") => Maker::Nvidia,
                Some("0x1002") => Maker::Amd,
                Some("0x8086") => Maker::Intel,
                _ => continue,
            };
            let hwmon = std::fs::read_dir(format!("{dir}/device/hwmon"))
                .ok()
                .and_then(|mut d| d.next()?.ok())
                .map(|d| d.path().to_string_lossy().into_owned());
            let slot = read(&format!("{dir}/device/uevent"))
                .and_then(|t| t.lines().find_map(|l| l.strip_prefix("PCI_SLOT_NAME=").map(str::to_string)))
                .unwrap_or_default();
            all.push((slot, Gpu::new(dir, maker, hwmon)));
        }
        // NVIDIA numbers its cards in the order of their slots. The large ones come first.
        all.sort_by_key(|(slot, g)| (g.maker == Maker::Intel, g.maker == Maker::Amd, slot.clone()));
        Gpus { all: all.into_iter().map(|a| a.1).collect(), ..Gpus::default() }
    }

    /// The programs it keeps running, whose cost is ggtop's cost.
    pub fn helpers(&self) -> Vec<u32> {
        [&self.often, &self.seldom, &self.who].into_iter().flatten().map(|t| t.child.id()).collect()
    }

    /// `who` asks for the processes too.
    pub fn look(&mut self, wanted: bool, who: bool) {
        if !wanted {
            self.quiet();
            return;
        }
        for g in &mut self.all {
            g.asleep = read(&format!("{}/device/power/runtime_status", g.dir)).as_deref() == Some("suspended");
            match g.maker {
                _ if g.asleep => g.busy = Some(0.0),
                Maker::Amd => g.look_amd(),
                Maker::Intel => g.look_intel(),
                Maker::Nvidia => {}
            }
        }
        if self.all.iter().any(|g| g.maker == Maker::Nvidia && !g.asleep) && !self.no_tool {
            self.look_nvidia(who);
        } else {
            self.quiet();
        }
        for g in &mut self.all {
            g.line.push(g.busy.unwrap_or(0.0));
            g.memory_line.push(g.memory_share());
        }
    }

    fn quiet(&mut self) {
        (self.often, self.seldom, self.who, self.dear) = (None, None, None, None);
    }

    fn look_nvidia(&mut self, who: bool) {
        if self.often.is_none() {
            self.often = Talk::start(&["dmon", "-s", "um", "-d", "2"], 2.0, 0.0008);
            self.seldom = Talk::start(&[ASK, PLAIN, "-l", "5"], 5.0, 0.0004);
            self.no_tool = self.often.is_none();
        }
        if !who {
            self.who = None;
        } else if self.who.is_none() {
            self.who = Talk::start(&["pmon", "-s", "um", "-d", "3"], 3.0, 0.0006);
        }
        if self.dear.is_none() && self.dear_again.is_none_or(|t| Instant::now() > t) {
            self.dear = Talk::start(&[ASK_DEAR, PLAIN], 0.0, 1.0);
        }
        for l in self.dear.as_mut().map(Talk::lines).unwrap_or_default() {
            let w: Vec<&str> = l.split(", ").collect();
            let [index, power, clock, memory_clock] = w[..] else { continue };
            let Some(g) = index.parse::<usize>().ok().and_then(|i| self.all.get_mut(i)) else { continue };
            (g.power, g.clock, g.memory_clock) = (power.parse().ok(), clock.parse().ok(), memory_clock.parse().ok());
        }
        if let Some(t) = self.dear.take_if(|t| t.ended) {
            let used = t.cost();
            self.spent += used;
            let wait = (used as f64 / 1e9 / 0.0005).clamp(10.0, 300.0);
            self.dear_again = Some(Instant::now() + std::time::Duration::from_secs_f64(wait));
        }
        for r in self.often.as_mut().map(Talk::rows).unwrap_or_default() {
            let n = |k: &str| r.get(k).and_then(|v| v.parse::<f64>().ok());
            let Some(g) = n("gpu").and_then(|i| self.all.get_mut(i as usize)).filter(|g| g.maker == Maker::Nvidia)
            else {
                continue;
            };
            g.busy = n("sm").map(|v| v / 100.0);
            g.encoder = n("enc").map(|v| v / 100.0);
            g.decoder = n("dec").map(|v| v / 100.0);
            g.used = (n("fb").unwrap_or(0.0) as u64) << 20;
        }
        for l in self.seldom.as_mut().map(Talk::lines).unwrap_or_default() {
            let w: Vec<&str> = l.split(", ").collect();
            let [index, name, total, fan, limit, speed, width, why, heat] = w[..] else { continue };
            let Some(g) = index.parse::<usize>().ok().and_then(|i| self.all.get_mut(i)) else { continue };
            g.name = clean(name.trim_start_matches("NVIDIA ").trim_start_matches("GeForce "));
            g.total = total.parse::<u64>().unwrap_or(0) << 20;
            g.fan = fan.parse::<u32>().ok().map(|f| format!("{f}%"));
            g.limit = limit.parse().ok();
            g.heat = heat.parse().ok();
            g.link = clean(&format!("PCIe {speed} x{width}"));
            g.slowed = slowed(u64::from_str_radix(why.trim_start_matches("0x"), 16).unwrap_or(0));
        }
        for r in self.who.as_mut().map(Talk::rows).unwrap_or_default() {
            let n = |k: &str| r.get(k).and_then(|v| v.parse::<f64>().ok());
            let (Some(pid), Some(gpu)) = (n("pid"), n("gpu")) else {
                // "-": nobody uses it.
                self.users.clear();
                continue;
            };
            let u = User {
                pid: pid as i32,
                gpu: gpu as usize,
                busy: n("sm").map(|v| v / 100.0),
                memory: (n("fb").unwrap_or(0.0) as u64) << 20,
                what: match r.get("type").map_or("", String::as_str) {
                    "C" => "computing",
                    "G" => "graphics",
                    _ => "both",
                },
            };
            // The same one again: the round is complete.
            if self.fresh.iter().any(|f| (f.pid, f.gpu) == (u.pid, u.gpu)) {
                self.fresh.clear();
            }
            self.fresh.push(u);
        }
        if who {
            self.users.retain(|u| self.all.get(u.gpu).is_none_or(|g| g.maker != Maker::Nvidia));
            self.users.extend(self.fresh.iter().cloned());
            self.sort_users();
        }
    }

    fn sort_users(&mut self) {
        let busy = |u: &User| (u.busy.unwrap_or(0.0) * 1000.0) as u64;
        self.users.sort_by(|a, b| busy(b).cmp(&busy(a)).then(b.memory.cmp(&a.memory)).then(a.pid.cmp(&b.pid)));
    }

    /// Who uses AMD and Intel cards: each open card says it in /proc/PID/fdinfo.
    /// Looks at every process, so not something to do often.
    pub fn look_users(&mut self, pids: &[i32]) {
        if !self.all.iter().any(|g| g.maker != Maker::Nvidia) {
            return;
        }
        let now = Instant::now();
        let gap = self.engines_at.replace(now).map(|l| (now - l).as_nanos() as f64);
        let mut by: HashMap<(i32, usize), (u64, u64, bool)> = HashMap::new();
        let (mut seen, mut engines) = (HashSet::new(), HashMap::new());
        for pid in pids {
            for f in std::fs::read_dir(proc(&format!("{pid}/fd"))).into_iter().flatten().flatten() {
                if !std::fs::read_link(f.path()).is_ok_and(|t| t.starts_with("/dev/dri")) {
                    continue;
                }
                let t = read(&proc(&format!("{pid}/fdinfo/{}", f.file_name().to_string_lossy()))).unwrap_or_default();
                let Some(d) = fdinfo(&t) else { continue };
                let Some(gpu) = self.all.iter().position(|g| d.maker == g.maker) else { continue };
                // The same client through several files counts once.
                if !seen.insert((gpu, d.client)) {
                    continue;
                }
                let e = by.entry((*pid, gpu)).or_default();
                let was = self.engines.get(&(*pid, d.client));
                e.0 += was.map_or(0, |w| d.engine.saturating_sub(*w));
                e.1 += d.memory;
                e.2 |= was.is_some();
                engines.insert((*pid, d.client), d.engine);
            }
        }
        self.engines = engines;
        self.users.retain(|u| self.all.get(u.gpu).is_some_and(|g| g.maker == Maker::Nvidia));
        self.users.extend(by.into_iter().map(|((pid, gpu), (time, memory, known))| User {
            pid,
            gpu,
            busy: gap.filter(|_| known).map(|g| time as f64 / g),
            memory,
            what: "",
        }));
        self.sort_users();
    }
}

impl Gpu {
    fn new(dir: String, maker: Maker, hwmon: Option<String>) -> Gpu {
        let id = |f: &str| read(&format!("{dir}/device/{f}")).unwrap_or_default();
        let name = Some(id("product_name"))
            .filter(|n| !n.is_empty() && maker != Maker::Nvidia)
            .or_else(|| listed(id("vendor").trim_start_matches("0x"), id("device").trim_start_matches("0x")))
            .unwrap_or_else(|| format!("{maker:?} graphics").replace("Amd", "AMD").replace("Nvidia", "NVIDIA"));
        Gpu {
            name: clean(name.trim_start_matches("GeForce ")),
            maker,
            busy: None,
            used: 0,
            total: 0,
            heat: None,
            fan: None,
            power: None,
            limit: None,
            clock: None,
            memory_clock: None,
            encoder: None,
            decoder: None,
            link: String::new(),
            slowed: "",
            asleep: false,
            line: History::default(),
            memory_line: History::default(),
            dir,
            hwmon,
            idle: None,
        }
    }

    pub fn memory_share(&self) -> f64 {
        // Its size is not known from the start.
        if self.total == 0 { 0.0 } else { self.used as f64 / self.total as f64 }
    }

    pub fn fan_note(&self) -> String {
        self.fan.as_ref().map_or(String::new(), |f| format!("fan {f}"))
    }

    fn look_amd(&mut self) {
        let at = |f: &str| number(&format!("{}/device/{f}", self.dir));
        let sensor = |f: &str| number(&format!("{}/{f}", self.hwmon.as_ref()?));
        let busy = at("gpu_busy_percent").map(|v| v / 100.0);
        let (used, total) = (at("mem_info_vram_used").unwrap_or(0.0), at("mem_info_vram_total").unwrap_or(0.0));
        let heat = sensor("temp1_input").map(|v| v / 1e3);
        let power = sensor("power1_average").or_else(|| sensor("power1_input")).map(|v| v / 1e6);
        let limit = sensor("power1_cap").map(|v| v / 1e6);
        let clock = sensor("freq1_input").map(|v| v / 1e6);
        let memory_clock = sensor("freq2_input").map(|v| v / 1e6);
        let fan = sensor("fan1_input").map(|v| format!("{v:.0} rpm"));
        (self.busy, self.used, self.total, self.heat) = (busy, used as u64, total as u64, heat);
        (self.power, self.limit, self.clock, self.memory_clock, self.fan) = (power, limit, clock, memory_clock, fan);
    }

    /// Intel counts the time it slept. The rest it was awake, which is as near to "busy"
    /// as it says without being asked for more.
    fn look_intel(&mut self) {
        let at = |f: &str| number(&format!("{}/{f}", self.dir));
        let slept = at("gt/gt0/rc6_residency_ms")
            .or_else(|| at("power/rc6_residency_ms"))
            .or_else(|| at("device/tile0/gt0/gtidle/idle_residency_ms"));
        let clock = at("gt_act_freq_mhz").or_else(|| at("device/tile0/gt0/freq0/act_freq"));
        let now = Instant::now();
        if let Some(ms) = slept.map(|s| s as u64) {
            if let Some((was, then)) = self.idle {
                let gap = (now - then).as_secs_f64() * 1e3;
                if gap > 150.0 {
                    self.busy = Some((1.0 - ms.saturating_sub(was) as f64 / gap).clamp(0.0, 1.0));
                }
            }
            self.idle = Some((ms, now));
        }
        self.clock = clock;
    }
}

fn slowed(why: u64) -> &'static str {
    match why {
        w if w & 0x68 != 0 => "to stay cool",
        w if w & 0x84 != 0 => "at its power limit",
        _ => "",
    }
}

struct Drm {
    maker: Maker,
    client: u64,
    engine: u64,
    memory: u64,
}

fn fdinfo(t: &str) -> Option<Drm> {
    let mut d = Drm { maker: Maker::Intel, client: 0, engine: 0, memory: 0 };
    let mut known = false;
    let (mut resident, mut old) = (0, 0);
    for l in t.lines() {
        let Some((k, v)) = l.split_once(':') else { continue };
        let mut w = v.split_whitespace();
        let first = w.next().unwrap_or("");
        let n = first.parse::<u64>().unwrap_or(0);
        let size = match w.next() {
            Some("KiB") => n << 10,
            Some("MiB") => n << 20,
            _ => n,
        };
        match k {
            "drm-driver" => {
                known = true;
                d.maker = match first {
                    "amdgpu" | "radeon" => Maker::Amd,
                    "i915" | "xe" => Maker::Intel,
                    _ => return None,
                };
            }
            "drm-client-id" => d.client = n,
            k if k.starts_with("drm-engine-") && !k.starts_with("drm-engine-capacity") => d.engine += n,
            k if k.starts_with("drm-resident-") => resident += size,
            k if k.starts_with("drm-memory-") => old += size,
            _ => {}
        }
    }
    d.memory = if resident > 0 { resident } else { old };
    known.then_some(d)
}

/// The name in the list of all devices that most systems have.
fn listed(vendor: &str, device: &str) -> Option<String> {
    let file =
        ["/usr/share/misc/pci.ids", "/usr/share/hwdata/pci.ids"].iter().find_map(|f| std::fs::File::open(f).ok())?;
    let mut inside = false;
    for l in BufReader::new(file).lines().map_while(Result::ok) {
        if inside && !l.starts_with(['\t', '#']) {
            return None;
        }
        if l.starts_with(vendor) {
            inside = true;
        } else if let Some(n) = l.strip_prefix('\t').filter(|_| inside).and_then(|l| l.strip_prefix(device)) {
            let n = n.trim();
            // "GP102 [GeForce GTX 1080 Ti]": the one people know.
            return Some(n.split_once('[').map_or(n, |b| b.1.trim_end_matches(']')).to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_uses_a_card() {
        let d = fdinfo(
            "pos: 0\ndrm-driver: amdgpu\ndrm-client-id: 9\ndrm-engine-gfx: 500 ns\ndrm-engine-compute: 20 ns\n\
             drm-memory-vram: 9 KiB\ndrm-resident-vram: 2048 KiB\n",
        )
        .unwrap();
        assert_eq!((d.maker, d.client, d.engine, d.memory), (Maker::Amd, 9, 520, 2 << 20));
        assert!(fdinfo("pos: 0\n").is_none());
    }

    #[test]
    fn reasons() {
        assert_eq!((slowed(0x20), slowed(0x4), slowed(0x1)), ("to stay cool", "at its power limit", ""));
    }
}
