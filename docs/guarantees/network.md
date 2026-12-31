# Guarantees: network

| Guarantee | Tests |
|---|---|
| A player of whom nothing is heard leaves an empty place, does not stop the game and comes back to the same one | `a_player_who_goes_silent_leaves_and_comes_back_without_starting_again` |
| A press that arrives late counts, and once | `a_press_that_arrives_late_counts_once` |
| Nobody changes what they did, plays in the future or does what no player can | `nobody_changes_what_they_did_nor_plays_in_the_future`, `what_no_player_can_do_is_found` |
| No packet, damaged or invented, stops a server or a client | `no_packet_stops_the_server_or_a_client`, `a_damaged_packet_is_refused` |
| A client whose game is not the one of the server says so within a second | `a_client_with_another_game_finds_it_out` |
