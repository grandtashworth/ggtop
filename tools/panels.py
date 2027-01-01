#!/usr/bin/env python3
"""docs/panels.webp: three small ggtops as they stand on a desktop. tools/panels.py DIR/with/1.ppm,2.ppm,3.ppm OUT"""
import subprocess, sys
d, out = sys.argv[1:]
a = ["convert", "-size", "1500x640", "gradient:#2b4a6b-#10202f"]
for n, at in ((1, "+40+40"), (2, "+780+40"), (3, "+40+350")):
    a += ["(", f"{d}/{n}.ppm", "-bordercolor", "#3a4450", "-border", "1", ")", "-geometry", at, "-composite"]
subprocess.run(a + [d + "/panels.png"], check=True)
subprocess.run(["cwebp", "-quiet", "-lossless", d + "/panels.png", "-o", out], check=True)
