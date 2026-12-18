# Katakage Local Japanese

This small deterministic fixture face is a renamed subset of Noto Sans CJK JP Regular 2.004, face 0 of `NotoSansCJK-Regular.ttc`. The original font supplied by the system had SHA-256 `b76b0433203017ca80401b2ee0dd69350349871c4b19d504c34dbdd80541690a`. Sources and original fonts: [Noto CJK](https://github.com/notofonts/noto-cjk), [SIL Open Font License 1.1](https://github.com/notofonts/noto-cjk/blob/main/Sans/LICENSE). Copyright 2014–2021 Adobe. The derived font remains under [its original SIL Open Font License 1.1](KatakageLocalJapanese-OFL.txt); the engine's own source license does not apply to it.

The subset includes printable ASCII, kana, Japanese punctuation and the most common letters in the project's fixtures. It is not a full Japanese/CJK font. The build does not need system fonts, Python or the full original TTC. On a host with a suitable Japanese system font, the engine can rasterize further characters from that face without redistributing it. Only a short list of OS font paths is checked; the process owner can explicitly set `KATAKAGE_JAPANESE_FONT` to a trusted installed font. The renderer does not accept a font path from page markup. A square marks glyphs absent from all available faces. To reproduce the embedded file from the original font using FontTools, run:

```sh
python3 tools/make_cjk_subset.py path/to/NotoSansCJK-Regular.ttc
```
