#!/usr/bin/env python3
"""The window, with a real mouse and keyboard: tests/window.py path/to/ggtop [folder for pictures]

Needs Xvfb, xdotool and ImageMagick, and brings its own X server: nothing appears on the desktop."""
import os, re, subprocess, sys, tempfile, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE + "/../tools")
import demo

ggtop, shots = os.path.abspath(sys.argv[1]), (sys.argv[2:] or [tempfile.mkdtemp()])[0]
os.makedirs(shots, exist_ok=True)
os.environ["DISPLAY"] = ":97"
x = subprocess.Popen(["Xvfb", ":97", "-screen", "0", "1600x1000x24"], stderr=subprocess.DEVNULL)
time.sleep(1)
d = tempfile.mkdtemp()
world = demo.Demo(d)
world.step(1)


def move():
    last = time.monotonic()
    while True:
        time.sleep(.1)
        now = time.monotonic()
        world.step(now - last)
        last = now


threading.Thread(target=move, daemon=True).start()
run = lambda *a: subprocess.run(a, capture_output=True, text=True, check=True).stdout.strip()
app = subprocess.Popen([ggtop, "--window", "--proc", d + "/proc", "--sys", d + "/sys"])
bad = []


def check(what, good):
    print("ok  " if good else "BAD ", what)
    if not good:
        bad.append(what)


def picture(name):
    """The window as it is on the screen, and how many of its dots are different from the last."""
    f = f"{shots}/{name}.png"
    run("import", "-window", win, f)
    return f


def differs(a, b, area):
    r = subprocess.run(["compare", "-metric", "AE", "-extract", area, a, b, "null:"], capture_output=True, text=True)
    return float(re.match(r"[\d.e+]+", r.stderr).group())


try:
    win = run("xdotool", "search", "--sync", "--onlyvisible", "--name", "^ggtop$").split()[0]
    time.sleep(1.5)
    size = dict(l.split("=") for l in run("xdotool", "getwindowgeometry", "--shell", win).splitlines())
    w, h = int(size["WIDTH"]), int(size["HEIGHT"])
    head = "700x24+0+0"
    now = picture("now")
    colours = int(run("identify", "-format", "%k", now))
    check(f"it paints ({colours} colours, {w} x {h})", colours > 60)
    run("xdotool", "windowfocus", win, "key", "1")
    time.sleep(1)
    cpu = picture("processor")
    check("a key opens a page", differs(now, cpu, head) > 50)
    run("xdotool", "key", "Escape")
    time.sleep(1)
    check("Esc goes back to the same", differs(now, picture("back"), "300x24+0+0") == 0)
    run("xdotool", "mousemove", "--window", win, str(w * 3 // 4), str(h // 4), "click", "1")
    time.sleep(1)
    memory = picture("memory")
    check("a click opens a page", differs(now, memory, head) > 50 and differs(cpu, memory, head) > 50)
    run("xdotool", "key", "slash", "p", "o", "s", "t", "g")
    time.sleep(1)
    picture("find")
    run("xdotool", "key", "Return", "Return")
    time.sleep(2.6)
    picture("program")
    run("xdotool", "windowsize", win, "760", "420")
    time.sleep(1)
    small = picture("small")
    check("it follows its size", run("identify", "-format", "%w", small) == "760")
    rss = next(int(l.split()[1]) for l in open(f"/proc/{app.pid}/status") if l.startswith("VmRSS")) / 1024
    used = lambda: int(open(f"/proc/{app.pid}/schedstat").read().split()[0]) / 1e9
    run("xdotool", "key", "Escape", "Escape", "Escape")
    run("xdotool", "windowsize", win, str(w), str(h))
    time.sleep(5)
    a, t = used(), time.monotonic()
    time.sleep(20)
    share = (used() - a) / (time.monotonic() - t) * 100
    check(f"it stays small: {share:.2f}% of a core, {rss:.1f} MB", share <= .5 and rss <= 50)
    check("it is still there", app.poll() is None)
    run("xdotool", "key", "q")
    check("q ends it", app.wait(5) == 0)

    # Two small ones, each put somewhere, kept with a name, and there again.
    wm = subprocess.Popen(["openbox"], stderr=subprocess.DEVNULL)
    time.sleep(2)
    home = tempfile.mkdtemp()
    os.environ.update(HOME=home, SHELL="/bin/bash")
    base = [ggtop, "--window", "--proc", d + "/proc", "--sys", d + "/sys"]

    def where(title):
        w = run("xdotool", "search", "--sync", "--onlyvisible", "--name", f"^{title}$").split()[0]
        time.sleep(1.5)
        # Not xdotool: it counts the frame twice.
        g = run("xwininfo", "-id", w)
        return w, tuple(int(re.search(k + r":\s+(-?\d+)", g).group(1)) for k in ("upper-left X", "upper-left Y", "Width", "Height"))

    one = subprocess.Popen(base + ["gpu", "--geometry", "60x10+900+100"])
    w1, at = where("ggtop gpu")
    check(f"it opens where it is told to {at}", abs(at[0] - 900) < 3 and abs(at[1] - 100) < 3)
    run("xdotool", "windowmove", w1, "1000", "500")
    time.sleep(1)
    moved = where("ggtop gpu")[1]
    run("xdotool", "windowactivate", "--sync", w1)
    for k in "s c o r n e r Return".split():
        run("xdotool", "key", k)
    time.sleep(1)
    print("     kept:", open(home + "/.bashrc" if os.path.exists(home + "/.bashrc") else home + "/.profile").read().split("\n")[1])
    two = subprocess.Popen(base + ["disk", "network", "--geometry", "70x8+20+600"])
    where("ggtop disk network")
    run("import", "-window", "root", f"{shots}/two.png")
    check("two stand side by side", one.poll() is None and two.poll() is None)
    one.terminate()
    one.wait(5)
    again = subprocess.Popen(base + ["corner"])
    back = where("ggtop corner")[1]
    check(f"a kept one comes back to its place {moved} {back}", all(abs(a - b) < 3 for a, b in zip(moved, back)))
    for p in (two, again, wm):
        p.terminate()
finally:
    app.kill()
    x.terminate()
sys.exit(f"{len(bad)} went wrong" if bad else 0)
