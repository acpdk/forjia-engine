# Guarantees: echo

| Guarantee | Tests |
|---|---|
| An echo starts when sound had time to come back from the nearest wall, and lasts within 40% of what the size and the walls of the room say (Sabine's rule) | `an_echo_starts_when_sound_comes_back_and_lasts_as_the_room_says` |
| The same echo, bit by bit, on every system and in WebAssembly | `an_echo_has_the_same_bits_everywhere`, run on every system and by the browser job of `ci-platforms` |
| Going from room to room neither clicks nor asks for memory in the sound thread | `going_from_room_to_room_neither_clicks_nor_asks_for_memory` |
| An echo ends by itself and then takes no work | `an_echo_that_ended_takes_no_work`, `a_loud_steady_sound_does_not_pile_up` |
