//! UI icons: Kenney's "Game Icons" (CC0), white PNGs embedded in the binary and tinted when
//! drawn. See assets/icons/README.md.

use std::cell::RefCell;
use std::collections::HashMap;

use macroquad::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Down,
    Up,
    Cross,
    Check,
    Plus,
    Minus,
    Trash,
    Search,
    Trophy,
    Board,
    Friends,
    Player,
    Left,
    Right,
    MusicOn,
    MusicOff,
    Lock,
    Star,
}

fn bytes(i: Icon) -> &'static [u8] {
    match i {
        Icon::Down => include_bytes!("../assets/icons/down.png"),
        Icon::Up => include_bytes!("../assets/icons/up.png"),
        Icon::Cross => include_bytes!("../assets/icons/cross.png"),
        Icon::Check => include_bytes!("../assets/icons/checkmark.png"),
        Icon::Plus => include_bytes!("../assets/icons/plus.png"),
        Icon::Minus => include_bytes!("../assets/icons/minus.png"),
        Icon::Trash => include_bytes!("../assets/icons/trashcan.png"),
        Icon::Search => include_bytes!("../assets/icons/zoom.png"),
        Icon::Trophy => include_bytes!("../assets/icons/trophy.png"),
        Icon::Board => include_bytes!("../assets/icons/leaderboardsComplex.png"),
        Icon::Friends => include_bytes!("../assets/icons/multiplayer.png"),
        Icon::Player => include_bytes!("../assets/icons/singleplayer.png"),
        Icon::Left => include_bytes!("../assets/icons/left.png"),
        Icon::Right => include_bytes!("../assets/icons/right.png"),
        Icon::MusicOn => include_bytes!("../assets/icons/musicOn.png"),
        Icon::MusicOff => include_bytes!("../assets/icons/musicOff.png"),
        Icon::Lock => include_bytes!("../assets/icons/locked.png"),
        Icon::Star => include_bytes!("../assets/icons/star.png"),
    }
}

thread_local! {
    static CACHE: RefCell<HashMap<Icon, Texture2D>> = RefCell::new(HashMap::new());
}

fn texture(i: Icon) -> Texture2D {
    CACHE.with(|c| {
        c.borrow_mut()
            .entry(i)
            .or_insert_with(|| {
                let t = Texture2D::from_file_with_format(bytes(i), Some(ImageFormat::Png));
                t.set_filter(FilterMode::Linear);
                t
            })
            .clone()
    })
}

/// Draw `i` centred on `c`, `size` px square, tinted `color`.
pub fn draw(i: Icon, c: Vec2, size: f32, color: Color) {
    if color.a <= 0.003 || size <= 0.0 {
        return;
    }
    let t = texture(i);
    draw_texture_ex(&t, c.x - size / 2.0, c.y - size / 2.0, color, DrawTextureParams { dest_size: Some(vec2(size, size)), ..Default::default() });
}

#[cfg(test)]
mod tests {
    #[test]
    fn icons_are_square_pngs() {
        for i in [super::Icon::Down, super::Icon::Cross, super::Icon::Board, super::Icon::Star] {
            let img = image::load_from_memory(super::bytes(i)).unwrap();
            assert_eq!((img.width(), img.height()), (100, 100), "{i:?}");
        }
    }
}
