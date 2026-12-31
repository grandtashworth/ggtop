#!/bin/sh
# Takes the pictures in docs/ of the made-up computer: tools/pictures.sh path/to/ggtop
# Needs cwebp and img2webp. About a minute.
cd "$(dirname "$0")/.." || exit 1
bin=$(realpath "$1") t=$(mktemp -d)
python3 -B tools/demo.py "$t/world" & demo=$!
trap 'kill $demo; rm -r "$t"' EXIT
sleep 2
warm=$(printf '%0130d' 0 | tr 0 .)
pid=$(grep -l invoices "$t"/world/proc/[0-9]*/cmdline | head -1 | tr -dc 0-9/ | tr / '\n' | grep . | tail -1)
shot() { "$bin" --proc "$t/world/proc" --sys "$t/world/sys" --size 112x34 --scale "$1" --snapshot "$2" --keys "$3" $4; }
tab=$(printf '\t')
shot 1.5 "$t/now.ppm" "$warm~" &
a=$!
shot 1.5 "$t/files.ppm" "$warm$tab~" "$pid" &
b=$!
shot 1.5 "$t/processor.ppm" "${warm}1.........~" &
c=$!
shot 1.1 "$t/demo%.ppm" "$warm~~~~~~_~~~>~~~~~~~~$tab~~~~~~$tab$tab~~~~~~$tab$tab~~_~~~>~~~~~~~~<~~<~~" &
d=$!
wait $a $b $c $d
for n in now files processor; do cwebp -quiet -lossless "$t/$n.ppm" -o "docs/$n.webp"; done
img2webp -loop 0 -lossless -d 330 "$t"/demo*.ppm -o docs/demo.webp >/dev/null
ls -l docs
