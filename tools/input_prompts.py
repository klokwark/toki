#!/usr/bin/env python3
"""Copy the button and key glyphs Toki uses from Kenney's Input Prompts pack into assets/prompts/.

The pack is CC0 (https://kenney.nl/assets/input-prompts; also on OpenGameArt as
"Input Prompts" by Kenney). Unzip it somewhere, then:

    python3 tools/input_prompts.py <unzipped pack folder> assets/prompts

Files are copied unchanged from the 128 px "Double" folders; every glyph sits in the same
96 px box in the middle of its tile, which src/prompts.rs relies on.
"""

import shutil
import sys
from pathlib import Path

PADS = {
    "Xbox Series": [
        "xbox_button_color_a", "xbox_button_color_b", "xbox_button_color_x", "xbox_button_color_y",
        "xbox_lb", "xbox_rb", "xbox_lt", "xbox_rt", "xbox_button_view", "xbox_button_menu",
        "xbox_dpad", "xbox_dpad_vertical", "xbox_dpad_horizontal", "xbox_ls", "xbox_rs",
    ],
    "Nintendo Switch": [
        "switch_button_a", "switch_button_b", "switch_button_x", "switch_button_y",
        "switch_button_l", "switch_button_r", "switch_button_zl", "switch_button_zr",
        "switch_button_minus", "switch_button_plus",
        "switch_dpad", "switch_dpad_vertical", "switch_dpad_horizontal",
        "switch_stick_l_press", "switch_stick_r_press",
    ],
    "Steam Deck": [
        "steamdeck_button_a", "steamdeck_button_b", "steamdeck_button_x", "steamdeck_button_y",
        "steamdeck_button_l1", "steamdeck_button_r1", "steamdeck_button_l2", "steamdeck_button_r2",
        "steamdeck_button_view", "steamdeck_button_options",
        "steamdeck_dpad", "steamdeck_dpad_vertical", "steamdeck_dpad_horizontal",
        "steamdeck_stick_l_press", "steamdeck_stick_r_press",
    ],
}

KEYS = (
    [f"keyboard_{c}" for c in "abcdefghijklmnopqrstuvwxyz0123456789"]
    + [f"keyboard_f{i}" for i in range(1, 13)]
    + [
        "keyboard_escape", "keyboard_return", "keyboard_tab_icon", "keyboard_space_icon",
        "keyboard_shift_icon", "keyboard_backspace_icon", "keyboard_capslock_icon",
        "keyboard_ctrl", "keyboard_alt", "keyboard_command", "keyboard_delete", "keyboard_any",
        "keyboard_arrow_up", "keyboard_arrow_down", "keyboard_arrow_left", "keyboard_arrow_right",
        "keyboard_slash_forward", "keyboard_slash_back", "keyboard_minus", "keyboard_plus",
        "keyboard_equals", "keyboard_comma", "keyboard_period", "keyboard_semicolon",
        "keyboard_colon", "keyboard_apostrophe", "keyboard_bracket_open", "keyboard_bracket_close",
        "keyboard_bracket_less", "keyboard_bracket_greater", "keyboard_tilde", "keyboard_question",
        "keyboard_exclamation", "keyboard_asterisk", "keyboard_underscore", "keyboard_caret",
    ]
)


def main() -> None:
    src, dst = Path(sys.argv[1]), Path(sys.argv[2])
    dst.mkdir(parents=True, exist_ok=True)
    jobs = [(src / folder / "Double" / f"{n}.png", dst / f"{n}.png") for folder, names in PADS.items() for n in names]
    # Keys: the outline style (tinted to the UI colour when drawn).
    jobs += [(src / "Keyboard & Mouse" / "Double" / f"{n}_outline.png", dst / f"{n}.png") for n in KEYS]
    for a, b in jobs:
        shutil.copyfile(a, b)
    shutil.copyfile(src / "License.txt", dst / "License.txt")
    print(f"{len(jobs)} glyphs -> {dst}")


if __name__ == "__main__":
    main()
