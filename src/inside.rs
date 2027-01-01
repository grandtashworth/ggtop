//! One process from the inside: threads, files, connections, memory, limits.

use crate::proc::{bytes, field, kb, proc, text};
use crate::table::{Stat, read_stat};
use crate::text::{self, clean};
use std::collections::HashMap;
use std::time::Instant;

pub struct Thread {
    pub tid: i32,
    pub name: String,
    pub state: u8,
    pub cpu: f64,
    pub core: i32,
    ticks: u64,
}

pub struct Open {
    pub fd: i32,
    pub kind: &'static str,
    pub what: String,
}

pub struct Link {
    pub kind: &'static str,
    pub state: &'static str,
    pub here: String,
    pub there: String,
    pub waiting: u64,
    pub inode: u64,
    pub listens: bool,
}

pub struct Part {
    pub name: String,
    pub size: u64,
    pub own: u64,
    pub share: u64,
    pub swap: u64,
}

/// What everybody may know about a process, and what only its owner may.
#[derive(Default)]
pub struct Facts {
    pub gone: bool,
    pub user: u32,
    pub command: String,
    pub program: Option<String>,
    pub folder: Option<String>,
    pub service: String,
    pub files: Option<usize>,
    pub file_limit: Option<String>,
    pub swap: u64,
    pub peak: u64,
    pub share: Option<u64>,
    pub read: Option<f64>,
    pub write: Option<f64>,
    pub waited: f64,
    pub waits_in: String,
    pub oom: i64,
    pub major: f64,
    io: Option<(u64, u64)>,
    queued: Option<u64>,
    faults: Option<u64>,
}

pub struct Inside {
    pub pid: i32,
    pub started: u64,
    pub facts: Facts,
    pub threads: Vec<Thread>,
    pub files: Result<Vec<Open>, String>,
    pub links: Result<Vec<Link>, String>,
    pub parts: Result<Vec<Part>, String>,
    pub limits: Vec<(String, String)>,
    last_facts: Option<Instant>,
    last_threads: Option<Instant>,
}

pub const ROOT_ONLY: &str = "Only root and its owner see this. How to change that: ggtop --help";

fn refused<T>(_: std::io::Error) -> Result<T, String> {
    Err(ROOT_ONLY.into())
}

fn since(last: &mut Option<Instant>) -> Option<f64> {
    let now = Instant::now();
    last.replace(now).map(|l| (now - l).as_secs_f64().max(0.001))
}

impl Inside {
    pub fn new(pid: i32, started: u64) -> Inside {
        Inside {
            pid,
            started,
            facts: Facts::default(),
            threads: vec![],
            files: Ok(vec![]),
            links: Ok(vec![]),
            parts: Ok(vec![]),
            limits: vec![],
            last_facts: None,
            last_threads: None,
        }
    }

    fn path(&self, rest: &str) -> String {
        proc(&format!("{}/{rest}", self.pid))
    }

