# Fonts

All fonts are under the SIL Open Font License 1.1 (the licence of each is next to it, `OFL-*.txt`,
or `OFL.txt` in its folder) and come from the Google Fonts repository
(`github.com/google/fonts`, folder `ofl/<family>`). They are embedded in the binary
(`src/gfx/mod.rs`, `font_files`).

## UI faces

| File | Family | Used for |
|---|---|---|
| `ChakraPetch-Medium/SemiBold/Bold.ttf` | Chakra Petch | UI text (`F::Ui`, `UiSemi`, `UiBold`) |
| `Kanit-BlackItalic.ttf`, `Kanit-ExtraBoldItalic.ttf` | Kanit | headings, buttons, big numbers (`F::Hero`, `HeroB`) |
| `ShareTechMono-Regular.ttf` | Share Tech Mono | numbers (`F::Mono`) |

## Fallback faces

These fonts cover Latin (Chakra Petch and Kanit also Thai and Vietnamese, Share Tech Mono only
basic Latin). Text is drawn character by character in the first face that has the character
(`src/gfx/draw.rs`, "faces and fallbacks"), so every language and any mix of scripts renders:

| File | Family (source) | Stands in for | Covers |
|---|---|---|---|
| `Exo2-Medium/SemiBold/Bold.ttf` | Exo 2 (`ofl/exo2`, `Exo2[wght].ttf`, weights 500, 600, 700) | Chakra Petch | Cyrillic, extended Latin |
| `Exo2-BlackItalic.ttf`, `Exo2-ExtraBoldItalic.ttf` | Exo 2 (`ofl/exo2`, `Exo2-Italic[wght].ttf`, weights 900, 800) | Kanit | Cyrillic |
| `JetBrainsMono-Regular.ttf` | JetBrains Mono (`ofl/jetbrainsmono`, `JetBrainsMono[wght].ttf`, weight 400) | Share Tech Mono | Cyrillic, Polish, Turkish |
| `MPLUS1p-Medium.ttf`, `MPLUS1p-Bold.ttf` | M PLUS 1p (`ofl/mplus1p`, as published) | Chakra Petch, Share Tech Mono | Japanese |
| `DelaGothicOne-Regular.ttf` | Dela Gothic One (`ofl/delagothicone`, as published) | Kanit | Japanese headings |

Exo 2 and JetBrains Mono are published as variable fonts; the game's rasterizer draws only a
variable font's default instance, so the weights above are static instances made with
fontTools:

```bash
fonttools varLib.instancer "Exo2[wght].ttf" wght=600 --update-name-table -o Exo2-SemiBold.ttf
```

The Japanese faces are large (1.8 and 2.5 MB, about 9,000 glyphs each) and are only loaded the
first time Japanese is drawn. M PLUS 1p has the kanji of JIS levels 1 and most of level 2;
Dela Gothic One fills in the rarer ones it lacks.
