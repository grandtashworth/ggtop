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
