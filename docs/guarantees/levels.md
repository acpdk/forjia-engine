# Guarantees: levels

| Guarantee | Tests |
|---|---|
| The next levels load in one thread while the present one is played, and those that can no longer come leave the memory | `the_next_levels_load_while_the_present_one_is_played`, `work_in_the_background_has_one_thread_until_it_is_urgent` |
| What the processor does with the models of a level that was loaded ahead is not done again by the thread that draws | `what_was_prepared_ahead_is_not_done_again_by_who_draws` |
| What a level says that it may show makes no pipeline when it comes, and nobody sees how it is prepared | `what_a_level_may_show_makes_nothing_when_it_comes`, `every_slow_thing_has_the_name_that_a_scene_uses` |
| The shaders of a level leave out the lamps, shadows of the sun, rooms, fog and mirrors that it does not say, and one that comes anyway is drawn the same as if they had all | `what_a_level_did_not_say_that_it_may_show_is_drawn_the_same_when_it_comes` |
| A play says what the rules made appear without the scene saying so | `says_what_the_rules_made_appear_without_the_scene_saying_so` |
| What goes wrong in a thread that helps to load is told as if there was only one | `what_goes_wrong_in_another_thread_is_told_to_who_asked` |
| A level entered before it is ready is waited for, with every core | `a_level_entered_while_it_loads_is_waited_for` |
