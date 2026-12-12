#!/usr/bin/env python3
"""Generate Trader's transparent CP437 sprite atlas from a font. Requires Pillow."""

import argparse
from pathlib import Path
import sys

try:
    from PIL import Image, ImageDraw, ImageFont
except ImportError:
    raise SystemExit("Install Pillow first: python3 -m pip install Pillow") from None


GRID_SIZE = 16
DEFAULT_FONT_SIZE = 8
DEFAULT_CELL_SIZE = 20
NEAREST = Image.Resampling.NEAREST
# The CP437 codec maps these slots to control codes rather than visible glyphs.
CP437_SYMBOLS = "\x00☺☻♥♦♣♠•◘○◙♂♀♪♫☼►◄↕‼¶§▬↨↑↓→←∟↔▲▼"
CP437_GLYPHS = CP437_SYMBOLS + bytes(range(32, 127)).decode("ascii") + "⌂" + bytes(
    range(128, 256)
).decode("cp437")
BLANK_GLYPHS = {"\x00", " ", "\xa0"}


def positive_int(value):
    number = int(value)
    if number < 1:
        raise argparse.ArgumentTypeError("must be a positive integer")
    return number


def glyph_signature(font, glyph):
    """Compare rendered masks to the font's missing-glyph placeholder."""
    mask = font.getmask(glyph, mode="1")
    return mask.size, bytes(mask)


def pad_mask(mask, cell_size, connect_edges):
    """Center a glyph, carrying edge pixels out to the tile border for line art."""
    width, height = mask.size
    left = (cell_size - width) // 2
    top = (cell_size - height) // 2
    right = left + width
    bottom = top + height
    tile = Image.new("L", (cell_size, cell_size))
    tile.paste(mask, (left, top))
    if connect_edges:
        # Copy only the edge pixels; the stroke widths inside the glyph stay intact.
        if left:
            edge = mask.crop((0, 0, 1, height))
            tile.paste(edge.resize((left, height), NEAREST), (0, top))
        if right < cell_size:
            edge = mask.crop((width - 1, 0, width, height))
            tile.paste(edge.resize((cell_size - right, height), NEAREST), (right, top))
        if top:
            edge = tile.crop((0, top, cell_size, top + 1))
            tile.paste(edge.resize((cell_size, top), NEAREST), (0, 0))
        if bottom < cell_size:
            edge = tile.crop((0, bottom - 1, cell_size, bottom))
            tile.paste(edge.resize((cell_size, cell_size - bottom), NEAREST), (0, bottom))
    return tile


def render_mask(font, glyph, bounds):
    left, top, right, bottom = bounds
    mask = Image.new("L", (right - left, bottom - top))
    draw = ImageDraw.Draw(mask)
    draw.fontmode = "1"
    draw.text((-left, -top), glyph, font=font, anchor="ls", fill=255)
    return mask


def generate_atlas(font, cell_size, scale):
    missing_signature = glyph_signature(font, "\U0010ffff")
    glyphs = {
        glyph: font.getbbox(glyph, anchor="ls")
        for glyph in CP437_GLYPHS
        if glyph not in BLANK_GLYPHS
        and glyph != "█"
        and glyph_signature(font, glyph) != missing_signature
    }

    ascent, descent = font.getmetrics()
    # Keep a shared baseline and enough width for all glyphs, including overhangs.
    left = min([0, *(box[0] for box in glyphs.values())])
    top = min([-ascent, *(box[1] for box in glyphs.values())])
    right = max([round(font.getlength("M")), *(box[2] for box in glyphs.values())])
    bottom = max([descent, *(box[3] for box in glyphs.values())])
    text_bounds = left, top, right, bottom
    # Line art uses the font's grid cell, without extra space for text overhangs.
    grid_bounds = (0, -ascent, round(font.getlength("M")), descent)
    if glyph_signature(font, "█") != missing_signature:
        grid_bounds = font.getbbox("█", anchor="ls")
    width = max(right - left, grid_bounds[2] - grid_bounds[0], 1)
    height = max(bottom - top, grid_bounds[3] - grid_bounds[1], 1)
    if scale is None:
        # Prefer an integer upscale for pixel fonts; shrink proportionally when needed.
        fit = cell_size / max(width, height)
        scale = int(fit) or fit
    scaled_size = max(1, round(width * scale)), max(1, round(height * scale))
    if max(scaled_size) > cell_size:
        raise ValueError(f"scaled glyph cell {scaled_size[0]}×{scaled_size[1]} exceeds {cell_size}px")

    atlas_alpha = Image.new("L", (GRID_SIZE * cell_size, GRID_SIZE * cell_size))
    missing = []
    for index, glyph in enumerate(CP437_GLYPHS):
        if glyph in BLANK_GLYPHS:
            continue
        if glyph == "█":
            # Trader uses this tile as a solid, tinted background.
            tile = Image.new("L", (cell_size, cell_size), 255)
        elif glyph in glyphs:
            connect_edges = "─" <= glyph <= "▐"
            is_shading = glyph in "░▒▓"
            bounds = grid_bounds if connect_edges or is_shading else text_bounds
            mask = render_mask(font, glyph, bounds)
            if is_shading:
                tile = mask.resize((cell_size, cell_size), NEAREST)
            else:
                size = tuple(max(1, round(length * scale)) for length in mask.size)
                mask = mask.resize(size, NEAREST)
                tile = pad_mask(mask, cell_size, connect_edges)
        else:
            missing.append(index)
            continue
        atlas_alpha.paste(tile, (index % GRID_SIZE * cell_size, index // GRID_SIZE * cell_size))

    atlas = Image.new("RGBA", atlas_alpha.size, "white")
    atlas.putalpha(atlas_alpha)
    return atlas, missing


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("font", type=Path, help="input TrueType or OpenType font")
    parser.add_argument("output", type=Path, help="output PNG path")
    parser.add_argument(
        "--font-size",
        type=positive_int,
        default=DEFAULT_FONT_SIZE,
        help="rasterization size in pixels; use the native size for bitmap fonts (default: %(default)s)",
    )
    parser.add_argument(
        "--cell-size",
        type=positive_int,
        default=DEFAULT_CELL_SIZE,
        help="output tile width and height in pixels (default: %(default)s)",
    )
    parser.add_argument(
        "--scale",
        type=positive_int,
        help="integer nearest-neighbor enlargement factor (default: fit the cell)",
    )
    args = parser.parse_args()

    if not args.font.is_file():
        parser.error(f"font file not found: {args.font}")
    if args.font.resolve() == args.output.resolve():
        parser.error("output must be different from the source font")
    try:
        font = ImageFont.truetype(str(args.font), args.font_size, layout_engine=ImageFont.Layout.BASIC)
    except OSError as error:
        parser.error(f"cannot load {args.font} at {args.font_size}px: {error}")
    try:
        atlas, missing = generate_atlas(font, args.cell_size, args.scale)
        atlas.save(args.output, format="PNG")
    except (OSError, ValueError) as error:
        parser.error(str(error))

    if missing:
        slots = ", ".join(f"0x{index:02X}" for index in missing)
        print(
            f"Warning: font does not supply these CP437 slots; left transparent: {slots}",
            file=sys.stderr,
        )
    print(f"Wrote {atlas.width}×{atlas.height} atlas to {args.output}")


if __name__ == "__main__":
    main()
