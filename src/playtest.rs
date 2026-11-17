//! Playtest builds (`--features playtest`, the "build" workflow only — never a release):
//! songs that aren't on the song server yet ship inside the binary and are written into the
//! player's song folder on launch.

#[cfg(feature = "playtest")]
const SONGS: &[(&str, &[(&str, &[u8])])] = &[(
    "south-arcade-splitscreen",
    &[
        ("song.json", include_bytes!("../songs/south-arcade-splitscreen/song.json")),
        ("easy.json", include_bytes!("../songs/south-arcade-splitscreen/easy.json")),
        ("normal.json", include_bytes!("../songs/south-arcade-splitscreen/normal.json")),
        ("hard.json", include_bytes!("../songs/south-arcade-splitscreen/hard.json")),
        ("expert.json", include_bytes!("../songs/south-arcade-splitscreen/expert.json")),
        ("ultra.json", include_bytes!("../songs/south-arcade-splitscreen/ultra.json")),
        ("show.json", include_bytes!("../songs/south-arcade-splitscreen/show.json")),
        ("lyrics.txt", include_bytes!("../songs/south-arcade-splitscreen/lyrics.txt")),
        ("lyrics.words.json", include_bytes!("../songs/south-arcade-splitscreen/lyrics.words.json")),
        ("audio.mp3", include_bytes!("../playtest/south-arcade-splitscreen/audio.mp3")),
        ("cover.png", include_bytes!("../playtest/south-arcade-splitscreen/cover.png")),
        ("loop.ogg", include_bytes!("../playtest/south-arcade-splitscreen/loop.ogg")),
    ],
)];

/// Write the embedded songs into the user's song folder (only files that differ).
#[cfg(feature = "playtest")]
pub fn install() {
    let root = crate::song::data_dir().join("songs");
    for (id, files) in SONGS {
        let dir = root.join(id);
        if std::fs::create_dir_all(&dir).is_err() {
            continue;
        }
        for (name, bytes) in *files {
            let p = dir.join(name);
            if std::fs::read(&p).map(|b| b == *bytes).unwrap_or(false) {
                continue;
            }
            if let Err(e) = std::fs::write(&p, bytes) {
                elog!("[playtest] {id}/{name}: {e}");
            }
        }
    }
}

#[cfg(not(feature = "playtest"))]
pub fn install() {}
