<p align="center">
<picture><source media="(prefers-color-scheme: dark)" srcset="docs/header-dark.svg"><img src="docs/header-light.svg" width="100%" alt="ggtop. What is happening now? Press Enter to see why."></picture>
</p>

<p align="center">
<a href="https://github.com/grandtashworth/ggtop/releases/latest/download/ggtop_amd64.deb"><img src="docs/get-deb.svg" height="46" alt="Download for Debian and Ubuntu"></a>
&nbsp;
<a href="https://github.com/grandtashworth/ggtop/releases/latest/download/ggtop-x86_64-linux.tar.gz"><img src="docs/get-tar.svg" height="46" alt="Download for any Linux"></a>
</p>

<p align="center">
<a href="https://github.com/grandtashworth/ggtop/releases/latest"><img src="https://img.shields.io/github/v/release/grandtashworth/ggtop?style=flat-square&label=version&color=1b6fc2" alt="Latest version"></a>
<a href="https://github.com/grandtashworth/ggtop/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/grandtashworth/ggtop/build.yml?branch=main&style=flat-square&label=tests" alt="Test status"></a>
<img src="https://img.shields.io/badge/budget-0.5%25%20of%20a%20core-2fae54?style=flat-square" alt="Budget: 0.5% of a core">
<a href="LICENSE"><img src="https://img.shields.io/badge/free%20software-GPL--3.0-1b6fc2?style=flat-square" alt="Free software, GPL-3.0"></a>
</p>

<p align="center">
<a href="#install">Install</a> &nbsp;&nbsp; <a href="#the-way-down">The way down</a> &nbsp;&nbsp; <a href="#what-it-costs">What it costs</a> &nbsp;&nbsp; <a href="#your-own-layout">Your own layout</a> &nbsp;&nbsp; <a href="#without-sudo">Without sudo</a> &nbsp;&nbsp; <a href="#colours">Colours</a> &nbsp;&nbsp; <a href="CHANGELOG.md">What's new</a> &nbsp;&nbsp; <a href="https://github.com/grandtashworth/ggtop/issues/new/choose">Report a problem</a>
</p>

<p align="center"><img src="docs/demo.webp" width="100%" alt="From the first page to a busy program, its files and memory, and the thread that does the work"></p>

`htop` shows you a list and leaves the thinking to you. ggtop starts with a sentence: **what is happening now**. Press Enter on it and you are one step closer to why. It does that on half a percent of one core, so it can stay open on a server that has better things to do.

## The way down

| | |
|---|---|
| **Now** | Processor, memory, graphics card, disk and network, or the panels you choose. What stands out, in plain words. The programs that use most, with all processes of one program counted together. |
| **Processor, memory, disk, network** | Every core. What memory is used for. Which disk is busy and who reads from it. Who listens on which port. |
| **Graphics card** | Load, memory, temperature, fan, power, clocks, whether it slows itself down and why, and which programs use it. NVIDIA (through its own `nvidia-smi`), AMD and Intel. |
| **Sensors** | Temperatures and how near they are to their limit, fans, batteries, what the processor takes in watts. |
| **A program** | All its processes, with their full commands. |
| **A process** | Threads, open files, connections, memory by what it is for, limits. Who started it, which service it belongs to, and how often it had to wait for a free core. |
| **A thread** | What it waits for ("another of its threads", "the disk", "somebody to connect"), the call it made to the kernel and on which file. The way through the kernel too. |

Esc comes back up. The mouse works everywhere, in the terminal too.

<table>
<tr>
<td width="50%"><img src="docs/processor.webp" alt="The processor page: each core, and programs by use"></td>
<td width="50%"><img src="docs/files.webp" alt="The files page of one process"></td>
</tr>
</table>

<p align="center"><img src="docs/graphics.webp" width="100%" alt="The graphics page: load, memory, temperature, power, and the program that uses the card"></p>

The pictures show the window, on a made-up server. The terminal has the same pages in your own colours.

## Install

**Debian 12, Ubuntu 22.04 or newer**

```sh
sudo wget -O /etc/apt/sources.list.d/ggtop.sources https://grandtashworth.github.io/ggtop/ggtop.sources
sudo apt update
sudo apt install ggtop
```

