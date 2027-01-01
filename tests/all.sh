#!/bin/sh
# Everything, side by side: tests/all.sh path/to/ggtop
# The window is tested where Xvfb is installed, or in the container ggtop-window-test.
cd "$(dirname "$0")/.." || exit 1
bin=$(realpath "$1") out=$(mktemp -d) jobs=
start() { name=$1; shift; { timeout 170 "$@" >"$out/$name" 2>&1; echo $? >"$out/$name.code"; } & jobs="$jobs $name"; }
start pages python3 tests/cli.py "$bin" Pages
start real python3 tests/cli.py "$bin" Real
start commands python3 tests/cli.py "$bin" Commands
start budget python3 tests/budget.py "$bin" 40
if command -v Xvfb >/dev/null; then
    start window python3 tests/window.py "$bin" "${SHOTS:-$out/shots}"
elif docker image inspect ggtop-window-test >/dev/null 2>&1; then
    mkdir -p "${SHOTS:=$out/shots}" && cp "$bin" "$out/ggtop"
    start window docker run --rm --init --user "$(id -u)" -e HOME=/tmp -v "$PWD:/src:ro" -v "$out/ggtop:/ggtop:ro" \
        -v "$SHOTS:/shots" ggtop-window-test python3 -B /src/tests/window.py /ggtop /shots
else
    echo "window: not tested, there is no Xvfb"
fi
# With the setuid bit, in the same container or, in CI, on the machine.
if [ -n "$CI" ]; then
    start rights sudo python3 -B tests/rights.py "$bin"
elif docker image inspect ggtop-window-test >/dev/null 2>&1; then
    cp -n "$bin" "$out/ggtop"
    start rights docker run --rm --init --cap-add SYS_PTRACE --cap-add SYS_ADMIN --cap-add DAC_READ_SEARCH -v "$PWD:/src:ro" \
        -v "$out/ggtop:/ggtop:ro" ggtop-window-test python3 -B /src/tests/rights.py /ggtop
else
    echo "rights: not tested"
fi
wait
bad=0
for j in $jobs; do
    code=$(cat "$out/$j.code")
    echo "== $j: $([ "$code" = 0 ] && echo good || echo "WENT WRONG ($code)")"
    if [ "$code" != 0 ]; then bad=1; tail -60 "$out/$j"; elif [ "$j" = budget ] || [ "$j" = window ] || [ "$j" = rights ]; then cat "$out/$j"; fi
done
rm -r "$out"
exit $bad
