# Guarantees: headphones

| Guarantee | Tests |
|---|---|
| A sound from the front does not change, and the nearer ear hears any sound with no delay | `a_sound_from_the_front_does_not_change`, `the_farther_ear_hears_later_and_only_high_tones_much_duller` |
| The same direction, bit by bit, on every system and in WebAssembly | `a_head_has_the_same_bits_everywhere`, run on every system and by the browser job of `ci-platforms` |
| 256 sounds at once neither clip nor ask for memory in the sound thread | `many_sounds_in_headphones_neither_clip_nor_ask_for_memory` |
| A loop that changes side does not click | `a_sound_that_changes_side_does_not_click` |
