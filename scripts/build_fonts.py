#!/usr/bin/env python3
"""Build the font files of soos from the official Geist release.

Usage: PYTHONPATH=<folder with fontTools and brotli> scripts/build_fonts.py <source> <output>

<source> holds Geist-Regular.ttf, Geist-Medium.ttf and Geist[wght].woff2 of
https://github.com/vercel/geist-font, tag v1.10.0. A file that is not the official one is refused.
The letters are not redrawn: signs the interface never writes are left out, and digits all have the
same width, so a number that changes does not move. The same source gives the same bytes
(fontTools 4.69.1, brotli 1.2.1). The two TTF files go to `crates/gui/fonts/`; `Geist.woff2` goes to
`crates/remote/assets/` under the name `geist-<first 8 digits of its SHA-256>.woff2`.
Developer tool: nothing in a build or an installation runs it.
"""

import hashlib
import io
import pathlib
import sys

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

OFFICIAL = {
    "Geist-Regular.ttf": "85a1c6b18a6b0a06dfe9fd4f6d6a5d4979f74ec861eaef4bc7868b5492b8a117",
    "Geist-Medium.ttf": "3a3b36f0d0b981f4857f7f00eeef4a5ee123605575d362ab31ee7c19e3d11f2f",
    "Geist[wght].woff2": "2ffebe993e969069a9789d15164b7715d42491b5835516c5e3b935d5f81b05f1",
}
# Latin letters with their accents, and the signs of the two interfaces.
SIGNS = (
    "U+0020-007E,U+00A0-017F,U+0218-021B,U+1E9E,U+2009,U+2010-2015,U+2018-201E,U+2020-2022,U+2026,"
    "U+202F,U+2030,U+2032-2033,U+2039-203A,U+20AC,U+2122,U+2190-2193,U+2212,U+2248,U+2260,"
    "U+2264-2265"
)


def equal_digits(font):
    """Give every digit its form of the `tnum` feature, whatever the text asks for."""
    table = font["GSUB"].table
    swaps = {}
    for record in table.FeatureList.FeatureRecord:
        if record.FeatureTag == "tnum":
            for index in record.Feature.LookupListIndex:
                for rule in table.LookupList.Lookup[index].SubTable:
                    swaps.update(getattr(rule, "ExtSubTable", rule).mapping)
    # Two tables may share one map: an object that was already changed is left alone.
    for characters in {id(t.cmap): t.cmap for t in font["cmap"].tables if t.isUnicode()}.values():
        for digit in map(ord, "0123456789"):
            characters[digit] = swaps[characters[digit]]
    names = font.getBestCmap()
    assert len({font["hmtx"][names[ord(d)]][0] for d in "0123456789"}) == 1


def build(source, output, weights=None):
    data = source.read_bytes()
    if hashlib.sha256(data).hexdigest() != OFFICIAL[source.name]:
        sys.exit(f"{source.name} is not the official file")
    font = TTFont(source, recalcTimestamp=False)
    if weights:
        # Read again: the subsetter needs the tables complete, not as the instancer leaves them.
        limited = io.BytesIO()
        instancer.instantiateVariableFont(font, {"wght": weights}).save(limited)
        font = TTFont(limited, recalcTimestamp=False)
    equal_digits(font)
    options = subset.Options()
    options.layout_features = ["kern", "mark", "ccmp", "locl"]
    options.name_IDs = [0, 1, 2, 3, 4, 5, 6, 13, 14]
    options.hinting = weights is None
    options.flavor = "woff2" if output.suffix == ".woff2" else None
    options.recalc_timestamp = False
    cut = subset.Subsetter(options)
    cut.populate(unicodes=subset.parse_unicodes(SIGNS))
    cut.subset(font)
    subset.save_font(font, output, options)
    print(output, output.stat().st_size, hashlib.sha256(output.read_bytes()).hexdigest())


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    source, output = map(pathlib.Path, sys.argv[1:])
    build(source / "Geist-Regular.ttf", output / "Geist-Regular.ttf")
    build(source / "Geist-Medium.ttf", output / "Geist-Medium.ttf")
    build(source / "Geist[wght].woff2", output / "Geist.woff2", (400, 600))


if __name__ == "__main__":
    main()
