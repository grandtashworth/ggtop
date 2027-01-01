#!/usr/bin/env python3
"""The whole program, from outside: tests/cli.py path/to/ggtop"""
import codecs, fcntl, os, pathlib, pty, re, select, shutil, signal, struct, subprocess, sys, tempfile, termios, threading, time, unittest

GGTOP = os.path.abspath(sys.argv.pop(1)) if len(sys.argv) > 1 else "ggtop"
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE + "/../tools")
import demo


class Pages(unittest.TestCase):
    """What each page says about a made-up computer."""

    @classmethod
    def setUpClass(cls):
        cls.dir = tempfile.mkdtemp()
        cls.demo = demo.Demo(cls.dir)
        cls.demo.step(1)
        cls.pid = str(next(p["pid"] for p in cls.demo.procs if "invoices" in p["cmd"]))
        cls.on = True

        def move():
            last = time.monotonic()
            while cls.on:
                time.sleep(.05)
                now = time.monotonic()
                cls.demo.step(now - last)
                last = now
        cls.mover = threading.Thread(target=move)
        cls.mover.start()

    @classmethod
    def tearDownClass(cls):
        cls.on = False
        cls.mover.join()
        shutil.rmtree(cls.dir)

    def page(self, keys="", *more, size="120x40"):
        r = subprocess.run([GGTOP, "--proc", self.dir + "/proc", "--sys", self.dir + "/sys", *more, "--snapshot", "-",
                            "--size", size, "--keys", keys], capture_output=True, text=True, timeout=60)
        self.assertEqual((r.returncode, r.stderr), (0, ""))
        for l in r.stdout.splitlines():
            self.assertLessEqual(len(l), int(size.split("x")[0]))
        return r.stdout

    def has(self, page, *what):
        for w in what:
            self.assertRegex(page, w)

    def test_now(self):
        p = self.page("~~~~")
        self.has(p, r"atlas · up 41 days, 7 h", r"invoices\.py keeps 1\.\d of 8 cores busy", r"\d\d°C · 8 cores", r"of 32\.0 GB",
                 r"postgres +14 ", r"read [\d.]+ MB/s", r"ggtop itself")

    def test_a_finding_leads_to_its_cause(self):
        self.has(self.page("~~~_>"), r"now › invoices\.py " + self.pid, r"python3 /srv/jobs/invoices.py --month 12")

    def test_numbers_stay_when_a_page_opens(self):
        self.assertNotRegex(self.page("~~~1"), r"\n 0% busy| 0 switches a second")
        self.assertRegex(self.page("~~~1"), r"postgres +14 +[\d.]+%")

    def test_every_page_down(self):
        self.has(self.page("1~~"), r"now › processor", r"AMD EPYC", r"Program +Processes")
        self.has(self.page("2~"), r"13\.\d GB of 32\.0 GB in use", r"Cache +16\.0 GB")
        self.assertLess(*[self.page("2~").index(n) for n in ("search.jar", "postgres ")])
        self.has(self.page("3~~~"), r"nvme0n1 .*% busy", r"restic +\d+ .*MB/s")
        self.assertNotIn("nvme0n1p1", self.page("3~"))
        self.has(self.page("4~"), r"nginx +tcp +listens +0\.0\.0\.0:443", r"127\.0\.0\.1:5432")
        self.has(self.page("~", "nginx"), r"now › nginx", r"in 8 processes")

    def test_graphics_and_sensors(self):
        p = self.page("5~~~~~~")
        self.has(p, r"Radeon PRO W7800 +\d+% busy", r"memory 19\.4 GB of 32\.0 GB \(61%\)", r"of 260 W", r"fan \d+ rpm")
        self.has(self.page("5" + "~" * 28), r"ollama +\d+ +[\d.]+% +19\.1 GB")
        self.has(self.page("6~"), r"Samsung PM9A3 +━+ +49°C", r"Front fan .*1180 rpm", r"nearest to its limit")

    def test_panels_by_name(self):
        p = self.page("~~", "gpu", size="60x9")
        self.has(p, r"^╭─ Radeon PRO W7800 \d+%", r"busy +memory 61%")
        self.assertNotIn("ggtop", p)
        p = self.page("~~", "sensors", "net", "cores", "space", "waiting")
        self.has(p, r"Sensors", r"Network", r"Cores", r"GHz", r"Waiting for")
        self.assertNotIn("Program ", p)
        self.assertLess(p.index("Sensors"), p.index("Network"))
        # A word that is a panel wins, unless it is asked for as a program.
        self.has(self.page("~", "-p", "nginx"), r"now › nginx")
        for size in ("12x3", "30x5", "36x60", "200x5", "300x90"):
            for panels in (["gpu"], ["cpu", "gpu", "disk", "cores"], [n for n in "summary cpu memory gpu disk network cores sensors space waiting programs".split()]):
                self.page("~", *panels, size=size)

    def test_panels_by_hand(self):
        p = self.page("~e_ ")
        self.has(p, r"\[ \] cpu", r"\[x\] memory")
        self.assertNotIn("Processor", self.page("~e_ <~"))
        self.has(self.page("~e_}<~"), r"Memory [^\n]*Processor")
        # Chosen with the arrows, then removed.
        p = self.page("~__x~")
        self.has(p, r"Removed \w+\. e brings it back")
        self.has(self.page("~eeq"), r"Processor")

    def test_process(self):
        self.has(self.page("~~", self.pid), r"started 24 minutes ago", r"invoices\.service", r"init 1 › invoices\.py", r"csv-reader", r"11 open, at most 65536")
        self.has(self.page("\t~", self.pid), r"deleted +/tmp/invoices-7f3a", r"file +/srv/jobs/2026-12/orders\.csv")
        self.has(self.page("\t\t\t~", self.pid), r"its own data +1\.0 GB")
        limits = self.page("\t\t\t\t~", self.pid)
        self.has(limits, r"\$DATABASE_PASSWORD +is set")
        self.assertNotIn("never-shown", limits)
        self.has(self.page("~_>~~", self.pid), r"› thread " + self.pid, r"none, it is computing", r"Was pushed out +\d+ times a second")

    def test_find_order_group(self):
        p = self.page("~/redis")
        self.has(p, r"redis-server", r"Find: redis_")
        self.assertNotIn("nginx", p)
        self.has(self.page("1g~"), r"Command", r"postgres: shop orders")

    def test_small_and_large(self):
        for size in ("46x12", "60x15", "80x24", "79x23", "300x100", "20x5", "1x1"):
            for keys in ("~", "1~", "2~", "3~", "4~", "?", "1g~"):
                self.page(keys, size=size)
            self.page("~", self.pid, size=size)
        self.has(self.page("~", size="80x24"), r"Processor", r"Memory", r"Program ")

    def test_a_process_that_ends(self):
        with tempfile.TemporaryDirectory() as d:
            m = demo.Demo(d)
            m.step(1)
            run = subprocess.Popen([GGTOP, "--proc", d + "/proc", "--sys", d + "/sys", self.pid, "--snapshot", "-", "--keys", "~~~~~~~~"],
                                   stdout=subprocess.PIPE, text=True)
            time.sleep(.7)
            shutil.rmtree(f"{d}/proc/{self.pid}")
            self.has(run.communicate(timeout=30)[0], r"This process has ended")


