"""Rebuild the embedded Rafu CJK fallback with fonttools 4.61.1.

Input from Debian fonts-noto-cjk 1:20240730+repack1-1. The SC face of
Noto Sans CJK Regular 2.004 is under the SIL Open Font License 1.1.
The release build uses the checked-in result and needs no font tools.
"""

from hashlib import sha256
from pathlib import Path
import sys

from fontTools import subset
from fontTools.ttLib import TTFont


def make(source):
    if sha256(source.read_bytes()).hexdigest() != (
        "b76b0433203017ca80401b2ee0dd69350349871c4b19d504c34dbdd80541690a"
    ):
        raise ValueError("Expected NotoSansCJK-Regular.ttc from fonts-noto-cjk 1:20240730+repack1-1")

    font = TTFont(source, fontNumber=2, recalcTimestamp=False)
    options = subset.Options()
    options.hinting = False
    options.layout_features = []
    options.name_IDs = [0, 1, 2, 3, 4, 5, 6, 8, 9, 13, 14]
    options.drop_tables += ["BASE", "GDEF", "GPOS", "GSUB", "VORG", "vhea", "vmtx"]
    subsetter = subset.Subsetter(options=options)
    subsetter.populate(unicodes=[
        c for c in font.getBestCmap()
        if 0x2E80 <= c <= 0x9FFF or 0xAC00 <= c <= 0xD7AF
        or 0xF900 <= c <= 0xFAFF or 0xFF00 <= c <= 0xFFEF
    ])
    subsetter.subset(font)
    for key, value in {
        1: "Rafu CJK",
        3: "RafuCJK-Regular-2.004",
        4: "Rafu CJK Regular",
        6: "RafuCJK-Regular",
    }.items():
        font["name"].setName(value, key, 3, 1, 0x409)
    cff = font["CFF "].cff
    cff.fontNames[0] = "RafuCJK-Regular"
    top = cff.topDictIndex[0]
    top.FullName = "Rafu CJK Regular"
    top.FamilyName = "Rafu CJK"
    for descriptor in top.FDArray:
        descriptor.FontName = "RafuCJK-Regular-" + descriptor.FontName.split("-")[-1]
    font.save(Path(__file__).resolve().parents[1] / "assets" / "RafuCJK.otf")


if __name__ == "__main__":
    make(Path(sys.argv[1]))
