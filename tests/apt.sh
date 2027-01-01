#!/bin/bash
# The apt repository with a key for the occasion: tests/apt.sh FOLDER-WITH-DEBS [IMAGE...]
# Installs the oldest version, upgrades, and sees to it that a changed package is refused.
cd "$(dirname "$0")/.." || exit 1
t=$(mktemp -d) debs=$1; shift
export GNUPGHOME=$t/key URL=http://127.0.0.1:8099
mkdir -m 700 "$GNUPGHOME"
trap 'gpgconf --kill all; rm -rf "$t"' EXIT
gpg -q --batch --passphrase '' --quick-gen-key 'only a test' ed25519 sign never 2>/dev/null
tools/apt.sh "$debs" "$t/site" >/dev/null || exit 1
cat > "$t/go.sh" <<'I'
set -e
fail() { echo "BAD  $*"; exit 1; }
export DEBIAN_FRONTEND=noninteractive
apt-get -qq update && apt-get -qq install -y python3 >/dev/null 2>&1
cp -r /site /tmp/site && cd /tmp/site && (python3 -m http.server 8099 >/dev/null 2>&1 &) && sleep 1
cp ggtop.sources /etc/apt/sources.list.d/
only="-o Dir::Etc::sourcelist=/etc/apt/sources.list.d/ggtop.sources -o Dir::Etc::sourceparts=-"
apt-get $only update > /tmp/up 2>&1 || cat /tmp/up; ! grep -E '^(W|E|Err|Ign)' /tmp/up || fail "update"
old=$(apt-cache madison ggtop | awk '{print $3}' | tail -1) new=$(apt-cache madison ggtop | awk '{print $3}' | head -1)
[ "$old" != "$new" ] || fail "needs two versions"
apt-get $only install -y -qq "ggtop=$old" >/dev/null 2>&1; ggtop --version
apt-get $only upgrade -y -qq >/dev/null 2>&1
[ "ggtop ${new%-*}" = "$(ggtop --version)" ] || fail "upgrade"
[ "$(stat -c '%a %U' /usr/bin/ggtop)" = "4755 root" ] || fail "rights"
echo "ok   $old to $new"
apt-get -qq purge -y ggtop >/dev/null 2>&1; apt-get clean
for f in pool/*; do printf x >> "$f"; done
! apt-get $only install -y ggtop >/dev/null 2>&1 || fail "a changed package was taken"
echo "ok   a changed package is refused"
sed -i 's/^Description: .*/Description: changed/' dists/stable/InRelease; rm -rf /var/lib/apt/lists/*; rm -f dists/stable/Release.gpg
apt-get $only update >/tmp/up 2>&1 || true; grep -qE '^(W|E):' /tmp/up || fail "a changed list was taken"
! apt-get $only install -y ggtop >/dev/null 2>&1 || fail "installed from a changed list"
echo "ok   a changed list is refused"
I
bad=0
for i in "${@:-debian:trixie-slim}"; do
    docker run --rm -v "$t/site:/site:ro" -v "$t/go.sh:/go.sh:ro" "$i" bash /go.sh > "$t/$(echo "$i" | tr :/ __)" 2>&1 || echo "WENT WRONG" >> "$t/$(echo "$i" | tr :/ __)" &
done
wait
for i in "${@:-debian:trixie-slim}"; do f="$t/$(echo "$i" | tr :/ __)"; echo "== $i"; cat "$f"; ! grep -q 'WENT WRONG' "$f" || bad=1; done
exit $bad
