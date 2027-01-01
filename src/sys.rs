//! The few things Linux only offers through C. All `unsafe` in the program is in this file.
#![allow(unsafe_code)]

use std::ffi::CString;
use std::io;
use std::mem::{size_of, zeroed};
use std::os::fd::RawFd;
use std::sync::OnceLock;

static BEFORE: OnceLock<libc::termios> = OnceLock::new();

/// Keys arrive one at a time and unseen, until `cooked` is called.
pub fn raw() -> io::Result<()> {
    unsafe {
        let mut t: libc::termios = zeroed();
        if libc::tcgetattr(0, &mut t) != 0 {
            return Err(io::Error::last_os_error());
        }
        let _ = BEFORE.set(t);
        libc::cfmakeraw(&mut t);
        t.c_cc[libc::VMIN] = 0;
        t.c_cc[libc::VTIME] = 0;
        check(libc::tcsetattr(0, libc::TCSAFLUSH, &t))
    }
}

pub fn cooked() {
    if let Some(t) = BEFORE.get() {
        unsafe { libc::tcsetattr(0, libc::TCSAFLUSH, t) };
    }
}

pub fn is_terminal() -> bool {
    unsafe { libc::isatty(0) == 1 && libc::isatty(1) == 1 }
}

/// Columns and rows.
pub fn terminal_size() -> (usize, usize) {
    unsafe {
        let mut w: libc::winsize = zeroed();
        if libc::ioctl(1, libc::TIOCGWINSZ, &mut w) == 0 && w.ws_col > 0 && w.ws_row > 0 {
            return (w.ws_col as usize, w.ws_row as usize);
        }
    }
    (80, 24)
}

/// Signals as something to read, so that none is missed between two waits.
pub fn signals() -> io::Result<RawFd> {
    unsafe {
        let mut set: libc::sigset_t = zeroed();
        libc::sigemptyset(&mut set);
        for s in [libc::SIGWINCH, libc::SIGTERM, libc::SIGINT, libc::SIGHUP, libc::SIGCONT] {
            libc::sigaddset(&mut set, s);
        }
        check(libc::sigprocmask(libc::SIG_BLOCK, &set, std::ptr::null_mut()))?;
        let fd = libc::signalfd(-1, &set, libc::SFD_NONBLOCK | libc::SFD_CLOEXEC);
        if fd < 0 { Err(io::Error::last_os_error()) } else { Ok(fd) }
    }
}

pub fn next_signal(fd: RawFd) -> Option<i32> {
    unsafe {
        let mut s: libc::signalfd_siginfo = zeroed();
        let n = size_of::<libc::signalfd_siginfo>();
        (libc::read(fd, (&raw mut s).cast(), n) == n as isize).then_some(s.ssi_signo as i32)
    }
}

/// Reads what is there from the keyboard. `None` when the terminal is gone.
pub fn keyboard(buf: &mut [u8]) -> Option<usize> {
    let n = unsafe { libc::read(0, buf.as_mut_ptr().cast(), buf.len()) };
    if n >= 0 {
        return Some(n as usize);
    }
    let e = io::Error::last_os_error();
    matches!(e.kind(), io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock).then_some(0)
}

pub struct Ready {
    pub read: bool,
    pub gone: bool,
}

pub fn wait<const N: usize>(fds: [RawFd; N], ms: i32) -> [Ready; N] {
    let mut p = fds.map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
    let n = unsafe { libc::poll(p.as_mut_ptr(), N as libc::nfds_t, ms) };
    p.map(|p| Ready {
        read: n > 0 && p.revents & libc::POLLIN != 0,
        gone: n > 0 && p.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0,
    })
}

/// Ctrl+Z.
pub fn stop_self() {
    unsafe { libc::raise(libc::SIGSTOP) };
}

/// Processor time this program has used so far, in nanoseconds.
pub fn own_time() -> u64 {
    unsafe {
        let mut t: libc::timespec = zeroed();
        libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t);
        t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
    }
}

pub fn ticks() -> f64 {
    unsafe { libc::sysconf(libc::_SC_CLK_TCK) as f64 }
}

pub fn page() -> u64 {
    unsafe { libc::sysconf(libc::_SC_PAGESIZE) as u64 }
}

pub fn user() -> u32 {
    unsafe { libc::geteuid() }
}