    pub fn read_facts(&mut self) {
        let gap = since(&mut self.last_facts);
        let stat = bytes(&self.path("stat"), 1024).ok().and_then(|b| read_stat(&b));
        let Some(stat) = stat.filter(|s| s.started == self.started) else {
            self.facts.gone = true;
            return;
        };
        let was = std::mem::take(&mut self.facts);
        let status = text(&self.path("status")).unwrap_or_default();
        let link = |n: &str| std::fs::read_link(self.path(n)).ok().map(|p| clean(&p.to_string_lossy()));
        let io = text(&self.path("io"))
            .ok()
            .and_then(|t| Some((field(&t, "read_bytes")?.parse().ok()?, field(&t, "write_bytes")?.parse().ok()?)));
        let per = |now: Option<u64>, was: Option<u64>| Some(now?.saturating_sub(was?) as f64 / gap?);
        let queued = queue_time(&self.path("schedstat"));
        self.facts = Facts {
            gone: false,
            user: field(&status, "Uid").and_then(|u| u.split_whitespace().nth(1)?.parse().ok()).unwrap_or(0),
            command: crate::table::command(self.pid),
            program: link("exe"),
            folder: link("cwd"),
            service: text(&self.path("cgroup")).map(|t| service(&t)).unwrap_or_default(),
            files: std::fs::read_dir(self.path("fd")).ok().map(Iterator::count),
            file_limit: text(&self.path("limits")).ok().and_then(|t| {
                let l = t.lines().find(|l| l.starts_with("Max open files"))?;
                l.split_whitespace().nth(3).map(str::to_string)
            }),
            swap: kb(&status, "VmSwap").unwrap_or(0),
            peak: kb(&status, "VmHWM").unwrap_or(0),
            share: was.share,
            read: per(io.map(|i| i.0), was.io.map(|i| i.0)),
            write: per(io.map(|i| i.1), was.io.map(|i| i.1)),
            waited: per(queued, was.queued).unwrap_or(0.0) / 1e9,
            waits_in: text(&self.path("wchan")).unwrap_or_default(),
            oom: text(&self.path("oom_score")).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0),
            major: per(Some(stat.major), was.faults).unwrap_or(0.0),
            io,
            queued,
            faults: Some(stat.major),
        };
    }

    /// Its fair part of the memory it shares with others. Slow for a large process.
    pub fn read_share(&mut self) {
        self.facts.share = text(&self.path("smaps_rollup")).ok().and_then(|t| kb(&t, "Pss"));
    }

    pub fn read_threads(&mut self) {
        let gap = since(&mut self.last_threads);
        let per_second = crate::sys::ticks();
        let was: HashMap<i32, u64> = self.threads.iter().map(|t| (t.tid, t.ticks)).collect();
        let mut now = vec![];
        for e in std::fs::read_dir(self.path("task")).into_iter().flatten().flatten() {
            let Some(tid) = e.file_name().to_str().and_then(|n| n.parse().ok()) else { continue };
            let Some(s) = self.thread_stat(tid) else { continue };
            let used = was.get(&tid).map_or(0, |w| s.ticks.saturating_sub(*w));
            now.push(Thread {
                tid,
                name: clean(&s.comm),
                state: s.state,
                cpu: used as f64 / per_second / gap.unwrap_or(1.0),
                core: s.core,
                ticks: s.ticks,
            });
        }
        now.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.ticks.cmp(&a.ticks)).then(a.tid.cmp(&b.tid)));
        self.threads = now;
    }

    fn thread_stat(&self, tid: i32) -> Option<Stat> {
        read_stat(&bytes(&self.path(&format!("task/{tid}/stat")), 1024).ok()?)
    }

    pub fn read_files(&mut self) {
        self.files = std::fs::read_dir(self.path("fd")).or_else(refused).map(|d| {
            let mut all: Vec<Open> = d
                .flatten()
                .take(5000)
                .filter_map(|e| {
                    let fd = e.file_name().to_str()?.parse().ok()?;
                    let (kind, what) = kind(&std::fs::read_link(e.path()).ok()?.to_string_lossy());
                    Some(Open { fd, kind, what: clean(&what) })
                })
                .collect();
            all.sort_by_key(|o| (o.kind != "file", o.kind, o.fd));
            all
        });
    }

    pub fn read_links(&mut self) {
        let mine: Result<HashMap<u64, i32>, String> = std::fs::read_dir(self.path("fd")).or_else(refused).map(|d| {
            d.flatten()
                .filter_map(|e| Some((socket(&std::fs::read_link(e.path()).ok()?.to_string_lossy())?, 0)))
                .collect()
        });
        self.links = mine.map(|m| {
            // Its own view: a container has a network of its own.
            let mut l = links(&self.path("net"));
            l.retain(|l| m.contains_key(&l.inode));
            l
        });
    }

    pub fn read_parts(&mut self) {
        self.parts = bytes(&self.path("smaps"), 1 << 26).or_else(refused).map(|b| parts(&String::from_utf8_lossy(&b)));
    }

    pub fn read_limits(&mut self) {
        let mut out = vec![];
        let group = text(&self.path("cgroup")).unwrap_or_default();
        if let Some(g) = group.lines().find_map(|l| l.strip_prefix("0::")) {
            let at =
                |f: &str| text(&crate::proc::sysfs(&format!("fs/cgroup{g}/{f}"))).ok().map(|t| t.trim().to_string());
            let size = |t: String| t.parse().map_or("no limit".into(), text::bytes);
            for (name, file) in [("Memory of its group", "memory.current"), ("Memory limit of its group", "memory.max")]
            {
                if let Some(v) = at(file) {
                    out.push((name.to_string(), size(v)));
                }
            }
            if let Some(v) = at("cpu.max") {
                let mut w = v.split(' ').map(str::parse::<f64>);
                let v = match (w.next(), w.next()) {
                    (Some(Ok(a)), Some(Ok(b))) => format!("{:.2} cores", a / b),
                    _ => "no limit".into(),
                };
                out.push(("Processor limit of its group".into(), v));
            }
            if let Some(v) = at("pids.current") {
                out.push(("Processes and threads in its group".into(), v));
            }
        }
        for l in text(&self.path("limits")).unwrap_or_default().lines().skip(1) {
            // Columns of a fixed width.
            let (Some(name), Some(soft)) = (l.get(..26), l.get(26..47)) else { continue };
            let unit = l.get(68..).unwrap_or("").trim();
            out.push((name.trim().to_string(), format!("{} {unit}", soft.trim())));
        }
        match bytes(&self.path("environ"), 1 << 20) {
            // Values are often passwords and keys. Only the names are kept.
            Ok(b) => out.extend(b.split(|c| *c == 0).filter_map(|v| {
                let name = &v[..v.iter().position(|c| *c == b'=')?];
                Some((format!("${}", clean(&String::from_utf8_lossy(name))), "is set".to_string()))
            })),
            Err(_) => out.push(("Environment".into(), ROOT_ONLY.into())),
        }
        self.limits = out;
    }
}

