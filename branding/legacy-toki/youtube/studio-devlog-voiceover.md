# Toki Studio: longform video voiceover

**Length:** about 6:45 at a natural YouTube pace of 155 words a minute (about 1,050 words of
voiceover; the timestamps assume that pace).
**Tone:** a solo dev showing something they're proud of. Talk like you'd explain it to a
friend sitting next to you, not like an ad.
**Footage:** the Studio demo recording (`toki --record` with `TOKI_REC_STUDIO=1`) covers most of the
middle section. Record extra screen captures for the shots marked *(capture)*.

Lines in **[brackets]** are what's on screen. Everything else is spoken.

---

## 0:00 · Cold open

**[Black. One ball flies down the lane and lands right on the beat. The screen kicks.]**

Every ball in this level was placed by hand. Where it launches, how it curves, how fast it
flies, when the camera punches in. And I made all of it inside the game itself.

**[Pull back from the game frame to show the whole Studio around it.]**

This is Toki Studio, the level editor I just rebuilt from scratch. I want to show you what it
can do, and how I ended up putting something like Unity and After Effects inside a rhythm
game.

## 0:30 · What Toki is

**[Gameplay montage: several songs, each with its own look.]**

Quick context if you're new. Toki is a rhythm game. Balls fly down a lane toward you, and you
hit them on the beat with a paddle. There are taps, smashes, chains, slides, spikes, prisms that
split apart, and comets. Five difficulties, from Easy all the way to Ultra. And every song gets
its own world, with its own colours, camera moves and lighting. Sometimes the lane flips upside
down.

**[The old editor, briefly. *(capture)* if you still have it.]**

And that's the problem. A level isn't just a list of notes anymore. It's a chart, a light show,
a camera, lyrics and effects, all synced to the music. My old editor could put balls on a
timeline, and that was about it. Everything else meant editing files by hand, restarting the
game and hoping.

## 1:15 · The real game, live

**[The Studio opens. Scrub the timeline, and the game view follows.]**

So the first rule for the new Studio was simple: what you see is the actual game. The middle of
the screen isn't a mock-up. It's the real renderer, with the same shaders and the same show,
drawn into a window and kept in sync with every edit. Scrub the timeline and the whole level
moves with you.

**[Switch Game → Top → Side.]**

When you need to think in space, there's a top view: the lane from above, with every ball's
flight path drawn exactly the way the game will fly it. And there's a side view for height and
timing.

## 2:00 · Click a ball, set its path

**[Click a ball in the game view. Handles appear: FROM, CURVE, SWING, LAND.]**

This is the part I'm most excited about. You can click any ball right in the game view and
grab it. Drag it across the lane to change where it lands. Switch to the Path tool and you get
handles: where it launches from the far wall, how much it curves, an S-shaped swing, and how
high it lobs. You can even bounce it off a side wall.

**[Speed tool: drag a ball up. The readout shows its flight time.]**

The Speed tool does what it says. Drag a ball up and it flies faster and shows up later. Drag
it down and it floats in slowly. The landing never moves, so it's always on the beat. You're
only changing how it gets there.

And it's all part of the level format, so old levels still play exactly like before.

## 2:50 · The timeline and the tools

**[The timeline: waveform, drum track, sections, balls with their real sprites, lyrics.]**

Down at the bottom is the timeline. There's the waveform, and a drum track that finds the
kicks and snares so you can snap to them. Then the song's sections, the balls themselves with
their real sprites, the lyrics, and every animation track.

**[The toolbar. Go through the tools quickly.]**

There are nine tools, each on a single key: Select, Draw, Path, Speed, Erase, a Knife that cuts
slides in two, Stretch to squeeze or spread a selection in time, Hand to move around, and my
favourite, the Pattern brush.

**[Pattern brush: drag across a few bars and a spiral of balls appears.]**

Drag it across a few bars and it fills them with a pattern, locked to the grid. Streams,
stairs, zigzags, bursts, spirals. Then you just tweak it.

**[Open the Balls menu. Quantize, mirror, humanize.]**

On top of that there's a whole menu of transforms: quantize, snap to drum hits, mirror,
reverse, randomize, humanize, thin out the weakest beats, double up. You can copy a chart to
another difficulty, or build an easier chart from a harder one and clean it up by hand.

## 3:50 · Animation: the After Effects part

**[Select the camera. Press K. Keys appear. Open the graph editor.]**

Now for the After Effects part. The camera, the lane, the stage, the post effects and every
layer you add can be animated. Pick a property, set a key, move the playhead, set another.
Every key has an ease, from simple presets to your own bezier curve, and the graph editor shows
you the actual value curve so you can shape it by dragging.

**[In the game view: move, scale and rotate a text layer with the gizmos.]**

Layers can be text, pictures, shapes, particles, a spectrum or lasers. You move, scale and
rotate them right in the game view, with handles like any design tool.

**[A modulator chip on a property. It pulses with the kick.]**

And because this is a rhythm game, anything can listen to the music. A modulator makes a
property pulse with the kick, breathe with the bass, or follow the beat. Triggers fire effects
when a section starts, on a drum hit, on a sung word, or when you catch or miss a ball. That's
how the drops hit as hard as they do.

## 4:45 · Lyrics with Whisper

**[The Lyrics panel. Paste text, press TRANSCRIBE, and words fill the timeline.]**

Lyrics used to take me forever. Now there's a speech recognition model built into the game,
running offline on your own computer. Press Transcribe and it finds every word and when it's
sung. If you already have the lyrics, paste them in, as plain text or an LRC file, and the
words come out spelled exactly right. Then you can drag any word to fix its timing.

## 5:20 · The stuff that makes it usable

**[The History panel. Click back through the steps.]**

Then there's everything you never see in a trailer but would hate to live without. Every edit
is one named undo step, and you can jump to any point in the history. It autosaves every
minute. Ctrl+K opens a command palette with every action in the editor, and F1 shows every
shortcut.

**[The Validate panel. Press FIX ALL.]**

The Validate panel checks the level while you work: balls that are too fast to read, a ball in
the very first second, a ball landing while the lane is flipped. Most problems come with a Fix
button. And Stats shows the density and the mix of ball types for every difficulty, side by
side.

**[Press Enter. The play-test starts at the playhead.]**

When you think it's good, press Enter and you're playing it, starting right where the playhead
is, unsaved changes included.

## 6:00 · Levels and sharing

**[Fast cuts through the redesigned levels.]**

Every level that ships with the game got a new design, saved in the Studio's own format, each
with its own palette, shapes and camera work. So you can open any of them and pick it apart.
Levels pack into a single .toki file, so they're easy to share, and what you see in the editor
is exactly what plays.

## 6:25 · Outro

**[Back to the whole Studio. A slow push in.]**

Toki isn't out yet. I want it to be really good before anyone gets their hands on it. The
waitlist opens soon, and the link is in the description. If you'd make a level in this, tell me
in the comments what you'd make first. I read all of them.

Thanks for watching. See you on the lane.

---

## Notes for the edit

* Credit every song you show on screen and in the description the way its licence asks.
* If the waitlist link isn't live when you post, swap the outro line for "follow along, the
  waitlist is coming soon".
* The 66-second demo recording already shows: picking a ball in the game view, the path
  handles, the top and side views, the Speed tool, the Pattern brush, the command palette,
  keyframes, the graph editor, layers, Validate, Stats, the Lyrics panel and a play-test.
  Stretch those shots under the matching lines, and capture these separately: gameplay for the
  montage, the History panel, a modulator pulsing with the kick, a Whisper transcription
  finishing, and the old editor if you still have it.
