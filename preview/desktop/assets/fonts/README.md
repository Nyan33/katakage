# Bundled clock faces

The shell uses unmodified Inter Regular and Bold; the System clock uses Inter Regular. Round, Editorial, Handwritten, Poster and Mono are independently licensed SIL Open Font License 1.1 derivatives restricted to clock digits, colon and AM/PM. Every original license is included beside its file. The subset family names use “Katakage Clock …” rather than upstream branding. Pixel and LED are original geometry painted in clockface.rs. Font customizations never change text in ordinary documents.

| Choice | Source face | Supported controls |
| --- | --- | --- |
| System | [Inter](https://github.com/rsms/inter), Regular | fixed |
| Round | [Fredoka](https://github.com/google/fonts/tree/main/ofl/fredoka) | actual weight 300–700, actual width 75–125 |
| Editorial | [Fraunces](https://github.com/undercasetype/Fraunces), two static instances | Regular / Bold |
| Handwritten | [Caveat](https://github.com/google/fonts/tree/main/ofl/caveat) | actual weight 400–700 |
| Poster | [Bebas Neue](https://github.com/google/fonts/tree/main/ofl/bebasneue) | fixed |
| Mono | [DM Mono](https://github.com/google/fonts/tree/main/ofl/dmmono), Regular | fixed |
| Pixel / LED | Katakage | fixed |

To rebuild a subset from the exact licensed input, run `python3 preview/desktop/tools/clock_subset.py FACE ORIGINAL.ttf OFL.txt OUTPUT_DIRECTORY` with FontTools installed. All release-time rendering uses the committed files, offline. SHA-256 of the full font inputs used:

```text
Round          2ba02e68b152868aef9ba28e24b3648c7d457fe6f25c761f2c2c53fb61a73fc8
Editorial      9cede435056e96eb39ac587d57cc9509484d7fa18fbb0532f149f183af13b14d
EditorialBold  3404710f1fb8f8c147f2eb8e79c6f61439c06f462e853f0b104a69bf9cd02d65
Handwritten    0bdb6b660482d31531b3945849fba5916b3ef8695da7024a9e6b9ee3c4157988
Poster         830ea186acffc2316ed1a4e42319246ba3b46b04e33a211079249bf901193f04
Mono           f98ada968dc3b6b2c08d3f5caaf266977df0bfe0929372b93df5a06cf2ace450
```