pub fn same(pid: i32, started: u64) -> bool {
    bytes(&proc(&format!("{pid}/stat")), 1024).ok().and_then(|b| read_stat(&b)).is_some_and(|s| s.started == started)
}

/// Ready to run, but no core was free. Nanoseconds.
fn queue_time(path: &str) -> Option<u64> {
    text(path).ok()?.split_whitespace().nth(1)?.parse().ok()
}

/// The systemd unit or container in a cgroup path.
fn service(t: &str) -> String {
    let path = t.lines().next().and_then(|l| l.splitn(3, ':').nth(2)).unwrap_or("");
    let unit = path.rsplit('/').find(|p| p.ends_with(".service") || p.ends_with(".scope"));
    let name = unit.unwrap_or(path.rsplit('/').next().unwrap_or(""));
    if let Some(id) = name.strip_prefix("docker-").and_then(|n| n.get(..12)) {
        return format!("container {id}");
    }
    clean(&name.replace("\\x2d", "-"))
}

fn socket(target: &str) -> Option<u64> {
    target.strip_prefix("socket:[")?.strip_suffix(']')?.parse().ok()
}

fn kind(t: &str) -> (&'static str, String) {
    match t {
        t if t.starts_with("socket:") => ("socket", t.into()),
        t if t.starts_with("pipe:") => ("pipe", t.into()),
        t if t.starts_with("anon_inode:") => ("kernel", t[11..].trim_matches(['[', ']']).into()),
        t if t.starts_with("/dev/") => ("device", t.into()),
        t if t.starts_with("/memfd:") => ("memory", t[7..].into()),
        t if t.ends_with(" (deleted)") => ("deleted", t.trim_end_matches(" (deleted)").into()),
        t => ("file", t.into()),
    }
}

/// All connections in a folder like /proc/net.
pub fn links(folder: &str) -> Vec<Link> {
    let mut out = vec![];
    for kind in ["tcp", "tcp6", "udp", "udp6"] {
        let t = text(&format!("{folder}/{kind}")).unwrap_or_default();
        out.extend(t.lines().skip(1).filter_map(|l| link(kind, l)));
    }
    out.sort_by_key(|l| (!l.listens, l.state != "connected"));
    out
}

