# Guarantees: music

| Guarantee | Tests |
|---|---|
| The rules start and end tracks and change their volume without clicks, and one replaces another without a hole | `a_track_replaces_another_without_a_hole_or_a_click`, `a_track_that_is_no_longer_given_fades_out_and_starts_again`, `any_change_at_any_moment_does_not_click` |
| Tracks that start in the same tick stay in step | `tracks_that_start_together_stay_in_step_also_in_silence` |
| A browser is only told of the music when it changes, and mixes it the same bit by bit | `music_is_only_told_when_it_changes`, `a_far_mix_is_the_same_bit_by_bit` |
