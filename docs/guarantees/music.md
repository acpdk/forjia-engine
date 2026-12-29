# Guarantees: music

| Guarantee | Tests |
|---|---|
| A track replaces another in its time, with the same power all the way and without clicks | `a_track_replaces_another_evenly_in_its_time`, `changing_all_the_time_does_not_click` |
| A track starts again, or goes on where it was left when it says so | `a_track_starts_again_unless_it_resumes` |
| The layers of a track follow the tension and never lose the step | `layers_follow_the_tension_and_never_lose_the_step`, `a_layer_of_another_length_is_reported_with_the_length_it_needs` |
| The game starts with the music its rules want, and music without a file is silent and said | `the_first_music_is_heard_at_once_and_an_unknown_one_is_silent`, `the_rules_choose_the_music_and_listen_says_what_is_missing` |
| A browser is only told of the music when it changes, and mixes it the same bit by bit | `music_is_only_told_when_it_changes`, `a_far_mix_is_the_same_bit_by_bit` |
