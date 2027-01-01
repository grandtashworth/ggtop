# CLAUDE.md

ggtop: a system monitor for Linux in Rust, in the terminal and in a window. `README.md` says what it does.

```sh
cargo build --release --target x86_64-unknown-linux-musl     # what is released: one static file
cargo test                                                   # the parts
tests/all.sh target/x86_64-unknown-linux-musl/release/ggtop  # the whole, side by side
target/.../ggtop --snapshot - --size 120x40 --keys '~~1'     # look at a page as text (.ppm: as a picture)
tools/pictures.sh BIN; tools/art.py                          # everything in docs/
```

In `--keys`: `>` Enter, `<` Esc, `_` down, `^` up, `~` waits and looks again.

- `system.rs` the computer, `table.rs` all processes, `inside.rs` one process or thread, `findings.rs` what stands out. `app.rs` the pages. `panels.rs` and `app/now.rs` the first page, `gpu.rs` and `sensors.rs` the devices, `prefs.rs` the dotfile. `canvas.rs` cells that `terminal.rs` prints and `paint.rs` + `window.rs` paint.
- The budget is the point: 0.5% of a core, 50 MB. Anything repeated and dear runs in a `Job` (`budget.rs`), which stretches its interval by what it costs. Never read `smaps`, `fd` or `io` of all processes at each beat.
- A share needs two looks. Looks closer than `SHORTEST` are ignored, or opening a page would show 0%.
- A choice is kept by what it is (`To`), not by its row: rows move under the hand.
- Everything a process can choose (its name, paths, arguments) goes through `text::clean`, and `Canvas::put` stops what was forgotten. Environment values are never read into the page.
- `sys::signal` takes a handle first and then compares the start time, so a reused number is never hit. Keep that order.
- Setuid: `sys::settle` is the first line of `main` and gives up root. Reading what others may not goes in `sys::raised`, and nothing else: no file a person can name, no writing, no starting of programs. `--proc`/`--sys` drop the rights for good. `tests/rights.py` (in a container) must pass.
- Helpers (`nvidia-smi`) are ggtop's cost. Their processor time is that of all their threads, `proc::used_by`. Never ask for power or clocks at a fixed beat: the price varies twentyfold.
- Panels that are not on show cost nothing: a new one needs its condition in `App::tick`.
- Terminal colours: use faint for quiet text, not "bright black", which is invisible in Solarized.
- `unsafe` only in `sys.rs`.
- Public pictures come from `tools/demo.py`, never from a real computer.
- A release: version in `Cargo.toml`, an entry in `CHANGELOG.md`, tag `vX.Y.Z`. File names in a release are fixed, the README links to them.
- The apt repository: `tools/apt.sh` makes it, `tests/apt.sh` tries it in containers, `.github/workflows/apt.yml` checks that each package came from our own build, signs and publishes it after every release. The signing key is `.ggtop_apt.key` in Grandt's key folder and the secret `APT_KEY` of the environment `github-pages`, which only `main` may use. A new key means a new `ggtop.sources` on every computer, so don't.
