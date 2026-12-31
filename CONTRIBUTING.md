# Helping

Reports are as welcome as code. Wrong numbers matter most: say what ggtop showed, and what another tool showed at the same time.

```sh
cargo build --release
tests/all.sh target/release/ggtop     # everything, side by side, in under a minute
cargo clippy --all-targets -- -D warnings && cargo fmt --check
```

`tools/demo.py DIR` makes up a computer and keeps it moving, so that you can try a page without the problem it is about: `ggtop --proc DIR/proc --sys DIR/sys`.

Three things to keep:

1. **The budget.** `tests/budget.py` fails above 0.5% of a core or 50 MB. Work that is dear goes through a `Job` in `src/budget.rs`.
2. **Few dependencies.** libc, and two more for the window.
3. **Plain words.** "Waiting for the disk" before `D`.

What you send in is under the GPL-3.0, like the rest.