fn link(kind: &'static str, l: &str) -> Option<Link> {
    let w: Vec<&str> = l.split_ascii_whitespace().collect();
    let state = u8::from_str_radix(w.get(3)?, 16).ok()?;
    let queue = w.get(4)?.split(':').flat_map(|n| u64::from_str_radix(n, 16)).sum();
    let (here, there) = (address(w[1])?, address(w[2])?);
    let udp = kind.starts_with("udp");
    let listens = state == 10 || udp && there.ends_with(":0");
    let state = match state {
        _ if listens => "listens",
        1 => "connected",
        2 | 3 => "connecting",
        6 => "just ended",
        8 => "other side left",
        _ if udp => "open",
        _ => "closing",
    };
    Some(Link {
        kind: kind.trim_end_matches('6'),
        state,
        here,
        there: if listens { String::new() } else { there },
        waiting: queue,
        inode: w.get(9)?.parse().ok()?,
        listens,
    })
}

/// The kernel writes addresses as numbers of its own byte order.
fn address(s: &str) -> Option<String> {
    let (ip, port) = s.split_once(':')?;
    let port = u16::from_str_radix(port, 16).ok()?;
    let words: Vec<[u8; 4]> =
        (0..ip.len() / 8).flat_map(|i| u32::from_str_radix(&ip[i * 8..i * 8 + 8], 16)).map(u32::to_ne_bytes).collect();
    if let [w] = words[..] {
        return Some(format!("{}:{port}", std::net::Ipv4Addr::from(w)));
    }
    let all: [u8; 16] = words.concat().try_into().ok()?;
    let ip = std::net::Ipv6Addr::from(all);
    Some(ip.to_ipv4_mapped().map_or_else(|| format!("[{ip}]:{port}"), |v4| format!("{v4}:{port}")))
}

/// Who holds which socket. Looks at every process, so not something to do often.
pub fn owners() -> HashMap<u64, i32> {
    let mut out = HashMap::new();
    for e in std::fs::read_dir(proc("")).into_iter().flatten().flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<i32>().ok()) else { continue };
        for f in std::fs::read_dir(e.path().join("fd")).into_iter().flatten().flatten() {
            if let Some(i) = std::fs::read_link(f.path()).ok().and_then(|t| socket(&t.to_string_lossy())) {
                out.entry(i).or_insert(pid);
            }
        }
    }
    out
}

fn parts(t: &str) -> Vec<Part> {
    let mut by: HashMap<String, Part> = HashMap::new();
    let mut name = String::new();
    for l in t.lines() {
        let first = l.split(' ').next().unwrap_or("");
        if !first.ends_with(':') {
            // 7f..-7f.. r-xp 00000000 08:01 1234    /usr/lib/libc.so.6
            let path = l.splitn(6, ' ').nth(5).unwrap_or("").trim();
            name = match path {
                "" => "its own data".into(),
                "[heap]" => "its own data (heap)".into(),
                p if p.starts_with("[stack") => "stack".into(),
                p if p.starts_with("[anon:") => format!("its own data ({})", clean(p[6..].trim_end_matches(']'))),
                p => clean(p),
            };
            continue;
        }
        let n = || l.split_ascii_whitespace().nth(1).and_then(|n| n.parse::<u64>().ok()).unwrap_or(0) * 1024;
        let p =
            by.entry(name.clone()).or_insert_with(|| Part { name: name.clone(), size: 0, own: 0, share: 0, swap: 0 });
        match first {
            "Size:" => p.size += n(),
            "Pss:" => p.share += n(),
            "Private_Clean:" | "Private_Dirty:" => p.own += n(),
            "Swap:" => p.swap += n(),
            _ => {}
        }
    }
    let mut all: Vec<Part> = by.into_values().filter(|p| p.share + p.swap > 0).collect();
    all.sort_by(|a, b| (b.share + b.swap).cmp(&(a.share + a.swap)).then_with(|| a.name.cmp(&b.name)));
    all
}

