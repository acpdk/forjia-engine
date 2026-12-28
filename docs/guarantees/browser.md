# Guarantees: games in a browser

| Guarantee | Tests |
|---|---|
| The examples give the same answer in a browser, physics included, and the same picture but for a few pixels at the edges; keys, fingers and sound work there | `the_example_inputs_win_with_the_recorded_result`, whose answers `ci-platforms` compares with those of Chrome |
| A key has the same name with SDL and in a browser | `the_names_are_those_of_sdl`, `a_key_of_a_browser_is_only_one` |
| A game reads its files in a browser as from a disk, with the same limits | `files_kept_in_memory_are_read_like_those_of_a_disk`, `a_file_above_the_limit_and_a_folder_are_refused` |
