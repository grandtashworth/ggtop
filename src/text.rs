//! Numbers and names as people read them.

pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let (mut v, mut u) = (n as f64, 0);
    while v >= 999.5 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 || v >= 99.95 { format!("{v:.0} {}", UNITS[u]) } else { format!("{v:.1} {}", UNITS[u]) }
}

pub fn rate(n: f64) -> String {
    if n < 1.0 { "0".into() } else { format!("{}/s", bytes(n as u64)) }
}

pub fn count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn many(n: usize, one: &str, more: &str) -> String {
    format!("{} {}", count(n as u64), if n == 1 { one } else { more })
}

pub fn span(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    match s {
        0..60 => many(s as usize, "second", "seconds"),
        60..3600 => many((s / 60) as usize, "minute", "minutes"),
        3600..86400 => format!("{} h {} min", s / 3600, s % 3600 / 60),
        _ => format!("{}, {} h", many((s / 86400) as usize, "day", "days"), s % 86400 / 3600),
    }
}

/// Process names and paths are chosen by other people. Nothing in them may move the
/// cursor, change colours or turn the direction of the text.
pub fn safe(c: char) -> char {
    match c {
        '\n' | '\t' => ' ',
        '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' => '?',
        c if c.is_control() => '?',
        c => c,
    }
}

pub fn clean(s: &str) -> String {
    s.chars().map(safe).collect()
}

/// Cells a character takes in a terminal.
pub fn width(c: char) -> usize {
    match c as u32 {
        0x300..=0x36f | 0xfe00..=0xfe0f | 0x20d0..=0x20ff => 0,
        0x1100..=0x115f
        | 0x2e80..=0xa4cf
        | 0xac00..=0xd7a3
        | 0xf900..=0xfaff
        | 0xfe30..=0xfe6f
        | 0xff00..=0xff60
        | 0xffe0..=0xffe6
        | 0x1f300..=0x1f64f
        | 0x1f680..=0x1f6ff
        | 0x1f900..=0x1f9ff
        | 0x20000..=0x3fffd => 2,
        _ => 1,
    }
}

const INTERPRETERS: [&str; 11] = ["python", "node", "perl", "ruby", "bash", "sh", "dash", "zsh", "java", "php", "deno"];

/// What a person would call this: "firefox" for all of its processes, "backup.py" and
/// not "python3". `cmd` is /proc/PID/cmdline as it is.
pub fn program(comm: &str, cmd: &[u8]) -> String {
    let all = String::from_utf8_lossy(cmd);
    let mut args = all.split('\0').filter(|a| !a.is_empty());
    let Some(first) = args.next() else {
        // Threads of the kernel: kworker/3:1-events, ksoftirqd/0
        return clean(comm.split(['/', ':']).next().unwrap_or(comm));
    };
    // Some write a title over their arguments: "nginx: worker process", "chrome --type=gpu".
    let first = first.split(" -").next().unwrap_or(first);
    let first = match first.split_once(": ") {
        Some((name, _)) if !name.contains('/') || name.starts_with('/') => name,
        _ => first,
    };
    let base = |s: &str| s.trim_end_matches('/').rsplit('/').next().unwrap_or(s).to_string();
    let name = base(first).trim_start_matches('-').to_string();
    // redis writes its address behind its name: "redis-server *:6379".
    if name.split_once(' ').is_some_and(|n| n.0 == comm) {
        return clean(comm);
    }
    if name.is_empty() || first.starts_with("/proc/self/") {
        return clean(comm);
    }
    let kind = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    if INTERPRETERS.contains(&kind) {
        while let Some(a) = args.next() {
            match a {
                "-c" | "-e" | "-lc" => break,
                "-m" | "-jar" => return args.next().map_or_else(|| clean(&name), |m| clean(&base(m))),
                "-cp" | "-classpath" | "-W" | "-X" | "-r" | "--require" => drop(args.next()),
                a if a.starts_with('-') => {}
                a => return clean(&base(a)),
            }
        }
    }
    clean(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1023), "1.0 KB");
        assert_eq!(bytes(1536), "1.5 KB");
        assert_eq!(bytes(16 << 30), "16.0 GB");
        assert_eq!(bytes(200 << 20), "200 MB");
        assert_eq!(count(1234567), "1,234,567");
        assert_eq!(count(999), "999");
        assert_eq!(span(61.0), "1 minute");
        assert_eq!(span(90000.0), "1 day, 1 h");
    }

    #[test]
    fn names() {
        let p = |c, a: &[u8]| program(c, a);
        assert_eq!(p("Isolated Web Co", b"/usr/lib/firefox/firefox\0-contentproc\0"), "firefox");
        assert_eq!(p("python3", b"/usr/bin/python3\0-u\0/srv/backup.py\0--all\0"), "backup.py");
        assert_eq!(p("python3.11", b"python3.11\0-m\0http.server\0"), "http.server");
        assert_eq!(p("nginx", b"nginx: worker process\0\0\0"), "nginx");
        assert_eq!(p("nginx", b"nginx: master process /usr/sbin/nginx -g daemon on;\0"), "nginx");
        assert_eq!(p("chrome", b"/opt/google/chrome/chrome --type=renderer --lang=en\0"), "chrome");
        assert_eq!(p("redis-server", b"/usr/bin/redis-server *:6379\0"), "redis-server");
        assert_eq!(p("bash", b"-bash\0"), "bash");
        assert_eq!(p("sh", b"sh\0-c\0sleep 1\0"), "sh");
        assert_eq!(p("kworker/3:1-ev", b""), "kworker");
        assert_eq!(p("slack", b"/proc/self/exe\0--type=zygote\0"), "slack");
        assert_eq!(p("java", b"java\0-Xmx1g\0-jar\0/opt/app/shop.jar\0"), "shop.jar");
    }

    #[test]
    fn nothing_reaches_the_terminal() {
        assert_eq!(clean("a\x1b[2Jb\u{202e}c\nd\u{9b}"), "a?[2Jb?c d?");
        assert_eq!(program("x", b"/tmp/\x1b]0;hi\x07\0"), "?]0;hi?");
    }
}