/// Size, and what is left for ordinary users.
pub fn space(path: &str) -> Option<(u64, u64)> {
    let path = CString::new(path).ok()?;
    unsafe {
        let mut s: libc::statvfs = zeroed();
        if libc::statvfs(path.as_ptr(), &mut s) != 0 {
            return None;
        }
        #[allow(clippy::unnecessary_cast)]
        let (unit, all, free, avail) = (s.f_frsize as u64, s.f_blocks as u64, s.f_bfree as u64, s.f_bavail as u64);
        // As df does: what is kept back for root counts as neither used nor free.
        Some(((all - free + avail) * unit, avail * unit))
    }
}

/// Sends a signal to the process that `still_it` confirms. The handle is taken first,
/// so a number that was given to another process meanwhile is never hit.
pub fn signal(pid: i32, sig: i32, still_it: impl Fn() -> bool) -> io::Result<()> {
    unsafe {
        let fd = libc::syscall(libc::SYS_pidfd_open, pid, 0) as i32;
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let r = if still_it() {
            let none = std::ptr::null::<libc::siginfo_t>();
            check(libc::syscall(libc::SYS_pidfd_send_signal, fd, sig, none, 0) as i32)
        } else {
            Err(io::Error::from_raw_os_error(libc::ESRCH))
        };
        libc::close(fd);
        r
    }
}

fn check(r: i32) -> io::Result<()> {
    if r == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

// ---- rights
//
// Installed with the setuid bit, ggtop starts as root. It becomes the person who started
// it before it does anything else, and keeps only the right to look, which is off except
// inside `raised`. So dotfiles, signals, the window and other programs are all handled
// with the person's own rights, and nobody can use ggtop to become root.

const LOOK: [u32; 3] =
    [2 /* DAC_READ_SEARCH */, 19 /* SYS_PTRACE */, 21 /* SYS_ADMIN, for kernel stacks */];

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Caps {
    effective: u32,
    permitted: u32,
    inheritable: u32,
}

fn caps() -> [Caps; 2] {
    let (head, mut c) = ([0x2008_0522u32, 0], [Caps::default(); 2]);
    unsafe { libc::syscall(libc::SYS_capget, &head, &mut c) };
    c
}

fn set_caps(permitted: u32, effective: u32) -> io::Result<()> {
    let head = [0x2008_0522u32, 0];
    let c = [Caps { effective, permitted, inheritable: 0 }, Caps::default()];
    unsafe { check(libc::syscall(libc::SYS_capset, &head, &c) as i32) }
}

/// The first thing the program does. `Err` means it must not go on.
pub fn settle() -> io::Result<()> {
    unsafe {
        let (real, now) = (libc::getuid(), libc::geteuid());
        if real == 0 {
            return Ok(());
        }
        if now == 0 {
            check(libc::prctl(libc::PR_SET_KEEPCAPS, 1, 0, 0, 0))?;
            check(libc::setresuid(real, real, real))?;
            check(libc::prctl(libc::PR_SET_KEEPCAPS, 0, 0, 0, 0))?;
            if libc::setuid(0) == 0 {
                return Err(io::Error::other("root could not be given up"));
            }
        }
    }
    let keep = caps()[0].permitted & LOOK.iter().fold(0, |m, c| m | 1 << c);
    set_caps(keep, 0)
}

/// For good. Somebody who chooses which files are read must read them as themselves.
pub fn forget_rights() -> io::Result<()> {
    if user() == 0 { Ok(()) } else { set_caps(0, 0) }
}

/// May it see inside everybody's processes?
pub fn sees_all() -> bool {
    user() == 0 || caps()[0].permitted & 1 << 19 != 0
}

/// Only for reading what the kernel says. Never for files a person can name, and never
/// around starting a program.
pub fn raised<T>(f: impl FnOnce() -> T) -> T {
    let may = if user() == 0 { 0 } else { caps()[0].permitted };
    if may == 0 {
        return f();
    }
    let _ = set_caps(may, may);
    let r = f();
    if set_caps(may, 0).is_err() {
        // Going on with more rights than meant is worse than ending.
        std::process::abort();
    }
    r
}

/// Reading from it gives what is there, and never waits.
pub fn never_wait(fd: RawFd) {
    unsafe {
        let f = libc::fcntl(fd, libc::F_GETFL);
        libc::fcntl(fd, libc::F_SETFL, f | libc::O_NONBLOCK);
    }
}

/// A program that ends when ggtop ends, however that happens.
pub fn tie(c: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    unsafe {
        c.pre_exec(|| check(libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL)));
    }
}

/// Holds a program that ggtop itself started, or lets it go on.
pub fn hold(child: &std::process::Child, still: bool) {
    unsafe { libc::kill(child.id() as i32, if still { libc::SIGSTOP } else { libc::SIGCONT }) };
}
