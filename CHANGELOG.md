# Changes

What is new in each version. [Keep a Changelog](https://keepachangelog.com), [SemVer](https://semver.org).

## [0.2.2] - 2027-01-01

- **An apt repository** for Debian and Ubuntu: new versions arrive with `apt upgrade`. [How to add it](https://github.com/grandtashworth/ggtop#install).
- `ggtop --once | head` no longer ends with a complaint.

## [0.2.1] - 2027-01-01

- The network page says "Linux itself" where no process is behind a port, such as that of the NFS server, instead of "not visible".

## [0.2.0] - 2027-01-01

More to see, arranged the way you want it, and no sudo.

- **Graphics cards**: load, memory, temperature, fan, power, clocks, why it slows down, and the programs that use it. NVIDIA through its own `nvidia-smi`, AMD and Intel directly. What NVIDIA's tool costs counts as ggtop's own.
- **Sensors**: temperatures and how near they are to their limit, fans, batteries, the processor's power.
- **Panels**: `e` adds, removes and moves them, `x` removes the chosen one. New ones: graphics card, cores, sensors, disk space, and what programs wait for.
- **Panels on the command line**: `ggtop gpu`, `ggtop cpu gpu network`. A small window or terminal shows only those.
- **Layouts**: `s` keeps panels, colours and a window's place, with a name if you like: `ggtop NAME`. Also `--save-as`, `--layouts`, `--forget` and `--geometry`.
- **No sudo**: the `.deb` installs ggtop with the setuid bit. It gives up root at once and keeps only the right to look. Every user of the computer can then see inside every process. [How it works and how to switch it off](https://github.com/grandtashworth/ggtop#without-sudo).
- Also new: speed of the processor, Wi-Fi signal, data the network lost, open files. And it says when a graphics card or the processor is too hot, a RAID set misses a disk, or the Wi-Fi is very weak.
- Changed: what was saved counts at once, not only in new terminals. A program that is called like a panel is opened with `-p`.

## [0.1.0] - 2026-12-31

The first version.

- **Now**: processor, memory, disk and network on one page, with what stands out in plain words above it, and the programs that use most below. The processes of one program count together.
- **The way down**: from there to the processor, memory, disks or network, to a program, to one of its processes, and to a single thread. With Enter or a click.
- **A process from the inside**: threads, open files, connections, memory by what it is for, limits. Names of environment variables, never their values.
- **A thread**: what it waits for, in words, and what it asked the kernel for.
- **A budget**: ggtop measures its own processor time, shows it, and looks less often when looking gets dear.
- **Colours of your terminal**, whatever they are. Grandt Gruppe's or none if you prefer, kept in your shell's dotfile when you ask for it.
- **A window**, with `--window`. It talks to the X server itself and needs no toolkit.
- `--once` for a summary as text, `--proc` and `--sys` to look at a host from inside a container.
