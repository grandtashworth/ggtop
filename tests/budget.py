#!/usr/bin/env python3
"""What ggtop costs, on its dear pages too, beside others:

    tests/budget.py path/to/ggtop [seconds] [other programs...]

Fails when a page needs more than 0.5% of a core or 50 MB. All run at the same time."""
import fcntl, os, pty, struct, sys, termios, threading, time

ggtop, seconds, others = os.path.abspath(sys.argv[1]), float((sys.argv[2:] or [40])[0]), sys.argv[3:]


def rss(pid):
    try:
        return int(open(f"/proc/{pid}/statm").read().split()[1]) * os.access(f"/proc/{pid}/fd", os.R_OK)
    except OSError:
        return 0


# The largest process of which this user may see everything.
large = max((p for p in os.listdir("/proc") if p.isdigit()), key=rss)
PAGES = [("now", [], ""), ("processor", [], "1"), ("disk", [], "3"), ("network", [], "4"),
         ("process", [large], ""), ("its files", [large], "\t"), ("its memory", [large], "\t\t\t")]


def start(cmd, keys=""):
    pid, fd = pty.fork()
    if pid == 0:
        os.environ["TERM"] = "xterm-256color"
        os.execvp(cmd[0], cmd)
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 140, 0, 0))

    def drain():
        try:
            while os.read(fd, 65536):
                pass
        except OSError:
            pass
    threading.Thread(target=drain, daemon=True).start()
    time.sleep(.5)
    os.write(fd, keys.encode())
    return pid


def used(pid):
    """Seconds of processor time, from the scheduler: exact, where utime counts in hundredths."""
    return sum(int(open(f"/proc/{pid}/task/{t}/schedstat").read().split()[0]) for t in os.listdir(f"/proc/{pid}/task")) / 1e9


jobs = [(n, True, start([ggtop, *a], k)) for n, a, k in PAGES] + [(o, False, start(o.split())) for o in others]
time.sleep(8)
before = [used(j[2]) for j in jobs]
began = time.monotonic()
time.sleep(seconds)
took = time.monotonic() - began
good = True
print(f"{sum(d.isdigit() for d in os.listdir('/proc'))} processes, {took:.0f} seconds")
for (name, ours, pid), b in zip(jobs, before):
    share = (used(pid) - b) / took * 100
    mb = next(int(l.split()[1]) for l in open(f"/proc/{pid}/status") if l.startswith("VmRSS")) / 1024
    fits = not ours or share <= .5 and mb <= 50
    good &= fits
    print(f"{'ggtop: ' if ours else ''}{name:<{12 if ours else 19}} {share:5.2f}% of a core   {mb:5.1f} MB{'' if fits else '   OVER'}")
    os.kill(pid, 15)
sys.exit(0 if good else "ggtop is over its budget")
