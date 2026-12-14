#!/usr/bin/env python3
"""Converts the rendered PNG thumbnails in DIR to WebP (quality 80) and deletes the PNGs. Usage: to_webp.py DIR"""
import os
import sys
from pathlib import Path

from PIL import Image

for png in Path(sys.argv[1]).glob("*.png"):
    Image.open(png).convert("RGB").save(png.with_suffix(".webp"), quality=80, method=6)
    os.remove(png)
