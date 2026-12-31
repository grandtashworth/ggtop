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
<a href="#install">Install</a> &nbsp;&nbsp; <a href="#the-way-down">The way down</a> &nbsp;&nbsp; <a href="#what-it-costs">What it costs</a> &nbsp;&nbsp; <a href="#colours">Colours</a> &nbsp;&nbsp; <a href="CHANGELOG.md">What's new</a> &nbsp;&nbsp; <a href="https://github.com/grandtashworth/ggtop/issues/new/choose">Report a problem</a>
</p>

<p align="center"><img src="docs/demo.webp" width="100%" alt="From the first page to a busy program, its files and memory, and the thread that does the work"></p>

`htop` shows you a list and leaves the thinking to you. ggtop starts with a sentence: **what is happening now**. Press Enter on it and you are one step closer to why. It does that on half a percent of one core, so it can stay open on a server that has better things to do.

## The way down

| | |
|---|---|
| **Now** | Processor, memory, disk and network. What stands out, in plain words. The programs that use most, with all processes of one program counted together. |
| **Processor, memory, disk, network** | Every core. What memory is used for. Which disk is busy and who reads from it. Who listens on which port. |
| **A program** | All its processes, with their full commands. |
| **A process** | Threads, open files, connections, memory by what it is for, limits. Who started it, which service it belongs to, and how often it had to wait for a free core. |
| **A thread** | What it waits for ("another of its threads", "the disk", "somebody to connect"), the call it made to the kernel and on which file. As root, the way through the kernel too. |

Esc comes back up. The mouse works everywhere, in the terminal too.

<table>
<tr>
<td width="50%"><img src="docs/processor.webp" alt="The processor page: each core, and programs by use"></td>
<td width="50%"><img src="docs/files.webp" alt="The files page of one process"></td>
</tr>
</table>

The pictures show the window, on a made-up server. The terminal has the same pages in your own colours.

## Install

**Debian, Ubuntu**

```sh
curl -fLO https://github.com/grandtashworth/ggtop/releases/latest/download/ggtop_amd64.deb
sudo apt install ./ggtop_amd64.deb
```

**Any other Linux.** It is one file that needs nothing else, from Alpine to a rescue system:

```sh
curl -fL https://github.com/grandtashworth/ggtop/releases/latest/download/ggtop-x86_64-linux.tar.gz | tar xz
sudo install ggtop-x86_64-linux/ggtop /usr/local/bin/
```

On ARM (a Raspberry Pi with a 64-bit system, Graviton) take `ggtop_arm64.deb` or `ggtop-aarch64-linux.tar.gz`. With Rust: `cargo install --git https://github.com/grandtashworth/ggtop`.

Every file was built on GitHub from the source you see. To check one: `gh attestation verify ggtop_amd64.deb --repo grandtashworth/ggtop` (needs `gh` 2.49 or newer).

## Using it

```sh
ggtop                 # in the terminal
ggtop --window        # in a window of its own
ggtop postgres        # begin with a program, or with the number of a process
ggtop --once          # a summary as text, for a script or a ticket
sudo ggtop            # also see inside the processes of others
```

| Key | |
|---|---|
| arrows, Enter, Esc | choose, open, back |
| `1` `2` `3` `4` | processor, memory, disk, network |
| `/` | find by name |
| `Tab` | next part of a process |
| `o` | order by processor or by memory |
| `g` | programs, or each process on its own |
| `k` | end a process. It asks first |
| `c`, `s` | next colours, keep them |
| `?` | all keys |

**In a container, looking at the host:** `docker run -v /proc:/host/proc:ro -v /sys:/host/sys:ro ... ggtop --proc /host/proc --sys /host/sys`

## What it costs

Side by side for 40 seconds on a desktop with 464 processes (Intel i5-6400), each as it comes:

| | Processor | Memory |
|---|---:|---:|
| **ggtop** | **0.18% of a core** | **1.5 MB** |
| top | 0.43% | 6.5 MB |
| htop | 5.65% | 7.4 MB |

The deeper pages took between 0.20% and 0.28%, the most for the disks. The window took 0.13% and 2.8 MB, on the smaller made-up server of the pictures.

They do not do the same work. htop looks every 1.5 seconds, ggtop every 2 and top every 3, and htop reads more about each process at each look. ggtop asks for details only when you open them.

It also watches itself. Reading thousands of processes takes longer than reading a hundred, so ggtop measures what each look costs and leaves more time between them when they get dear. What it uses is always at the bottom right. Try it on your own computer: [`tests/budget.py`](tests/budget.py)` ggtop 40 htop top`.

## Colours

ggtop uses the colours your terminal already has, so it looks like the rest of your terminal without being told. `c` switches to Grandt Gruppe's colours or to none. `s` keeps your choice: it shows the one line it would add to your `.bashrc`, `.zshrc` or `.profile`, and writes it when you say yes. `NO_COLOR` is respected.

## Good to know

- **Percent of a core:** 100% is one core working all the time, as in top.
- **Memory of a program** adds up its processes, so what they share counts more than once. The page of a process also says its fair share.
- **Without sudo** Linux shows files, connections and disk use of your own processes only. ggtop says so where it matters.
- **Environment variables** often hold passwords. ggtop shows their names, never their values.
- **Nothing is sent anywhere.** It has no network code beyond the connection to your own desktop for the window.
- Linux only. The window needs X11, or XWayland on Wayland.

## Who makes this

[Grandt Gruppe](https://www.grandtgruppe.com) makes monitoring for small businesses. ggtop is the tool for when you are on the machine yourself.

Free software under the [GPL-3.0](LICENSE). The font is [IBM Plex Mono](https://github.com/IBM/plex), under the [OFL](assets/OFL-ibmplexmono.txt). [How to help](CONTRIBUTING.md).