pub struct Deepest {
    pub name: String,
    pub state: u8,
    pub core: i32,
    pub cpu: f64,
    pub queued: f64,
    pub gave_way: f64,
    pub pushed_out: f64,
    /// What it asked the kernel for, and on which file.
    pub call: Option<String>,
    pub on: Option<String>,
    pub waits_in: String,
    pub stack: Vec<String>,
    last: Option<Instant>,
    before: [u64; 4],
}

impl Deepest {
    pub fn look(pid: i32, tid: i32, was: Option<Deepest>) -> Option<Deepest> {
        let at = |f: &str| proc(&format!("{pid}/task/{tid}/{f}"));
        let s = read_stat(&bytes(&at("stat"), 1024).ok()?)?;
        let status = text(&at("status")).unwrap_or_default();
        let n = |f| field(&status, f).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let now = [
            s.ticks,
            queue_time(&at("schedstat")).unwrap_or(0),
            n("voluntary_ctxt_switches"),
            n("nonvoluntary_ctxt_switches"),
        ];
        let mut last = was.as_ref().and_then(|w| w.last);
        let gap = since(&mut last);
        let before = was.map_or(now, |w| w.before);
        let per = |i: usize| gap.map_or(0.0, |g| now[i].saturating_sub(before[i]) as f64 / g);
        let (call, on) = call(pid, &text(&at("syscall")).unwrap_or_default());
        Some(Deepest {
            name: clean(&s.comm),
            state: s.state,
            core: s.core,
            cpu: per(0) / crate::sys::ticks(),
            queued: per(1) / 1e9,
            gave_way: per(2),
            pushed_out: per(3),
            call,
            on,
            waits_in: text(&at("wchan")).unwrap_or_default().trim().to_string(),
            stack: text(&at("stack"))
                .unwrap_or_default()
                .lines()
                .filter_map(|l| Some(l.split("] ").nth(1)?.split('+').next()?.to_string()))
                .collect(),
            last,
            before: now,
        })
    }
}

/// `7 0x3 0x7ffd...` : number of the call, then what it was given.
fn call(pid: i32, t: &str) -> (Option<String>, Option<String>) {
    let mut w = t.split_whitespace();
    let Some(n) = w.next().and_then(|n| n.parse::<i64>().ok()) else { return (None, None) };
    let Some((name, on_file)) = name_of(n) else { return (Some(format!("call number {n}")), None) };
    let fd = w.next().and_then(|a| i32::from_str_radix(a.trim_start_matches("0x"), 16).ok());
    let on = fd.filter(|_| on_file).and_then(|fd| {
        let to = std::fs::read_link(proc(&format!("{pid}/fd/{fd}"))).ok()?;
        Some(clean(&to.to_string_lossy()))
    });
    (Some(name.into()), on)
}

fn name_of(n: i64) -> Option<(&'static str, bool)> {
    #[cfg(target_arch = "x86_64")]
    const X86: [i64; 24] =
        [0, 1, 17, 18, 7, 23, 35, 230, 43, 288, 45, 47, 44, 46, 61, 247, 74, 75, 202, 232, 281, 270, 271, 16];
    #[cfg(not(target_arch = "x86_64"))]
    const X86: [i64; 24] =
        [63, 64, 67, 68, -1, -1, 101, 115, 202, 242, 207, 212, 206, 211, 260, 95, 82, 83, 98, 22, -1, 72, 73, 29];
    const NAMES: [(&str, bool); 24] = [
        ("read", true),
        ("write", true),
        ("pread64", true),
        ("pwrite64", true),
        ("poll", false),
        ("select", false),
        ("nanosleep", false),
        ("clock_nanosleep", false),
        ("accept", true),
        ("accept4", true),
        ("recvfrom", true),
        ("recvmsg", true),
        ("sendto", true),
        ("sendmsg", true),
        ("wait4", false),
        ("waitid", false),
        ("fsync", true),
        ("fdatasync", true),
        ("futex", false),
        ("epoll_wait", false),
        ("epoll_pwait", false),
        ("pselect6", false),
        ("ppoll", false),
        ("ioctl", true),
    ];
    X86.iter().position(|x| *x == n).map(|i| NAMES[i])
}

