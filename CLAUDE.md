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

- `system.rs` the computer, `table.rs` all processes, `inside.rs` one process or thread, `findings.rs` what stands out. `app.rs` the pages. `canvas.rs` cells that `terminal.rs` prints and `paint.rs` + `window.rs` paint.
- The budget is the point: 0.5% of a core, 50 MB. Anything repeated and dear runs in a `Job` (`budget.rs`), which stretches its interval by what it costs. Never read `smaps`, `fd` or `io` of all processes at each beat.
- A share needs two looks. Looks closer than `SHORTEST` are ignored, or opening a page would show 0%.
- A choice is kept by what it is (`To`), not by its row: rows move under the hand.
- Everything a process can choose (its name, paths, arguments) goes through `text::clean`, and `Canvas::put` stops what was forgotten. Environment values are never read into the page.
- `sys::signal` takes a handle first and then compares the start time, so a reused number is never hit. Keep that order.
- Terminal colours: use faint for quiet text, not "bright black", which is invisible in Solarized.
- `unsafe` only in `sys.rs`.
- Public pictures come from `tools/demo.py`, never from a real computer.
- A release: version in `Cargo.toml`, an entry in `CHANGELOG.md`, tag `vX.Y.Z`. File names in a release are fixed, the README links to them.
