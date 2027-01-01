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
         ("graphics", [], "5"), ("sensors", [], "6"), ("only gpu", ["gpu"], ""), ("every panel", "summary cpu memory gpu disk network cores sensors space waiting programs".split(), ""),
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


def family(pid):
    """It and what it started: NVIDIA's tool counts too."""
    kids = open(f"/proc/{pid}/task/{pid}/children").read().split()
    return [pid] + [g for k in kids for g in family(int(k))]


def used(pid):
    """Seconds of processor time, from the scheduler: exact, where utime counts in hundredths."""
    live = sum(int(open(f"/proc/{p}/task/{t}/schedstat").read().split()[0]) for p in family(pid) for t in os.listdir(f"/proc/{p}/task")) / 1e9
    # And those that came and went.
    gone = open(f"/proc/{pid}/stat").read().rsplit(")", 1)[1].split()
    return live + (int(gone[13]) + int(gone[14])) / os.sysconf("SC_CLK_TCK")


def memory(pid):
    """A library that several helpers use is in memory once: the fair share of each. In MB."""
    return sum(next(int(l.split()[1]) for l in open(f"/proc/{p}/smaps_rollup") if l.startswith("Pss:")) for p in family(pid)) / 1024


jobs = [(n, True, start([ggtop, *a], k)) for n, a, k in PAGES] + [(o, False, start(o.split())) for o in others]
time.sleep(8)
before = [used(j[2]) for j in jobs]
parts = lambda pid: {p: (open(f"/proc/{p}/cmdline").read().replace("\0", " ")[:40], sum(int(open(f"/proc/{p}/task/{t}/schedstat").read().split()[0]) for t in os.listdir(f"/proc/{p}/task")) / 1e9) for p in family(pid)}
split = [parts(j[2]) for j in jobs]
began = time.monotonic()
time.sleep(seconds)
took = time.monotonic() - began
good = True
print(f"{sum(d.isdigit() for d in os.listdir('/proc'))} processes, {took:.0f} seconds")
for (name, ours, pid), b, old in zip(jobs, before, split):
    share = (used(pid) - b) / took * 100
    mb = memory(pid)
    fits = not ours or share <= .5 and mb <= 50
    good &= fits
    print(f"{'ggtop: ' if ours else ''}{name:<{12 if ours else 19}} {share:5.2f}% of a core   {mb:5.1f} MB{'' if fits else '   OVER'}")
    if not fits:
        for p, (what, now) in parts(pid).items():
            print(f"       {(now - old.get(p, (0, 0))[1]) / took * 100:5.2f}%  {what}")
    os.kill(pid, 15)
sys.exit(0 if good else "ggtop is over its budget")
