# Third-party notices

Trader’s original code is available under the [MIT License](LICENSE). Third-party materials retain their own licenses.

## Fonts and CP437 atlases

Font adaptations © 2020 VileR, from [The Ultimate Oldschool PC Font Pack v2.2](https://int10h.org/oldschool-pc-fonts/), licensed under [Creative Commons Attribution-ShareAlike 4.0 International](https://creativecommons.org/licenses/by-sa/4.0/). See [VileR’s licensing notes](https://int10h.org/oldschool-pc-fonts/readme/#legal_stuff) and the [full license text](assets/fonts/font_LICENSE.TXT).

The following TrueType fonts in `assets/fonts/` are unmodified:

- `Ac437_IBM_BIOS.ttf`
- `Ac437_IBM_VGA_8x16.ttf`

Trader converted the following CP437 bitmap fonts to transparent PNG atlases. The conversion resizes and arranges glyphs in 20×20 tiles, extends line art to tile edges, and uses a solid full-block tile. The resulting atlases are distributed under **CC BY-SA 4.0**.

| Atlas in `assets/fonts/` | Source in the v2.2 font pack |
| --- | --- |
| `Bm437_Amstrad_PC.png` | `Bm437_Amstrad_PC.otb` |
| `Bm437_IBM_BIOS.png` | `Bm437_IBM_BIOS.otb` |
| `Bm437_IBM_CGAthin.png` | `Bm437_IBM_CGAthin.otb` |
| `Bm437_IBM_VGA_8x16-2x.png` | `Bm437_IBM_VGA_8x16-2x.otb` |
| `Bm437_Verite_8x8.png` | `Bm437_Verite_8x8.otb` |
| `Bm437_Wyse700a.png` | `Bm437_Wyse700a.otb` |

## Rust Roguelike Tutorial

Trader includes code adapted from Herbert Wolverson’s [Rust Roguelike Tutorial](https://github.com/amethyst/rustrogueliketutorial). The tutorial code’s [MIT notice](https://github.com/amethyst/rustrogueliketutorial/blob/master/LICENSE) follows:

```text
Copyright 2019 Herbert Wolverson (DBA Bracket Productions)

Permission is hereby granted, free of charge, to any person obtaining a copy of this software
and associated documentation files (the "Software"), to deal in the Software without restriction,
including without limitation the rights to use, copy, modify, merge, publish, distribute,
sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or
substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING
BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## Rust dependencies

Trader uses [Bevy](https://github.com/bevyengine/bevy), available under [MIT](https://github.com/bevyengine/bevy/blob/v0.20.1/LICENSE-MIT) or [Apache-2.0](https://github.com/bevyengine/bevy/blob/v0.20.1/LICENSE-APACHE). The [`Cargo.lock`](Cargo.lock) records resolved dependencies; their packages carry their own license terms and notices.

Builds that include `option-ext` 0.2.0 include code licensed under the [Mozilla Public License 2.0](https://www.mozilla.org/MPL/2.0/). The corresponding source is available in the [published crate archive](https://static.crates.io/crates/option-ext/option-ext-0.2.0.crate).

Include this notice, Trader’s `LICENSE`, the font license, and the applicable dependency license texts and notices in binary distributions. The dependency notices should be collected for the target and features used for each build.
