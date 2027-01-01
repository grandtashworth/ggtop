#!/usr/bin/env python3
"""What the setuid bit may do and what not: run as root with the path of a ggtop.

Everything happens in a folder of its own, as the user `nobody`."""
import os, pathlib, pty, re, select, shutil, subprocess, sys, tempfile, time

if os.getuid() != 0:
    sys.exit("This needs root, best in a container.")
NOBODY = 65534
d = tempfile.mkdtemp(dir="/var/tmp")
os.chmod(d, 0o755)
ggtop = d + "/ggtop"
shutil.copy(sys.argv[1], ggtop)
os.chown(ggtop, 0, 0)
os.chmod(ggtop, 0o4755)
home = d + "/home"
os.mkdir(home)
os.chown(home, NOBODY, NOBODY)
bad = []


def check(what, good, more=""):
    print("ok  " if good else "BAD ", what, "" if good else more)
    if not good:
        bad.append(what)


def become():
    os.setgroups([])
    os.setresgid(NOBODY, NOBODY, NOBODY)
    os.setresuid(NOBODY, NOBODY, NOBODY)


def run(*a, **env):
    return subprocess.run([ggtop, *a], capture_output=True, text=True, preexec_fn=become, cwd="/",
                          env={"PATH": "/usr/bin:/bin", "HOME": home, "SHELL": "/bin/bash", "LANG": "C.UTF-8", **env})


secret = d + "/secret"
pathlib.Path(secret).write_text("GGTOP_LAYOUTS='x=cpu'\ntop secret\n")
os.chmod(secret, 0o600)
target = subprocess.Popen(["sleep", "300"], stdin=open(secret))

# It sees.
p = run(str(target.pid), "--snapshot", "-", "--keys", "\t~").stdout
check("an ordinary user sees the files of a process of root", secret in p, p)
p = run(str(target.pid), "--snapshot", "-", "--keys", "~").stdout
check("and everything else about it", "only root" not in p.lower() and "Only root" not in p, p)

web = subprocess.Popen([sys.executable, "-c", "import socket,time; s=socket.create_server(('127.0.0.1', 47111)); time.sleep(300)"])
time.sleep(1)
p = run("--snapshot", "-", "--size", "120x200", "--keys", "4~~")
check("and who listens on the network", re.search(r"python\S* .*47111", p.stdout) and "not visible" not in p.stdout, p.stdout + p.stderr)
web.kill()

# It cannot be used for more.
p = run("--proc", "/proc", str(target.pid), "--snapshot", "-", "--keys", "\t~").stdout
check("with files of the person's choice it has no rights", secret not in p and "Only root" in p, p)
r = run("--snapshot", "/etc/ggtop-was-here", "--keys", "~")
check("it writes nothing where the person may not", r.returncode != 0 and not os.path.exists("/etc/ggtop-was-here"), r.stderr)
os.symlink(secret, home + "/.bashrc")
r = run("cpu", "--save", "--execute")
check("it does not read a secret through a dotfile", r.returncode != 0 and "denied" in r.stderr and "secret\n" in open(secret).read(), r.stdout + r.stderr)
check("nor its layouts", "None yet" in run("--layouts").stdout)
os.unlink(home + "/.bashrc")

# What it starts has no rights.
tool = d + "/bin"
os.mkdir(tool)
pathlib.Path(tool + "/nvidia-smi").write_text(f"#!/bin/sh\ngrep -E '^(Uid|Cap(Inh|Prm|Eff|Amb))' /proc/self/status > {home}/child\nsleep 20\n")
os.chmod(tool + "/nvidia-smi", 0o755)

# In a terminal: its rights between two looks, what it starts, and ending others.
pid, fd = pty.fork()
if pid == 0:
    become()
    os.environ.update(PATH=f"{tool}:/usr/bin:/bin", HOME=home, TERM="xterm")
    os.execv(ggtop, [ggtop, str(target.pid)])


def read(seconds):
    out, end = b"", time.monotonic() + seconds
    while time.monotonic() < end:
        if select.select([fd], [], [], .1)[0]:
            try:
                out += os.read(fd, 65536)
            except OSError:  # it has ended
                break
    return out


read(2)
status = open(f"/proc/{pid}/status").read()
field = lambda n: re.search(rf"^{n}:\s*(.*)$", status, re.M).group(1).split()
check("it is the person again, for good", set(field("Uid")) == {str(NOBODY)}, field("Uid"))
check("its rights are off between two looks", int(field("CapEff")[0], 16) == 0, field("CapEff"))
allowed = 1 << 2 | 1 << 19 | 1 << 21
check("and it can only ever look", int(field("CapPrm")[0], 16) & ~allowed == 0, field("CapPrm"))
os.write(fd, b"k")
read(.5)
os.write(fd, b"y")
read(1)
check("it cannot end a process of root", target.poll() is None)
os.write(fd, b"q")
read(.5)
os.waitpid(pid, 0)
if os.path.exists("/sys/class/drm/card0"):
    run("gpu", "--snapshot", "-", "--keys", "~~", PATH=f"{tool}:/usr/bin:/bin")
if os.path.exists(home + "/child"):
    t = open(home + "/child").read()
    check("what it starts is the person, without any right", "\t0\t" not in t and all(int(l.split()[1], 16) == 0 for l in t.splitlines() if l.startswith("Cap")), t)
else:
    print("     there is no NVIDIA card here: what it starts was not tested")
target.kill()
shutil.rmtree(d)
sys.exit(f"{len(bad)} went wrong" if bad else 0)
