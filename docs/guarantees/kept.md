# Guarantees: what is kept on the disk

| Guarantee | Tests |
|---|---|
| What is read again of a model is, bit by bit, what would be worked out, and a damaged or cut file is worked out again (exception: E440) | `what_is_read_is_what_would_be_worked_out`, `numbers_of_any_size_are_read_as_they_were_written` |
| A model that changes never gets what was kept for the one before | `a_model_that_changes_has_another_mark` |
| A folder that cannot be written stops nothing, and the files used longest ago leave when all take too much | `what_is_kept_is_read_again_and_replaced`, `the_files_that_nobody_used_for_long_go_first` |