/// The name of a kernel function where something waits, in words.
pub fn waiting_for(place: &str) -> &'static str {
    const WORDS: [(&str, &str); 24] = [
        ("futex", "another of its threads"),
        ("epoll", "something to happen (a connection, a timer)"),
        ("poll_schedule", "something to happen (a connection, a key)"),
        ("do_select", "something to happen"),
        ("nanosleep", "time to pass"),
        ("pipe", "another program at the other end of a pipe"),
        ("unix_stream", "another program on this computer"),
        ("skb_wait", "data from the network"),
        ("inet_csk_accept", "somebody to connect"),
        ("tcp", "the network"),
        ("sk_wait", "the network"),
        ("do_wait", "a process it started"),
        ("sigsuspend", "a signal"),
        ("sigtimedwait", "a signal"),
        ("n_tty_read", "somebody to type"),
        ("folio_wait", "the disk"),
        ("io_schedule", "the disk"),
        ("jbd2", "the disk (journal)"),
        ("btrfs", "the disk (btrfs)"),
        ("nfs", "a network drive"),
        ("worker_thread", "work for the kernel"),
        ("kthread", "work for the kernel"),
        ("poll", "something to happen (a connection, a key)"),
        ("select", "something to happen"),
    ];
    WORDS.iter().find(|w| place.contains(w.0)).map_or("", |w| w.1)
}

pub fn state(s: u8) -> &'static str {
    match s {
        b'R' => "running",
        b'S' => "waiting",
        b'D' => "stuck on a device",
        b'Z' => "ended, not collected",
        b'T' => "stopped",
        b't' => "stopped by a debugger",
        b'I' => "idle",
        _ => "ending",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(address("0100007F:1F90").unwrap(), "127.0.0.1:8080");
        assert_eq!(address("00000000000000000000000001000000:0050").unwrap(), "[::1]:80");
        assert_eq!(address("0000000000000000FFFF00000100007F:0016").unwrap(), "127.0.0.1:22");
        assert!(address("zz").is_none());
    }

    #[test]
    fn connections() {
        let l = link("tcp", "0: 0100007F:1F90 00000000:0000 0A 00000000:00000003 00:00000000 00000000 1000 0 777 1")
            .unwrap();
        assert!(l.listens && l.inode == 777 && l.waiting == 3 && l.there.is_empty());
    }

    #[test]
    fn units() {
        assert_eq!(service("0::/system.slice/nginx.service\n"), "nginx.service");
        assert_eq!(service("0::/system.slice/docker-0123456789abcdef.scope\n"), "container 0123456789ab");
        assert_eq!(service("0::/user.slice/user-1.slice/user@1.service/app.slice/app-a.scope\n"), "app-a.scope");
    }

    #[test]
    fn memory_parts() {
        let p = parts(
            "1-2 rw-p 0 00:00 0 \nSize: 8 kB\nPss: 4 kB\nPrivate_Dirty: 4 kB\nSwap: 0 kB\nVmFlags: rd\n\
             3-4 r-xp 0 08:01 5      /lib/a b.so\nSize: 100 kB\nPss: 50 kB\nSwap: 1 kB\n",
        );
        assert_eq!(p.len(), 2);
        assert_eq!((p[0].name.as_str(), p[0].share, p[0].swap), ("/lib/a b.so", 50 * 1024, 1024));
        assert_eq!((p[1].name.as_str(), p[1].own), ("its own data", 4096));
    }

    #[test]
    fn kinds() {
        assert_eq!(kind("/tmp/x (deleted)"), ("deleted", "/tmp/x".into()));
        assert_eq!(kind("anon_inode:[eventpoll]"), ("kernel", "eventpoll".into()));
        assert_eq!(socket("socket:[12]"), Some(12));
    }
}
