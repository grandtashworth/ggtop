//! Where the numbers come from. `/proc` and `/sys`, or a copy of them somewhere else:
//! the host's, seen from a container, or a made-up one for tests.

use std::fs::File;
use std::io::Read;
use std::os::unix::fs::FileExt;
use std::sync::OnceLock;

static ROOTS: OnceLock<(String, String)> = OnceLock::new();

pub fn set_roots(proc: Option<String>, sys: Option<String>) {
    let _ = ROOTS.set((proc.unwrap_or("/proc".into()), sys.unwrap_or("/sys".into())));
}

pub fn proc(rest: &str) -> String {
    format!("{}/{rest}", ROOTS.get().map_or("/proc", |r| &r.0))
}

pub fn sysfs(rest: &str) -> String {
    format!("{}/{rest}", ROOTS.get().map_or("/sys", |r| &r.1))
}

pub fn is_real() -> bool {
    ROOTS.get().is_none_or(|r| r.0 == "/proc")
}

/// A file of the kernel, kept open: asking again costs one call instead of three.
pub struct Kept(Option<File>);

impl Kept {
    pub fn open(path: &str) -> Kept {
        Kept(File::open(path).ok())
    }

    pub fn read<'a>(&self, buf: &'a mut Vec<u8>) -> Option<&'a str> {
        let f = self.0.as_ref()?;
        if buf.len() < 8192 {
            buf.resize(8192, 0);
        }
        let mut n = 0;
        loop {
            match f.read_at(&mut buf[n..], n as u64) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(_) => return None,
            }
            if n == buf.len() {
                buf.resize(n * 2, 0);
            }
        }
        std::str::from_utf8(&buf[..n]).ok()
    }
}

/// At most `most` bytes, so that a server with a million connections stays usable.
pub fn bytes(path: &str, most: u64) -> std::io::Result<Vec<u8>> {
    let mut v = Vec::new();
    File::open(path)?.take(most).read_to_end(&mut v)?;
    Ok(v)
}

pub fn text(path: &str) -> std::io::Result<String> {
    bytes(path, 1 << 22).map(|v| String::from_utf8_lossy(&v).into_owned())
}

/// `Name:   123 kB` in a file like /proc/meminfo or /proc/PID/status.
pub fn field<'a>(all: &'a str, name: &str) -> Option<&'a str> {
    all.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(':')).map(str::trim)
}

pub fn kb(all: &str, name: &str) -> Option<u64> {
    field(all, name)?.split_whitespace().next()?.parse::<u64>().ok().map(|n| n * 1024)
}

/// Nanoseconds a program that ggtop started has used. The file of the process itself has
/// only its first thread, and NVIDIA's tool works in a second one.
pub fn used_by(pid: u32) -> u64 {
    let threads = std::fs::read_dir(format!("/proc/{pid}/task")).into_iter().flatten().flatten();
    threads
        .filter_map(|t| std::fs::read_to_string(t.path().join("schedstat")).ok())
        .filter_map(|t| t.split(' ').next()?.parse::<u64>().ok())
        .sum()
}
