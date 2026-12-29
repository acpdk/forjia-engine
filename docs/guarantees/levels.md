# Guarantees: levels

| Guarantee | Tests |
|---|---|
| The next levels load in one thread while the present one is played, and those that can no longer come leave the memory | `the_next_levels_load_while_the_present_one_is_played`, `work_in_the_background_has_one_thread_until_it_is_urgent` |
| A level entered before it is ready is waited for, with every core | `a_level_entered_while_it_loads_is_waited_for` |
