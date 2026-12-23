#!/usr/bin/env python3
"""Frames real window captures for the README.

Takes a capture of the Settings window (from the `screenshots/settings`
branch) and one of the candidate window (from `screenshots/readme`), cuts each
window out with rounded corners, and places them with soft shadows on a
gradient backdrop. Nothing is drawn that the product did not render; only the
backdrop and the shadows are added.

    python tools/frame-readme-screenshots.py --mode light \
        --settings settings-light-2-appearance.png \
        --candidate candidate-scroll-light.png \
        --output docs/assets/showcase-light.png

Needs Pillow.
"""

from __future__ import annotations

import argparse
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

# Output scale: captures are taken at 100 %, the picture is twice that so it
# stays sharp on high-density displays.
SCALE = 2
CANVAS = (1280, 880)
SETTINGS_RADIUS = 8
CANDIDATE_RADIUS = 12
BACKDROPS = {
    "light": ((226, 243, 233), (219, 231, 247)),
    "dark": ((13, 31, 22), (15, 23, 40)),
}
SHADOW_ALPHA = {"light": 70, "dark": 150}


def gradient(size: tuple[int, int], start: tuple[int, int, int], end: tuple[int, int, int]) -> Image.Image:
    """A diagonal gradient from the top left to the bottom right."""
    width, height = size
    ramp = Image.linear_gradient("L").resize((width + height, 1))
    mask = Image.new("L", size)
    pixels = ramp.load()
    rows = [bytes(pixels[x + y, 0] for x in range(width)) for y in range(height)]
    mask.frombytes(b"".join(rows))
    return Image.composite(Image.new("RGB", size, end), Image.new("RGB", size, start), mask)


def rounded(image: Image.Image, radius: int) -> Image.Image:
    """`image` with an anti-aliased rounded-corner alpha mask."""
    oversample = 4
    mask = Image.new("L", (image.width * oversample, image.height * oversample), 0)
    ImageDraw.Draw(mask).rounded_rectangle(
        (0, 0, mask.width - 1, mask.height - 1), radius * oversample, fill=255
    )
    result = image.convert("RGBA")
    result.putalpha(mask.resize(image.size, Image.LANCZOS))
    return result


def window_bounds(image: Image.Image) -> tuple[int, int, int, int]:
    """The box of everything that differs from the capture's flat backdrop."""
    rgb = image.convert("RGB")
    backdrop = Image.new("RGB", rgb.size, rgb.getpixel((0, 0)))
    box = ImageChops.difference(rgb, backdrop).convert("L").point(lambda v: 255 if v > 6 else 0).getbbox()
    if box is None:
        raise SystemExit("the candidate capture shows no window")
    return box


def place(canvas: Image.Image, window: Image.Image, position: tuple[int, int], blur: int, drop: int, alpha: int) -> None:
    """Pastes `window` at `position` over a blurred shadow of its own shape."""
    pad = blur * 3
    shadow = Image.new("RGBA", (window.width + pad * 2, window.height + pad * 2), (0, 0, 0, 0))
    shape = window.getchannel("A").point(lambda v: v * alpha // 255)
    shadow.paste((0, 0, 0, 255), (pad, pad), shape)
    shadow = shadow.filter(ImageFilter.GaussianBlur(blur))
    canvas.alpha_composite(shadow, (position[0] - pad, position[1] - pad + drop))
    canvas.alpha_composite(window, position)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--mode", choices=sorted(BACKDROPS), required=True)
    parser.add_argument("--settings", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    arguments = parser.parse_args()

    size = (CANVAS[0] * SCALE, CANVAS[1] * SCALE)
    canvas = gradient(size, *BACKDROPS[arguments.mode]).convert("RGBA")
    alpha = SHADOW_ALPHA[arguments.mode]

    settings = Image.open(arguments.settings).convert("RGB")
    # The capture includes the window frame's outermost pixel, which shows the desktop behind it.
    settings = settings.crop((2, 2, settings.width - 2, settings.height - 2))
    settings = settings.resize((settings.width * SCALE, settings.height * SCALE), Image.LANCZOS)
    settings = rounded(settings, SETTINGS_RADIUS * SCALE)
    settings_at = ((size[0] - settings.width) // 2, (size[1] - settings.height) // 2 - 20 * SCALE)
    place(canvas, settings, settings_at, 36 * SCALE, 22 * SCALE, alpha)

    candidate = Image.open(arguments.candidate).convert("RGB")
    candidate = candidate.crop(window_bounds(candidate))
    candidate = candidate.resize((candidate.width * SCALE, candidate.height * SCALE), Image.LANCZOS)
    candidate = rounded(candidate, CANDIDATE_RADIUS * SCALE)
    candidate_at = (
        settings_at[0] + settings.width - candidate.width + 56 * SCALE,
        settings_at[1] + settings.height - candidate.height // 2,
    )
    place(canvas, candidate, candidate_at, 18 * SCALE, 10 * SCALE, alpha)

    arguments.output.parent.mkdir(parents=True, exist_ok=True)
    canvas.convert("RGB").save(arguments.output)
    print(f"{arguments.output}: {size[0]}x{size[1]}")


if __name__ == "__main__":
    main()