New versions then come with `sudo apt upgrade`. The one file holds the address and the key the packages are signed with. Only want this version? Take the [`.deb`](https://github.com/grandtashworth/ggtop/releases/latest/download/ggtop_amd64.deb).

**Any other Linux.** It is one file that needs nothing else, from Alpine to a rescue system:

```sh
curl -fL https://github.com/grandtashworth/ggtop/releases/latest/download/ggtop-x86_64-linux.tar.gz | tar xz
sudo install -m 4755 ggtop-x86_64-linux/ggtop /usr/local/bin/
```

On ARM (a Raspberry Pi with a 64-bit system, Graviton) take `ggtop_arm64.deb` or `ggtop-aarch64-linux.tar.gz`. With Rust: `cargo install --git https://github.com/grandtashworth/ggtop`.

Every file was built on GitHub from the source you see. To check one: `gh attestation verify ggtop_amd64.deb --repo grandtashworth/ggtop` (needs `gh` 2.49 or newer).

## Using it

```sh
ggtop                 # in the terminal
ggtop --window        # in a window of its own
ggtop postgres        # begin with a program, or with the number of a process
ggtop --once          # a summary as text, for a script or a ticket
ggtop gpu             # only this panel
ggtop cpu gpu network # only these
ggtop corner          # a layout you saved
```

| Key | |
|---|---|
| arrows, Enter, Esc | choose, open, back |
| `1` to `6` | processor, memory, disk, network, graphics, sensors |
| `e` | choose the panels of the first page and their order |
| `x` | remove the chosen panel |
| `/` | find by name |
| `Tab` | next part of a process |
| `o` | order by processor or by memory |
| `g` | programs, or each process on its own |
| `k` | end a process. It asks first |
| `c` | next colours |
| `s` | keep panels, colours and the window's place |
| `?` | all keys |

**In a container, looking at the host:** `docker run -v /proc:/host/proc:ro -v /sys:/host/sys:ro ... ggtop --proc /host/proc --sys /host/sys`

## Your own layout

<p align="center"><img src="docs/panels.webp" width="100%" alt="Three small ggtop windows: graphics card, sensors with cores, and network with disk"></p>

Name the panels you want, in the order you want them, and open as many ggtops as you like:

```sh
ggtop --window gpu --geometry 60x12+1300+0
ggtop --window cores sensors --geometry 60x14+1300+260
ggtop network disk          # in a corner of tmux
```

The panels are `summary` `cpu` `memory` `gpu` `disk` `network` `cores` `sensors` `space` `waiting` `programs`. A small window shows only its panels, without title and keys.

Inside, `e` adds, removes and moves panels. `s` keeps what you see: give it a name and `ggtop NAME` brings it back, a window at the same place and size too. Without a name it becomes the way ggtop starts. It is kept in your `.bashrc`, `.zshrc` or `.profile`, between two marks, and nothing is written there before you press Enter. From a script: `ggtop cpu gpu --save-as corner --execute`.

## Without sudo

Linux keeps open files, connections and disk use of other people's processes, and of the system's, from ordinary users. The `.deb`, and the `install -m 4755` above, give ggtop the setuid bit, so **nobody needs sudo to see everything**.

What that means, before you install it on a computer that others use too: every user can then see every process's open files, connections, memory map, and the names (never the values) of its environment variables.

- ggtop gives up root before it does anything else. It keeps three rights that let it look, and they are off except in the moments it reads.
- It saves, writes and starts other programs as you, never as root. Ending somebody else's process still needs sudo.
- With `--proc` or `--sys` it gives up those rights too, or they could be used to read any file.
- [`tests/rights.py`](tests/rights.py) tries all of this at every build.

To switch it off: `sudo dpkg-statoverride --update --add root root 755 /usr/bin/ggtop`, which updates respect, or `sudo chmod 755` on a file you put there yourself. ggtop then says so where something is hidden.

## What it costs

Side by side for 40 seconds on a desktop with 464 processes (Intel i5-6400), each as it comes:

| | Processor | Memory |
|---|---:|---:|
| **ggtop** | **0.18% of a core** | **1.5 MB** |
| top | 0.43% | 6.5 MB |
| htop | 5.65% | 7.4 MB |

The deeper pages took between 0.20% and 0.28%, the most for the disks. The window took 0.13% and 2.8 MB, on the smaller made-up server of the pictures.

With an NVIDIA card ggtop keeps NVIDIA's own tool running, and counts it as its own: 0.36% and 29 MB for the first page with one on it, 0.39% and 44 MB for the page of the card itself (GTX 1080 Ti, 490 processes). What a question to the card costs differs by a factor of twenty with what the card is doing, so ggtop measures it and asks less often when it is dear. Without a graphics panel nothing of it runs.

They do not do the same work. htop looks every 1.5 seconds, ggtop every 2 and top every 3, and htop reads more about each process at each look. ggtop asks for details only when you open them.

It also watches itself. Reading thousands of processes takes longer than reading a hundred, so ggtop measures what each look costs and leaves more time between them when they get dear. What it uses is always at the bottom right. Try it on your own computer: [`tests/budget.py`](tests/budget.py)` ggtop 40 htop top`.

## Colours

ggtop uses the colours your terminal already has, so it looks like the rest of your terminal without being told. `c` switches to Grandt Gruppe's colours or to none. `s` keeps your choice. `NO_COLOR` is respected.

## Good to know

- **Percent of a core:** 100% is one core working all the time, as in top.
- **Memory of a program** adds up its processes, so what they share counts more than once. The page of a process also says its fair share.
- **Environment variables** often hold passwords. ggtop shows their names, never their values.
- **Nothing is sent anywhere.** ggtop has no network code beyond the connection to your own desktop for the window.
- Linux only. The window needs X11, or XWayland on Wayland.

## Who makes this

[Grandt Gruppe](https://www.grandtgruppe.com) makes monitoring for small businesses. ggtop is the tool for when you are on the machine yourself.

Free software under the [GPL-3.0](LICENSE). The font is [IBM Plex Mono](https://github.com/IBM/plex), under the [OFL](assets/OFL-ibmplexmono.txt). [How to help](CONTRIBUTING.md).
