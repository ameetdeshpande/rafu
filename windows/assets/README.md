# Rafu CJK fallback

The Windows application uses proportional and monospace text. egui searches
the font list for each family. A Windows language pack alone cannot add
glyphs to either list. Both families use the same embedded fallback after
the existing fonts. The executable borrows the font bytes and rasterizes
glyphs as needed.

The [font license](RafuCJK-OFL.txt) applies to the modified font. It ships
in the portable package under `licenses`. The subset uses the SC face of
Noto Sans CJK Regular 2.004. It covers 40,658 code points from CJK radicals,
kana, ideographs, Hangul syllables, compatibility and width variants.
Rare characters outside that set still depend on the other fonts.

To regenerate the font, use Debian's `fonts-noto-cjk` package
`1:20240730+repack1-1` and fonttools 4.61.1. Run these commands from
the Windows crate directory. Normal builds require no font tools.

```sh
python3 tools/subset_cjk.py /usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc
cargo test --locked --release view::fonts
```

The tests check glyph pixels at 100% and 200% scale. Both files have edits
in memory when the test saves 作.txt. Verify that 工.txt stays unchanged.