class Glass:
    """As much of a terminal as ggtop uses. Anything else it sends is an error."""

    def __init__(self, rows, cols):
        self.rows, self.cols, self.x, self.y, self.rest = rows, cols, 0, 0, ""
        self.cells = [[" "] * cols for _ in range(rows)]

    def feed(self, s):
        s = self.rest + s
        self.rest = ""
        while s:
            if s[0] != "\x1b":
                assert s[0].isprintable(), repr(s[:20])
                if self.y < self.rows and self.x < self.cols:
                    self.cells[self.y][self.x] = s[0]
                self.x += 1
                s = s[1:]
                continue
            m = re.match(r"\x1b\[(\??)([\d;]*)([A-Za-z])", s)
            if not m:
                assert len(s) < 24 and re.match(r"\x1b(\[[\d;?]*)?$", s), repr(s[:30])
                self.rest = s
                return
            _, n, what = m.groups()
            if what == "H":
                self.y, self.x = (int(v) - 1 for v in n.split(";"))
            elif what == "J":
                self.cells = [[" "] * self.cols for _ in range(self.rows)]
            else:
                assert what in "mhl", m.group()
            s = s[m.end():]

    def text(self):
        return "\n".join("".join(r).rstrip() for r in self.cells)


class Real(unittest.TestCase):
    """In a terminal, on the computer the test runs on."""

    def start(self, *args, env=None, size=(30, 100)):
        pid, fd = pty.fork()
        if pid == 0:
            os.environ.update({"TERM": "xterm-256color", "LANG": "C.UTF-8", **(env or {})})
            os.environ.pop("LC_ALL", None)
            os.execv(GGTOP, [GGTOP, *args])
        self.glass, self.half = Glass(*size), codecs.getincrementaldecoder("utf-8")()
        self.size(fd, size)
        self.addCleanup(self.stop, pid, fd)
        return pid, fd

    def stop(self, pid, fd):
        try:
            os.kill(pid, 9)
            os.waitpid(pid, 0)
        except (ProcessLookupError, ChildProcessError):
            pass
        os.close(fd)

    def size(self, fd, size):
        fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", *size, 0, 0))

    def read(self, fd, until, longest=10):
        out, end = b"", time.monotonic() + longest
        while time.monotonic() < end:
            if select.select([fd], [], [], .1)[0]:
                try:
                    out += os.read(fd, 65536)
                except OSError:
                    break
            if re.search(until, out):
                return out
        self.fail(f"{until!r} did not come. It said: {out[-600:]!r}")

    def shows(self, fd, what, longest=10):
        end = time.monotonic() + longest
        while time.monotonic() < end:
            if re.search(what, self.glass.text()):
                return self.glass.text()
            if select.select([fd], [], [], .1)[0]:
                self.glass.feed(self.half.decode(os.read(fd, 65536)))
        self.fail(f"{what!r} did not appear:\n{self.glass.text()}")

    def ended(self, pid, longest=5):
        end = time.monotonic() + longest
        while time.monotonic() < end:
            p, status = os.waitpid(pid, os.WNOHANG)
            if p:
                return os.waitstatus_to_exitcode(status)
            time.sleep(.02)
        self.fail("it did not end")

    LEFT = rb"\x1b\[\?1000l\x1b\[\?25h\x1b\[\?1049l"

    def test_keys_mouse_and_leaving(self):
        pid, fd = self.start()
        self.shows(fd, r"q quit")
        os.write(fd, b"1")
        self.shows(fd, r"switches a second")
        os.write(fd, b"\x1b")
        self.shows(fd, r"─ Memory")
        os.write(fd, b"\x1b[<0;70;8M")
        self.shows(fd, r"can be had at once")
        os.write(fd, b"\x1b[<0;9;1M")
        self.shows(fd, r"─ Memory")
        self.glass = Glass(20, 70)
        self.size(fd, (20, 70))
        self.shows(fd, r"─ Memory[^\n]*\n(.*\n)+.*q quit")
        os.write(fd, b"q")
        self.read(fd, self.LEFT)
        self.assertEqual(self.ended(pid), 0)

    def test_signals_leave_a_clean_terminal(self):
        for s in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
            pid, fd = self.start()
            self.read(fd, rb"quit")
            was = termios.tcgetattr(fd)[3]
            self.assertFalse(was & termios.ECHO)
            os.kill(pid, s)
            self.read(fd, self.LEFT)
            self.assertEqual(self.ended(pid), 0)
            self.assertTrue(termios.tcgetattr(fd)[3] & termios.ECHO)

    def test_stop_and_go_on(self):
        pid, fd = self.start()
        self.read(fd, rb"quit")
        os.write(fd, b"\x1a")
        self.read(fd, self.LEFT)
        self.assertTrue(os.WIFSTOPPED(os.waitpid(pid, os.WUNTRACED)[1]))
        os.kill(pid, signal.SIGCONT)
        self.read(fd, rb"\x1b\[\?1049h[\s\S]*quit")

    def test_ends_with_its_terminal(self):
        pid, fd = self.start()
        self.read(fd, rb"quit")
        s = os.dup(fd)
        os.close(fd)
        os.close(s)
        self.ended(pid)
        self.doCleanups = lambda: None

    def test_end_a_process(self):
        sleep = subprocess.Popen(["sleep", "300"])
        self.addCleanup(sleep.kill)
        pid, fd = self.start(str(sleep.pid))
        self.shows(fd, r"Threads")
        os.write(fd, b"k")
        self.shows(fd, rf"End sleep \({sleep.pid}\)\? +y yes")
        os.write(fd, b"n")
        self.shows(fd, r"Nothing was changed")
        self.assertIsNone(sleep.poll())
        os.write(fd, b"k")
        self.shows(fd, r"y yes")
        os.write(fd, b"y")
        self.assertEqual(sleep.wait(5), -signal.SIGTERM)
        self.shows(fd, r"was asked to end|has ended")

    def test_names_cannot_draw(self):
        with tempfile.TemporaryDirectory() as d:
            evil = d + "/\x1b]0;owned\x07\x1b[31mx"
            # Not sleep: on some systems all of coreutils is one program that looks at its name.
            shutil.copy(shutil.which("bash"), evil)
            p = subprocess.Popen([evil, "-c", "read x"], stdin=subprocess.PIPE)
            self.addCleanup(p.stdin.close)
            self.addCleanup(p.wait)
            self.addCleanup(p.kill)
            _, fd = self.start(str(p.pid))
            # The glass refuses every sequence that is not ggtop's own.
            self.assertIn("?]0;owned??[31mx", self.shows(fd, r"Threads"))

    def test_an_ended_process_cannot_draw(self):
        pid = os.fork()
        if pid == 0:
            with open("/proc/self/comm", "w") as f:
                f.write("\x1b]0;z\x07\x1b[31m")
            os._exit(0)
        self.addCleanup(os.waitpid, pid, 0)
        while ") Z " not in pathlib.Path(f"/proc/{pid}/stat").read_text():
            time.sleep(.01)
        _, fd = self.start(str(pid))
        page = self.shows(fd, r"Threads")
        self.assertIn("?]0;z??[31m", page)
        self.assertIn("ended, not collected", page)

    def test_colours(self):
        _, fd = self.start(env={"GGTOP_COLOURS": "grandt", "COLORTERM": "truecolor"})
        self.assertIn(b"48;2;15;17;21", self.read(fd, rb"quit"))
        _, fd = self.start(env={"NO_COLOR": "1"})
        self.assertNotRegex(self.read(fd, rb"quit"), rb"\x1b\[[0-9;]*;3[1-7]")
        _, fd = self.start(env={"LANG": "C"})
        self.assertTrue(self.read(fd, rb"quit").isascii())


