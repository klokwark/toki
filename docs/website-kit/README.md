# Euphonia website kit

`euphonia-website-kit.zip`: everything to build the new Euphonia website / hub (Euphonia was
called Toki until 0.4.4; the new API and domain follow, until then the API here is tokigame.com's).

- `KIT.md`: the guide (the same as `docs/WEBSITE_KIT.md`). The design to build is the light
  Shazam-style hub (section 2) in the Euphonia brand colours (section 1).
- `screenshots/`: 23 screenshots of the game at 1920×1080 PNG, plus 1280 px JPG for the web, and
  Definite's cover art.
- `brand/`: the Euphonia brand kit (logos, marks, app icons, favicons, social images; its
  README.md lists everything) and `brand/game-fonts/` (the game's UI fonts).
- `api/`: the API (`openapi.yaml`, README), database (`schema.sql`, `seed.sql`), ghost format,
  and `mock/` with a small mock server (`node mock/serve.mjs`).

The API part is also in the repo, unzipped, under `docs/api/`; the guide is `docs/WEBSITE_KIT.md`;
the brand kit is `branding/euphonia/`.
