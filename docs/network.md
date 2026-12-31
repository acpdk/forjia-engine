# Playing over a network

`forja-net` plays one game from several places. The rules know nothing of it: they read what each player does
with `Input::player`, and a game for several is written, run and verified as one for one player.

## How it works

Every computer plays the same rules, which give the same bits everywhere, so only what the players do is
sent.

| Who | What it does |
|---|---|
| Server | Plays each tick when it is due, with what has arrived. What is missing is guessed: that player goes on as they were. It tells everybody what each one did, and that is what happened |
| Client | Plays a little ahead of the server. What its own player does shows in the next tick, whatever the distance. The others are guessed to go on as they were, and when the server says otherwise the last ticks are played again before the next picture |

The server is a part of the game program. It needs no graphics card and may run in a rented computer or in the one of a
player.

## The usual mistakes, and what is done about them

| Mistake | What is done |
|---|---|
| What I do is seen late | It is seen in the next tick, before the server knows |
| One bad connection makes everybody wait | The server never waits, and what is guessed of who is late is what the others had guessed already |
| A press is lost | Every packet repeats all that the server may not have. A press that arrives after its tick counts in the next one |
| The game stutters when packets come unevenly | Each client measures how early what it sends arrives and moves its clock little by little, by 1% to 5% |
| Two players see different games | What the server says is played by all to the same bits, and a fingerprint is compared every second |
| Somebody goes faster, or changes what they did | The server owns the clock, takes only what a player can do, and only once for each tick |
| A short cut throws a player out | For 30 seconds the server remembers what they missed, and they catch up. After 5 seconds of silence the rules see an empty place |
| Too much is sent | Only what changes since the last tick that the other side has |

## What it does not do well

- A player far away who turns suddenly is seen to go on for as long as the news take, and then put in their place.
  The rules help when nothing turns or stops at once.
- Every computer has the whole game, so a cheat can see through walls. It cannot do what the rules do not allow.
- What was guessed wrong is played again, as many ticks as the delay lasts: with 100 ms between both, about 13 ticks at
  120 per second, and all of them have to fit in the time of a picture. On one core of a server that takes 1 ms with
  40 balls that push each other, 4 ms with 150 and 13 ms with 600. A game with heavy physics needs fewer ticks per
  second or fewer things that move.
- For the same reason it is meant for tens of players and not for hundreds.

## Trying it

`network SCENE --inputs FILE` plays an input log, whose spans say of which `player` they are, with a server and a
computer for each player over an invented network. It gives the same answer every time:

| Field | What it says of each player |
|---|---|
| `error_m`, `own_error_m` | How far things were seen from where they really were at that tick, and the same for the `--entity` of this player. Over 0.1 m at `p95` others seem to jump: make them turn and stop less suddenly |
| `ahead_ms` | How far ahead of the last news the game is played. Nobody feels it in what they do |
| `late_ticks` | Ticks that the server had to guess because nothing had arrived. About 1 of every 100 is normal |
| `stopped_ticks` | Ticks in which the game stood still, without news for half a second |
| `most_replayed_at_once`, `tick_must_take_less_than_ms` | The most ticks played between two pictures, and what each may take at most for that to fit |
| `bytes_per_second` | What was sent and received, without the 28 bytes that a network adds to each packet |
