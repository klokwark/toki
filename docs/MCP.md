# Claude in the Studio (MCP)

Dev machines only (a debug build, `TOKI_DEV=1`, or an empty `dev-console` file in Euphonia's data
folder). Euphonia runs an MCP server that lets Claude Code or Claude Desktop build levels in the
Studio: balls, timing, sections, visuals (the level document), lyrics, song details, with
screenshots of the live preview to check its work. Code: `src/mcp/` (server, protocol, tool
definitions, reference) and `src/scenes/studio/claude.rs` (the tools run against the open level,
and the Claude menu).

## Connect

In the Studio: **Claude → MCP server** (it stays on across restarts), then either

* **Claude → Copy the Claude Code setup command** and run it once in a terminal
  (`claude mcp add --scope user euphonia -- "<path to Euphonia>" --mcp`), or
* **Claude → Set up Claude Desktop** (adds `mcpServers.euphonia` and removes an old `mcpServers.toki` to `claude_desktop_config.json`,
  keeping a `.bak`), then restart Claude Desktop.

Both start `Euphonia --mcp`, a stdio bridge that finds the running game through
`<data dir>/mcp.json` (port and a token made once; the token never goes into a client's
config). Without a running game the bridge still lists the tools and says how to start it.
Direct HTTP also works: `POST http://127.0.0.1:<port>/mcp` with `Authorization: Bearer <token>`
(MCP Streamable HTTP, JSON answers).

**Claude → Let Claude edit** off makes it read-only. **Connection and activity** shows the
server, the last client and recent calls.

## What Claude can do

`status`, `list_songs`, `open_song`, `import_song`; `get_reference` (exact JSON
shapes and ranges, built from the game's own tables), `get_level`, `get_balls`, `get_analysis`
(beats, bars, sections, kicks, snares, energy / bass / mids / highs / pitch curves),
`validate`, `stats`, `screenshot` (what a player sees at a time), `list_commands`;
`edit_balls`, `select`, `run_command` (any Studio command), `set_timing`, `edit_show`,
`edit_visuals` (layers, camera / lane / stage / post tracks and keys, modulators, triggers,
lyric style), `patch_level` (JSON Patch on the whole level), `set_lyrics`, `transcribe` +
`transcription_status` (the bundled Whisper), `set_song_info`, `add_asset` (pictures for image
layers); `transport`, `set_view`, `play_test`, `history`, `save`, `revert`, `export_toki`.
Resources: this format reference, docs/LEVEL_V2.md, docs/STUDIO.md and a finished level
document as an example. Prompts: build a whole level, chart a section, make an easier chart,
review the level.

Claude's tools only answer while the Studio or the Song Builder is open (never during a song or in
the menus).

Every change is one undo step named "Claude: …" and shows in the Studio at once; nothing is
written to the song folder until `save` (song details and added pictures are written right
away).
