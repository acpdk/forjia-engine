# Guarantees: network

| Guarantee | Tests |
|---|---|
| Everybody plays the same game to the last bit, whatever the network does, and over a good one it is the game of a single computer | `over_a_good_network_the_game_is_the_one_of_a_single_computer`, `over_a_bad_network_everybody_ends_in_the_same_game_and_it_costs_little` |
| A bad connection is only felt by who has it, and they come back after a cut | `one_player_with_a_terrible_connection_does_not_slow_down_the_others`, `a_player_who_goes_silent_leaves_and_comes_back_without_starting_again` |
| `network` tells how each player saw the game and what it cost, and refuses players that the game cannot have | `network_tells_how_each_player_saw_the_game` |
| A press that arrives late counts, and once | `a_press_that_arrives_late_counts_once` |
| Nobody changes what they did, plays in the future or does what no player can | `nobody_changes_what_they_did_nor_plays_in_the_future`, `what_no_player_can_do_is_found` |
| No packet, damaged or invented, stops a server or a client | `no_packet_stops_the_server_or_a_client`, `a_damaged_packet_is_refused` |
| Packets go and come whole through a real encrypted connection, and each is from who sent it | `packets_go_and_come_whole_and_from_who_sent_them` |
| Nobody is taken to a server that is not the expected one | `a_door_that_is_not_the_expected_one_is_not_trusted` |
| A full server takes nobody else until somebody leaves, and may put somebody out | `a_full_door_takes_nobody_until_somebody_leaves` |
| Who plays knows at once that the server closed | `who_is_inside_knows_at_once_that_the_door_closed` |
| A client whose game is not the one of the server says so within a second | `a_client_with_another_game_finds_it_out` |
