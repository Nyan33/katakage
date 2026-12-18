# Bundled HTML text faces

The independent local document renderer uses unmodified DejaVu 2.37 fonts,
distributed under [the existing Bitstream Vera/DejaVu terms](FONT-LICENSE.txt).
These are copies from Debian's DejaVu 2.37 package; they decode entirely locally
and do not alter the Slint interface font or the new-tab clock.

| HTML family | Binary | SHA-256 |
| --- | --- | --- |
| sans-serif (default) | dejavu-sans-2.37.ttf | 57f73e11f51999432bf7ab22ce55b6f945d5eca1bf824404cfa9ec2e3718c84e |
| serif | dejavu-serif-2.37.ttf | 8cb29f7db250ebb2551a6ce2c1e0bfd5a0eb520e9e233370db0493e82e1f36f7 |
| monospace | dejavu-mono-2.37.ttf | 54bf827eb99404e8f430c330ad30f063334f637eba0109b6a18d4f566a8e9dd8 |
| sans-serif (bold) | dejavu-sans-bold-2.37.ttf | a4c5bc453ca281d90ea079e596da7ae0dfeb5777497c29ec254e76d97ff6f890 |
| serif (bold) | dejavu-serif-bold-2.37.ttf | aac3f559445d23f0f567a243f91f3f6ad6cb4b5cafa1521a3479fffe0637f0bd |
| monospace (bold) | dejavu-mono-bold-2.37.ttf | 0d3c03d1b667192f91223660a3163325cf83132662fe4d9f7d6e596bf7a995c2 |

Weight picks one of the two real bundled outlines; the Japanese fixture face
has no bundled bold and remains readable at its real regular weight.

The pre-existing regular sans-serif printable-ASCII atlas is unchanged.
The Japanese fallback is separately documented in [KatakageLocalJapanese.md](KatakageLocalJapanese.md).
