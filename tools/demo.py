#!/usr/bin/env python3
"""A made-up computer: a /proc and /sys that move, for tests and for pictures.

    tools/demo.py DIR            keeps it moving until stopped
    tools/demo.py DIR --still    writes it once

    ggtop --proc DIR/proc --sys DIR/sys

Nothing in it is about a real machine.
"""
import math, os, random, sys, time

CORES, TICKS, PAGE, BOOT = 8, 100, 4096, 41 * 86400 + 7 * 3600
GB, MB = 1 << 30, 1 << 20

# name, command, processes, cores used, memory of each, how much it swings, unit, threads
PROGRAMS = [
    ("systemd", "/sbin/init", 1, .001, 13 * MB, 0, "init.scope", 1),
    ("postgres", "postgres: shop orders 10.0.4.12(51544) SELECT", 14, .055, 190 * MB, .7, "postgresql.service", 1),
    ("node", "node /srv/shop/server.js", 4, .19, 410 * MB, .6, "shop.service", 11),
    ("python3", "python3 /srv/jobs/invoices.py --month 12", 1, 1.25, 1300 * MB, .0, "invoices.service", 3),
    ("nginx", "nginx: worker process", 8, .02, 28 * MB, .8, "nginx.service", 1),
    ("redis-server", "/usr/bin/redis-server 127.0.0.1:6379", 1, .06, 620 * MB, .5, "redis.service", 5),
    ("prometheus", "/usr/bin/prometheus --storage.tsdb.retention=30d", 1, .035, 540 * MB, .5, "prometheus.service", 14),
    ("java", "java -Xmx4g -jar /opt/search/search.jar", 1, .22, 3900 * MB, .5, "search.service", 64),
    ("restic", "restic backup /srv", 1, .33, 260 * MB, .3, "backup.service", 12),
    ("ollama", "/usr/bin/ollama runner --model mistral", 1, .12, 1700 * MB, .4, "ollama.service", 9),
    ("sshd", "sshd: maria [priv]", 3, .001, 9 * MB, 0, "ssh.service", 1),
    ("bash", "-bash", 2, 0, 5 * MB, 0, "session-7.scope", 1),
    ("systemd-journal", "/usr/lib/systemd/systemd-journald", 1, .008, 84 * MB, .5, "systemd-journald.service", 1),
    ("cron", "/usr/sbin/cron -f", 1, 0, 3 * MB, 0, "cron.service", 1),
    ("chronyd", "/usr/sbin/chronyd -F 1", 1, 0, 4 * MB, 0, "chrony.service", 1),
]
KERNEL = ["kthreadd", "rcu_preempt", "ksoftirqd/0", "kswapd0", "kworker/0:1-events", "kworker/3:2-mm_percpu_wq",
          "jbd2/nvme0n1p2-8", "irq/128-nvme0q1"]


def put(path, text):
    """In place, so that whoever has it open sees the new text."""
    os.makedirs(os.path.dirname(path), exist_ok=True)
    fd = os.open(path, os.O_WRONLY | os.O_CREAT, 0o644)
    b = text.encode()
    os.pwrite(fd, b, 0)
    os.ftruncate(fd, len(b))
    os.close(fd)


def link(path, to):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    if not os.path.islink(path):
        os.symlink(to, path)


