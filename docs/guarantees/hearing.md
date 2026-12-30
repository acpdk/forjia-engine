# Guarantees: how the mix is heard

| Guarantee | Tests |
|---|---|
| A loud low tone gets quieter without getting others | `a_mix_that_is_too_loud_gets_no_new_tones`, `music_that_is_too_loud_gets_no_new_tones_either` |
| A loop at another speed keeps only its own tones | `another_speed_adds_no_tones` |
| What is far loses its high tones, and what is behind something solid all but the low ones, only when the game asks for it | `air_takes_the_high_tones_of_what_is_far`, `a_wall_leaves_the_low_tones`, `a_sound_only_loses_on_the_way_what_the_game_asks_for`, `a_wall_muffles_what_is_behind_it_and_the_answer_says_that_it_is_lost` |
| The music gives way only in the tones, and only while, an effect needs it | `the_music_gives_way_only_where_and_when_an_effect_needs_it` |
| `listen` measures loudness as the standard says | `a_mix_is_as_loud_as_a_studio_would_measure` |
| `listen` says which events nobody notices and which recordings are damaged | `a_sound_is_covered_by_a_louder_one_in_its_tones`, `what_is_covered_says_when_and_how_much_is_missing`, `a_bad_recording_is_told_with_its_place` |
