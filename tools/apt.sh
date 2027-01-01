#!/bin/sh
# Makes the apt repository: tools/apt.sh FOLDER-WITH-DEBS OUT
# Signs with the one secret key in GNUPGHOME. URL is where it will stand.
set -eu
debs=$(realpath "$1") url=${URL:-https://grandtashworth.github.io/ggtop}
mkdir -p "$2" && cd "$2"
mkdir -p pool dists/stable
for f in "$debs"/*.deb; do
    [ "$(dpkg-deb -f "$f" Package)" = ggtop ] || { echo "$f is not ggtop" >&2; exit 1; }
    cp "$f" "pool/ggtop_$(dpkg-deb -f "$f" Version)_$(dpkg-deb -f "$f" Architecture).deb"
done
# By its name after its strongest checksum, which is how apt asks for it.
keep() { mkdir -p "$2/by-hash/SHA512" && cp "$1" "$2/by-hash/SHA512/$(sha512sum "$1" | cut -d' ' -f1)"; }
for a in amd64 arm64; do
    d=dists/stable/main/binary-$a
    mkdir -p "$d"
    apt-ftparchive --arch "$a" packages pool > "$d/Packages"
    grep -q '^Package: ggtop$' "$d/Packages"
    gzip -9nk "$d/Packages"
    for f in "$d/Packages" "$d/Packages.gz"; do keep "$f" "$d"; done
done
o=APT::FTPArchive::Release
apt-ftparchive -o $o::Origin=ggtop -o $o::Label=ggtop -o $o::Suite=stable -o $o::Codename=stable \
    -o $o::Components=main -o "$o::Architectures=amd64 arm64" -o $o::Acquire-By-Hash=yes \
    -o "$o::Description=ggtop, from github.com/grandtashworth/ggtop" release dists/stable > Release
mv Release dists/stable/
gpg --batch --yes --clearsign -o dists/stable/InRelease dists/stable/Release
gpg --batch --yes --armor --detach-sign -o dists/stable/Release.gpg dists/stable/Release
gpg --batch --armor --export > ggtop.asc
# What was live a moment ago stays, for an apt that is halfway through.
for a in amd64 arm64; do
    for n in Packages Packages.gz; do
        if curl -fsS -m 20 "$url/dists/stable/main/binary-$a/$n" -o old 2>/dev/null; then
            keep old "dists/stable/main/binary-$a"
        fi
        rm -f old
    done
done
{
    printf 'Types: deb\nURIs: %s/\nSuites: stable\nComponents: main\nArchitectures: amd64 arm64\nSigned-By:\n' "$url"
    sed 's/^$/./; s/^/ /' ggtop.asc
} > ggtop.sources
cat > index.html <<H
<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<title>ggtop for apt</title>
<style>
:root { color-scheme: light dark }
body { font: 17px/1.6 system-ui, sans-serif; max-width: 46rem; margin: 4rem auto; padding: 0 1.2rem }
pre { overflow-x: auto; padding: 1rem; border: 1px solid #8886; border-radius: 6px }
</style>
<h1>ggtop for apt</h1>
<p>Once, on Debian 12, Ubuntu 22.04 or newer:</p>
<pre>sudo wget -O /etc/apt/sources.list.d/ggtop.sources $url/ggtop.sources
sudo apt update
sudo apt install ggtop</pre>
<p>New versions then come with <code>sudo apt upgrade</code>.</p>
<p><a href="https://github.com/grandtashworth/ggtop">What ggtop is, and its source</a>.
<a href="https://github.com/grandtashworth/ggtop#without-sudo">It is installed so that nobody needs sudo to see every process</a>.</p>
</html>
H
ls pool