class Demo:
    def __init__(self, root):
        self.p, self.s = root + "/proc", root + "/sys"
        self.t, self.r = 0.0, random.Random(7)
        self.cpu = [[0.0] * 8 for _ in range(CORES)]
        self.disk = [0.0] * 7
        self.net, self.ctxt, self.made = [9.1e11, 3.4e12], 5.2e10, 8_412_377
        self.procs = []
        pid = 1
        for name, cmd, n, cores, mem, swing, unit, threads in PROGRAMS:
            for i in range(n):
                self.procs.append(dict(pid=pid, name=name, cmd=cmd, cores=cores * self.r.uniform(.4, 1.6) if n > 1 else cores,
                                       mem=int(mem * self.r.uniform(.6, 1.2)) if n > 1 else mem, swing=swing, unit=unit,
                                       threads=threads, used=0.0, phase=self.r.uniform(0, 6.28), kernel=False,
                                       parent=1 if pid > 1 else 0))
                pid = 2 if pid == 1 else pid + self.r.randint(3, 90)
                if pid == 2:
                    for k in KERNEL:
                        self.procs.append(dict(pid=pid, name=k, cmd="", cores=0, mem=0, swing=0, unit="", threads=1,
                                               used=0.0, phase=0, kernel=True, parent=0 if pid == 2 else 2))
                        pid += self.r.randint(5, 40)
                    pid += 600
        for p in self.procs:
            self.once(p)
        put(self.p + "/sys/kernel/hostname", "atlas\n")
        put(self.p + "/sys/kernel/osrelease", "6.12.48\n")
        put(self.p + "/cpuinfo", "model name\t: AMD EPYC 7543P 32-Core Processor\n")
        put(self.p + "/mounts", "")
        put(self.s + "/class/hwmon/hwmon0/name", "k10temp\n")
        for d in ("nvme0n1", "sda"):
            os.makedirs(f"{self.s}/block/{d}", exist_ok=True)
        g = self.s + "/class/drm/card0/device"
        for f, v in (("vendor", "0x1002"), ("device", "0x744c"), ("product_name", "Radeon PRO W7800"), ("uevent", "PCI_SLOT_NAME=0000:03:00.0"),
                     ("mem_info_vram_total", 32 * GB), ("hwmon/hwmon3/power1_cap", 260_000_000), ("power/runtime_status", "active")):
            put(f"{g}/{f}", f"{v}\n")
        for n, (chip, more) in enumerate((("nvme", {"temp1_input": 48850, "temp1_crit": 84850, "device/model": "Samsung PM9A3"}),
                                          ("nct6775", {"fan1_input": 1180, "fan1_label": "Front fan", "fan2_input": 1420, "fan2_label": "Rear fan"}))):
            for f, v in dict(name=chip, **more).items():
                put(f"{self.s}/class/hwmon/hwmon{n + 1}/{f}", f"{v}\n")
        for i in range(CORES):
            put(f"{self.s}/devices/system/cpu/cpu{i}/cpufreq/scaling_cur_freq", f"{2_800_000 + i * 90_000}\n")
        self.links()

    def once(self, p):
        d = f"{self.p}/{p['pid']}"
        put(d + "/cmdline", p["cmd"].replace(" ", "\0") + "\0" if p["cmd"] and ": " not in p["cmd"] else p["cmd"])
        put(d + "/cgroup", f"0::/system.slice/{p['unit']}\n")
        put(d + "/wchan", "" if p["cores"] >= 1 else "do_epoll_wait")
        put(d + "/oom_score", "667\n")
        put(d + "/limits", "Limit                     Soft Limit           Hard Limit           Units     \n"
            "Max processes             127418               127418               processes \n"
            "Max open files            65536                65536                files     \n")
        put(d + "/environ", "PATH=/usr/bin\0DATABASE_PASSWORD=never-shown\0LANG=en_GB.UTF-8\0")
        if p["kernel"]:
            return
        exe = p["cmd"].split()[0].rstrip(":")
        link(d + "/exe", exe if exe.startswith("/") else "/usr/bin/" + p["name"])
        link(d + "/cwd", "/srv" if "/srv" in p["cmd"] else "/")
        link(d + "/fd/0", "/dev/null")
        link(d + "/fd/1", f"/var/log/{p['name']}.log")
        link(d + "/fd/2", f"/var/log/{p['name']}.log")
        link(d + "/fd/3", "anon_inode:[eventpoll]")
        link(d + "/fd/4", f"socket:[{p['pid'] * 10}]")
        link(d + "/fd/5", f"socket:[{p['pid'] * 10 + 1}]")
        if p["name"] == "ollama":
            link(d + "/fd/6", "/dev/dri/renderD128")
            p["engine"] = 0
        if "invoices" in p["cmd"]:
            for i, f in enumerate(["/srv/jobs/invoices.py", "/srv/jobs/2026-12/orders.csv", "/srv/jobs/2026-12/invoices.pdf.part",
                                   "/usr/share/fonts/truetype/ibm-plex/IBMPlexSans-Regular.ttf", "/tmp/invoices-7f3a (deleted)"]):
                link(f"{d}/fd/{6 + i}", f)
        kb = p["mem"] // 1024
        parts = [("", .82), ("[heap]", .1), ("/usr/lib/x86_64-linux-gnu/libc.so.6", .01), (exe, .05), ("[stack]", .001)]
        put(d + "/smaps", "".join(
            f"7f00-7f01 rw-p 0 00:00 {i}   {n}\nSize: {int(kb * f * 1.4)} kB\nPss: {int(kb * f)} kB\n"
            f"Private_Dirty: {int(kb * f * .95)} kB\nSwap: 0 kB\n" for i, (n, f) in enumerate(parts)))
        put(d + "/smaps_rollup", f"Pss: {int(kb * .96)} kB\n")

    def links(self):
        rows = ["  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode"]
        ip = lambda a, port: "".join(f"{int(x):02X}" for x in reversed(a.split("."))) + f":{port:04X}"
        ports = {"nginx": 443, "postgres": 5432, "node": 3000, "redis-server": 6379, "prometheus": 9090, "java": 9200, "sshd": 22}
        for n, p in enumerate(q for q in self.procs if q["name"] in ports):
            port = ports[p["name"]]
            mine = "0.0.0.0" if port in (443, 22) else "127.0.0.1"
            if port not in [r[1] for r in getattr(self, "seen", [])]:
                self.seen = getattr(self, "seen", []) + [(p["name"], port)]
                rows.append(f"{n}: {ip(mine, port)} {ip('0.0.0.0', 0)} 0A 00000000:00000000 00:00000000 00000000 0 0 {p['pid'] * 10} 1")
            there = f"203.0.113.{self.r.randint(2, 250)}" if mine == "0.0.0.0" else "127.0.0.1"
            here = "198.51.100.7" if mine == "0.0.0.0" else "127.0.0.1"
            rows.append(f"{n}: {ip(here, port)} {ip(there, self.r.randint(32768, 60999))} 01 00000000:00000000 00:00000000 00000000 0 0 {p['pid'] * 10 + 1} 1")
        for where in ["net"] + [f"{p['pid']}/net" for p in self.procs]:
            put(f"{self.p}/{where}/tcp", "\n".join(rows) + "\n")

    def wave(self, phase, *periods):
        return sum(math.sin(self.t * 6.28 / k + phase * (i + 1)) for i, k in enumerate(periods)) / len(periods)

    def step(self, dt):
        self.t += dt
        busy = 0.0
        for p in self.procs:
            c = max(0.0, p["cores"] * (1 + p["swing"] * (self.wave(p["phase"], 11, 4.3) + self.r.uniform(-.4, .4))))
            c = min(c, 1.0) if p["threads"] == 1 else c
            busy += c
            p["used"] += c * dt * TICKS
            self.stat(p, c)
        spare = [self.r.uniform(.6, 1.4) for _ in range(CORES)]
        for i, c in enumerate(self.cpu):
            b = .985 if i == 5 else min(.95, max(0, busy - 1) / (CORES - 1) * spare[i])
            for k, v in ((0, b * .8), (2, b * .17), (6, b * .03), (4, .02), (3, 1 - b - .02)):
                c[k] += v * dt * TICKS
        self.ctxt += 41_000 * dt * (1 + .3 * self.wave(1, 7))
        self.made += 3 * dt
        row = lambda c: " ".join(str(int(v)) for v in c) + " 0 0"
        put(self.p + "/stat", "cpu  " + row([sum(x) for x in zip(*self.cpu)]) + "\n"
            + "".join(f"cpu{i} {row(c)}\n" for i, c in enumerate(self.cpu))
            + f"ctxt {int(self.ctxt)}\nprocesses {int(self.made)}\nprocs_running 3\nprocs_blocked 0\n")
        used = (13.1 + .5 * self.wave(2, 40, 13)) * GB
        k = lambda n: int(n // 1024)
        put(self.p + "/meminfo", f"MemTotal: {k(32 * GB)} kB\nMemFree: {k(2.2 * GB)} kB\nMemAvailable: {k(32 * GB - used)} kB\n"
            f"Buffers: {k(.4 * GB)} kB\nCached: {k(15.2 * GB)} kB\nShmem: {k(.7 * GB)} kB\nAnonPages: {k(used - 1.6 * GB)} kB\n"
            f"SReclaimable: {k(1.1 * GB)} kB\nSUnreclaim: {k(.6 * GB)} kB\nKernelStack: {k(18 * MB)} kB\nPageTables: {k(96 * MB)} kB\n"
            f"Dirty: {k(41 * MB)} kB\nWriteback: 0 kB\nSwapTotal: {k(8 * GB)} kB\nSwapFree: {k(7.6 * GB)} kB\n")
        put(self.p + "/vmstat", "pswpin 1200\npswpout 40100\noom_kill 0\n")
        read = max(0, 58e6 * (1 + .6 * self.wave(3, 9, 3.1)))
        write = max(0, 21e6 * (1 + .9 * self.wave(5, 6, 2.2)))
        for i, v in enumerate([read / 65536, read / 512, read / 65536 * .4, write / 32768, write / 512, write / 32768 * .7, 340 + 120 * self.wave(3, 9)]):
            self.disk[i] += v * dt
        d = [int(v) for v in self.disk]
        put(self.p + "/diskstats", f" 259 0 nvme0n1 {d[0]} 0 {d[1]} {d[2]} {d[3]} 0 {d[4]} {d[5]} 0 {d[6]} {d[6]}\n"
            f" 259 1 nvme0n1p1 {d[0]} 0 {d[1]} {d[2]} {d[3]} 0 {d[4]} {d[5]} 0 {d[6]} {d[6]}\n"
            f" 8 0 sda {d[0] // 90} 0 {d[1] // 90} {d[2] // 9} {d[3] // 90} 0 {d[4] // 90} {d[5] // 9} 0 {d[6] // 30} 0\n")
        self.net[0] += max(0, 2.4e6 * (1 + .7 * self.wave(1, 8, 2.7))) * dt
        self.net[1] += max(0, 11e6 * (1 + .6 * self.wave(4, 10, 3.3))) * dt
        n = [int(v) for v in self.net]
        put(self.p + "/net/dev", "Inter-|   Receive\n face |bytes\n    lo: 5 0 0 0 0 0 0 0 5 0 0 0 0 0 0 0\n"
            f"  eth0: {n[0]} 1 0 0 0 0 0 0 {n[1]} 1 0 0 0 0 0 0\n")
        put(self.p + "/loadavg", f"{busy * 1.05:.2f} 2.91 2.64 4/612 99999\n")
        put(self.p + "/uptime", f"{BOOT + self.t:.2f} 1.00\n")
        gpu, g = max(.02, min(1, .62 + .5 * self.wave(3, 14, 5))), self.s + "/class/drm/card0/device"
        for f, v in (("gpu_busy_percent", gpu * 100), ("mem_info_vram_used", 19.4 * GB), ("hwmon/hwmon3/temp1_input", 52000 + gpu * 19000),
                     ("hwmon/hwmon3/power1_average", (40 + gpu * 190) * 1e6), ("hwmon/hwmon3/freq1_input", (600 + gpu * 1800) * 1e6),
                     ("hwmon/hwmon3/fan1_input", 900 + gpu * 900)):
            put(f"{g}/{f}", f"{int(v)}\n")
        for p in self.procs:
            if p["name"] == "ollama":
                p["engine"] += gpu * .96 * dt * 1e9
                put(f"{self.p}/{p['pid']}/fdinfo/6", f"pos: 0\ndrm-driver: amdgpu\ndrm-client-id: 7\ndrm-engine-gfx: {int(p['engine'])} ns\ndrm-resident-vram: {int(19.1 * GB) >> 10} KiB\n")
        for name, v in (("cpu", 2.1), ("memory", 0), ("io", 4.4)):
            put(f"{self.p}/pressure/{name}", f"some avg10={v:.2f} avg60=0.00 avg300=0.00 total=1\nfull avg10={v / 3:.2f} avg60=0.00 avg300=0.00 total=1\n")
        put(self.s + "/class/hwmon/hwmon0/temp1_input", f"{int(54000 + 4000 * self.wave(2, 30))}\n")

    def stat(self, p, now):
        started = 900 if p["pid"] < 600 else int((BOOT - 86400 * 3 - p["pid"] * 9) * TICKS)
        if "invoices" in p["cmd"]:
            started = int((BOOT - 1460) * TICKS)

        def line(pid, name, used, n, core):
            state = "R" if now > .9 else "S"
            return (f"{pid} ({name[:15]}) {state} {p['parent']} 0 0 0 -1 {0x200000 if p['kernel'] else 0} 0 0 0 0 {int(used * .8)} {int(used * .2)}"
                    f" 0 0 20 0 {n} 0 {started} 0 {p['mem'] // PAGE} 0 0 0 0 0 0 0 0 0 0 0 0 0 17 {core} 0 0 0 0 0\n")
        d = f"{self.p}/{p['pid']}"
        core = 5 if now >= 1 else p["pid"] % CORES
        put(d + "/stat", line(p["pid"], p["name"], p["used"], p["threads"], core))
        put(d + "/status", f"Name:\t{p['name']}\nUid:\t0\t0\t0\t0\nVmHWM:\t{int(p['mem'] * 1.1) // 1024} kB\nVmSwap:\t0 kB\n")
        put(d + "/schedstat", f"{int(p['used'] * 1e7)} {int(p['used'] * 2e5)} 100\n")
        io = p["used"] * (900_000 if p["name"] in ("restic", "postgres", "python3") else 0)
        put(d + "/io", f"read_bytes: {int(io)}\nwrite_bytes: {int(io * .3)}\n")
        names = {"python3": ["python3", "pdf-writer", "csv-reader"]}.get(p["name"], [p["name"]] + [f"worker-{i}" for i in range(1, 64)])
        for i in range(min(p["threads"], 12)):
            tid, share = p["pid"] + i, [.79, .2, .01][i] if p["name"] == "python3" else 1 / p["threads"]
            put(f"{d}/task/{tid}/stat", line(tid, names[i], p["used"] * share, p["threads"], (core + i) % CORES))
            put(f"{d}/task/{tid}/status", f"voluntary_ctxt_switches:\t{int(self.t * 240)}\nnonvoluntary_ctxt_switches:\t{int(self.t * 12)}\n")
            put(f"{d}/task/{tid}/schedstat", f"1 {int(p['used'] * 2e5)} 1\n")
            put(f"{d}/task/{tid}/wchan", "0" if now > .9 else "do_epoll_wait")
            put(f"{d}/task/{tid}/syscall", "running\n" if now > .9 else "232 0x3 0x0\n")


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    d = Demo(sys.argv[1])
    d.step(1)
    last = time.monotonic()
    while "--still" not in sys.argv:
        time.sleep(.1)
        now = time.monotonic()
        d.step(now - last)
        last = now