class Commands(unittest.TestCase):
    def run_it(self, *a, **env):
        return subprocess.run([GGTOP, *a], capture_output=True, text=True, timeout=30, env={**os.environ, **env})

    def test_once(self):
        r = self.run_it("--once")
        self.assertEqual(r.returncode, 0)
        self.assertRegex(r.stdout, r"Processor +\d+% of \d+ cores")
        # Somebody who stops reading, such as `head`, is no fault.
        gone, end = os.pipe()
        os.close(gone)
        r = subprocess.run([GGTOP, "--once"], stdout=end, stderr=subprocess.PIPE, text=True)
        os.close(end)
        self.assertEqual((r.returncode, r.stderr), (0, ""))

    def test_mistakes(self):
        for a, says in ((["--nonsense"], "does not know"), (["--proc"], "needs a value"), (["--proc", "/nowhere"], "Linux only"),
                        (["--colours", "pink"], "terminal, grandt or none"), (["no-such-program-xyz"], "Nothing called"), ([], "not a terminal")):
            r = self.run_it(*a)
            self.assertEqual(r.returncode, 1, a)
            self.assertIn(says, r.stderr)
        self.assertRegex(self.run_it("--version").stdout, r"^ggtop \d+\.\d+\.\d+\n$")

    def test_nvidia(self):
        """Through a made-up nvidia-smi: what it says, and that it ends with ggtop."""
        with tempfile.TemporaryDirectory() as d:
            demo.put(d + "/sys/class/drm/card0/device/vendor", "0x10de\n")
            tool = d + "/nvidia-smi"
            pathlib.Path(tool).write_text("""#!/bin/sh
echo $$ >> "$(dirname "$0")/pids"
case "$*" in
*power.draw*) echo "0, 151.20, 1050, 5005"; exit ;;
*query*) echo "0, NVIDIA GeForce GTX 9999, 11264, 77, 250.00, 3, 16, 0x0000000000000020, 91" ;;
dmon*) printf '# gpu     sm    mem    enc    dec     fb\\n# Idx      %%      %%      %%      %%     MB\\n    0     97     26      0      0   5632\\n' ;;
pmon*) printf '# gpu         pid   type     sm     fb    command\\n# Idx           #    C/G      %%     MB    name\\n    0       %s     C     88   5000    me\\n' "$PPID" ;;
esac
exec sleep 60
""")
            os.chmod(tool, 0o755)
            r = self.run_it("--sys", d + "/sys", "--snapshot", "-", "--keys", "~~5~~~~", PATH=d + ":" + os.environ["PATH"])
            for w in (r"GTX 9999 +97% busy", r"5\.5 GB of 11\.0 GB \(50%\)", r"91°C +fan 77% +151 of 250 W", r"1050 MHz", r"slowed down to stay cool", r"ggtop +\d+ +computing +88% +4\.9 GB"):
                self.assertRegex(r.stdout, w)
            pids = pathlib.Path(d + "/pids").read_text().split()
            self.assertGreaterEqual(len(pids), 3)
            for p in pids:
                self.assertFalse(os.path.exists("/proc/" + p), "it left a helper behind")
            r = self.run_it("--sys", d + "/sys", "--snapshot", "-", "--keys", "~~", "gpu", PATH="/nowhere")
            self.assertIn("nvidia-smi, is not installed", r.stdout)

    def test_layouts(self):
        with tempfile.TemporaryDirectory() as home:
            env = dict(HOME=home, SHELL="/bin/bash", GGTOP_COLOURS="", GGTOP_PANELS="")
            rc = pathlib.Path(home + "/.bashrc")
            rc.write_text("mine\n")
            r = self.run_it("disk", "cores", "--geometry", "60x14+1800+0", "--save-as", "corner", **env)
            self.assertIn("corner=disk,cores@60x14+1800+0", r.stdout)
            self.assertEqual(rc.read_text(), "mine\n")
            for a in (["disk", "cores", "--geometry", "60x14+1800+0", "--save-as", "corner"], ["memory", "--save-as", "two"], ["cpu", "--save"]):
                self.assertEqual(self.run_it(*a, "--execute", **env).returncode, 0)
            self.assertRegex(self.run_it("--layouts", **env).stdout, r"corner +disk cores +60x14\+1800\+0\ntwo +memory\n")
            p = self.run_it("corner", "--snapshot", "-", "--keys", "~", **env).stdout
            self.assertRegex(p, r"ggtop +corner[\s\S]*Disk[\s\S]*Cores")
            p = self.run_it("--snapshot", "-", "--keys", "~", **env).stdout
            self.assertTrue("Processor" in p and "Memory" not in p, p)
            # From inside, by name.
            self.run_it("memory", "--snapshot", "-", "--keys", "~sthree>", **env)
            self.assertIn("three=memory", rc.read_text())
            self.assertEqual(self.run_it("--forget", "two", "--execute", **env).returncode, 0)
            self.assertNotIn("two=", rc.read_text())
            self.assertTrue(rc.read_text().startswith("mine\n"))
            for bad in (["cpu", "--save-as", "gpu"], ["cpu", "--save-as", "a'; rm -rf ~"], ["--forget", "nobody"], ["cpu", "nonsense"]):
                before = rc.read_text()
                self.assertEqual(self.run_it(*bad, "--execute", **env).returncode, 1, bad)
                self.assertEqual(rc.read_text(), before)
            r = subprocess.run(["bash", "-c", f"cd {home}; tail -n +2 .bashrc > x; . ./x; echo \"$GGTOP_LAYOUTS\""], capture_output=True, text=True)
            self.assertEqual((r.stderr, r.stdout), ("", "corner=disk,cores@60x14+1800+0 three=memory\n"))

    def test_save(self):
        with tempfile.TemporaryDirectory() as home:
            real = home + "/dots"
            pathlib.Path(real).write_text("alias ll='ls -l'\n")
            os.chmod(real, 0o600)
            os.symlink(real, home + "/.bashrc")
            env = dict(HOME=home, SHELL="/bin/bash")
            self.assertIn("Would write", self.run_it("--save", "--colours", "grandt", **env).stdout)
            self.assertEqual(pathlib.Path(real).read_text(), "alias ll='ls -l'\n")
            for c in ("grandt", "none"):
                self.assertEqual(self.run_it("--save", "--colours", c, "--execute", **env).returncode, 0)
                t = pathlib.Path(real).read_text()
                self.assertTrue(t.startswith("alias ll='ls -l'\n") and t.count("GGTOP_COLOURS") == 1 and f"='{c}'\n" in t, t)
            self.assertTrue(os.path.islink(home + "/.bashrc") and os.stat(real).st_mode & 0o777 == 0o600)
            r = subprocess.run(["bash", "-c", f". {home}/.bashrc; echo $GGTOP_COLOURS"], capture_output=True, text=True)
            self.assertEqual(r.stdout, "none\n")


if __name__ == "__main__":
    unittest.main(verbosity=1)
