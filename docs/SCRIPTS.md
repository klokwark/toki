# Level scripts (Rust in `.toki` levels)

A level can carry a script: Rust compiled to WebAssembly (`script.wasm`) that draws the
level's decorations. The game runs it **only if both Euphonia script keys signed it**
(`script.sig`). Unsigned, wrongly signed or changed scripts don't run: the level plays
without its decorations.

## Safety

- **Signatures, not shared secrets.** The game holds two Ed25519 *public* keys
  (`src/script.rs`). Signing needs the two team secrets, which are never in the repo or the
  game: from each secret the signing key is derived (`seed = SHA-256("toki level script key v1\0"
  || secret)`). Someone who takes the game apart finds only the public keys, which can't sign.
- **What's signed:** `"toki-script-v1\0" + level id + "\0" + SHA-256(script.wasm)`, once per
  key. A script signed for one level doesn't run in another.
- **Sandbox:** wasmi (a WebAssembly interpreter, no JIT), no WASI: no files, no network, no
  clock but the song's. 20 million instructions of fuel per call (an endless loop stops and
  the script is switched off), 64 MB memory, 30 000 shapes per frame.

## Writing one

`level-scripts/` has the kit (`toki-script`) and an example. A script is a `cdylib` for
`wasm32-unknown-unknown` that exports any of:

| export | when |
|---|---|
| `init()` | once, when the level starts |
| `update()` | every frame |
| `draw_back()` | every frame: over the level's world, behind the court |
| `draw_lane()` | every frame: on the court, in its camera (rolls and flips with the lane) |
| `draw_front()` | every frame: over the court, under the balls and the HUD |
| `draw_over()` | every frame: like `draw_front`, but over the eclipse's darkness too (lyrics, titles) |
| `draw_ball(x, y, r, kind, fade, spin, rgba) -> i32` | per ball: return 1 to replace the game's ball, 0 to draw under it |

`draw_lane`, `draw_over`, `draw_ball`, `proj`, `paddle`, `quad_grad`, `text_rot` and `measure`
need Euphonia 0.4.5 or newer; an older game plays
the level without the script. `proj(x, y, z)` turns a court point (x across the lane -1..1, y up,
z away from the paddle line, balls start at z 3.3) into screen x, y and a scale. `paddle()` is
the paddle's lane x. `draw_ball` gets the ball's screen centre and radius, its kind (`TAP` 0,
`SMASH`, `CHAIN`, `SPIKE`, `SLIDE`, `CURVE`, `PRISM`, `COMET`, `ECLIPSE` 8), how far it has faded
in (0..1), its spin, and the colour the game would use.

It reads `time()`, `dt()`, `beat()`, `bpm()`, `kick()`, `snare()`, `energy()`, `bands()` /
`band(i)` (the spectrum), `width()` / `height()` (the virtual screen, y down), `combo()`,
`hit()` (a catch, 1 falling off), `difficulty()` (0 easy .. 4 ultra), `calm()` (REDUCE
FLASHING), and draws `rect`, `circle`, `ring`, `line`, `glow`, `quad`, `quad_grad` (a colour per corner), `text` (font 0 = UI,
1.. = display faces), `text_rot` (centred, turned by radians: for letter-by-letter type) and
`measure(text, size, font)` (its width, to lay type out yourself), with `additive(on)` for light. Colours are `0xRRGGBBAA`; `rgba(0xRRGGBB, a)`
helps. `log(text)` writes to the game's log.

## Build, sign, pack

```
cd level-scripts && cargo build --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/example.wasm ../songs/<level>/script.wasm
TOKI_SCRIPT_SECRETS_FILE=/path/to/secrets.txt toki --sign-script songs/<level>
toki --pack-levels out <level>
```

The secrets file holds the two secrets (base64), one per line, in order. `--sign-script`
checks they belong to the game's public keys and that the new signature verifies; it never
prints a secret. Re-sign after every change to `script.wasm`.
