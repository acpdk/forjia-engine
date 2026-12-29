# Experiment: eyes for an agent

Not for `main`. The question: can the engine show a level in a form made for an agent, so that it finds and mends more mistakes than with a picture and the level file?

**Result: no. Neither as something to look at nor as an alarm after each change did it make the work of a strong agent better. It is not worth a place in the engine for such an agent.**
The alarm itself does find single mistakes made by dice (120 of 128 in a level that it had not seen), but the agents that built without it left no more mistakes.

## What was built

`see SCENE --inputs FILE` (`crates/forja-eyes`), a command that no game runs. Three forms:

- **Rules and exceptions** (`--text`). The engine finds the rules that a level follows without being told any (each lantern has its place under a chain, benches look at
  the fountain, columns go in steps of 3.5 m) and writes them in a line for each kind of thing. Then it writes what breaks them, with the number that would mend it. It also
  measures with the real triangles what floats, what goes into what, and what walkers cross.
- **Line-up** (`--lineup`). Each group of things that touch is cut out of the level and drawn beside its kin, at one scale and from the same side.
- **Marked** (`--marked`). Only what breaks a rule, framed in red, beside one of its kind that does not.
- **Alarm** (`--before OLD_SCENE`). Only what a change broke, in a line for each thing, and nothing when it broke nothing. It was made after the trial; see below.

## The trial

16 agents of one model (Claude Opus 5.6). Three hid faults in three levels, two of boxes and one hill village of models. They did not know what `see` looks for. The code was frozen
before any fault of a level was read; it was changed between the first two levels and the third, before the faults of the third existed. 13 agents searched, each with
one form or with what the engine had before (`capture`, `check`, `run`, the level file, Python), with 25 tool calls at most.

| Level | Tools | Faults named | Tokens (thousands) |
|---|---|---|---|
| market, 526 things, 14 faults | before | 14 | 96 |
| | text | 14 | 97 |
| | line-up | 14 | 92 |
| house, 401 things, 14 faults | before | 14 | 88 |
| | text | 14 | 88 |
| village, 330 things, 16 faults | before | 15, 16 | 129, 132 |
| | text | 13, 13 | 132, 127 |
| | line-up | 13, 13 | 127, 118 |
| | text and marked | 13, 13 | 121, 128 |

- No agent claimed a mistake that is not one; three claims were real mistakes of the author of the levels, and two were doubtful.
- In the village, at least seven of the eight wrote their own program that reads the triangles of the models and casts rays: 120 to 190 lines each time. That is why the old tools were enough.
- Those with `see` found less. Two agents for each form are few, but the six with it all found 13 and the two without it 15 and 16. Why is not known. One case can be explained: the text said
  "oak_21 goes 0.08 m into house_6" for a crown that crosses a roof, and the four agents that had the text let it pass. The depth is wrong for hollow things such as a house.
- Repairs (`score.py` asks for nearly the old value; `see` was also run on the mended levels) were as good in every arm.

## The alarm

`see NEW --before OLD --inputs FILE`. It keeps what the old level was like and says something only if all of this holds: the rule was not broken before, and the thing that breaks it was changed,
or what touched it, or what it has its place beside. Other parts of it:

- A rule that held before the change needs fewer things to hold after it, so one wrong step of a stair of five is told.
- What several things did as one piece (moved more than 0.35 m or turned more than 15 degrees, or were removed) was meant. Then only what touches, floats or crosses is told.
- What stood on something and does not now, what would fall because its middle is not over what holds it, the parts of a fence that do not meet, and a walker that goes at another speed with the
  same steps.

**The 44 faults of the trial** (`alone.py` before, 35 of 44 with 5 lines about nothing). Now 42 of 44, counting the lines that name what is
beside the thing, with no line about nothing, but these faults were known while the alarm was
made, so this is not a fair figure. It does not tell a lift that stops short of its floor or a fire of another colour.

**Changes made by dice** (`src/bin/changes.rs`). Eight kinds of mistake with one thing (raised or sunk by 5 to 30 cm, shifted, turned, resized, deleted, doubled, recoloured) and six kinds of good change
(a group moved, turned, copied or removed, a whole kind recoloured, one thing put elsewhere). 16 of each kind in a level. "First run" is with a level that had not been seen until then:

| Level | Mistakes told, first run | Good changes with a warning, first run | After what it taught |
|---|---|---|---|
| station, 366 things | 123 of 128 | 19 of 96 | 123 of 128, 0 of 96 |
| store, 410 things | 122 of 128 | 16 of 96 | 122 of 128, 0 of 96 |
| temple, 210 things | **120 of 128** | **7 of 96** | nothing was changed after it |

- In the three levels of the trial, on which it was made: 128 of 144, and 3 of 84.
- What it misses is mostly what nobody could know from the level: a candle less in a row, a carton that is a little to the side. It cannot tell a lost end of a hedge from a shorter hedge.
- The warnings about good changes are of loose slabs that land near a place where one is missing, and of a second hedge put in line with the first.
- `SEED` 41 gives the row of the temple; the program is the one of this commit.
- These mistakes are simple and of one thing at a time. The author of the alarm wrote the dice and the levels, all of them mostly of boxes.

**Time.** 3 to 4 seconds for a change in the levels of the trial, with 67 seconds of play followed; it was 20. Most of it is to read both levels from the disk; the look at the change alone takes 0.1 to
0.7 s. Nothing of it runs in a game.

## Building with the alarm

8 more agents of the same model. Each one made 13 changes in a row in a finished level (`trial/build_village.md`, `trial/build_market.md`), such as to move a house with all that belongs to it to a
slope, or to make a stair longer. The tasks did not say what a change brings with it, only that nothing may float, cross or disagree afterwards. Half of the agents had the alarm and used it 17 to 34 times. All
had `check`, `run`, `capture` and Python.

| Level | Alarm | Tokens (thousands) | Minutes | What is left that is a mistake |
|---|---|---|---|---|
| village | no | 179, 202 | 14, 11 | one agent sank five rocks and a pine by 0.6 to 0.8 m; the other none found |
| village | yes | 187, 203 | 14, 18 | two rocks sunk by 0.4 to 0.5 m in each |
| market | no | 118, 124 | 6, 10 | none found; one left two coins under the roof of the new stall |
| market | yes | 108, 116 | 7, 10 | none found; one left two coins under the roof of the new stall |

- All eight did all the 13 changes, and all found what was not told: a walker that would cross the moved benches, a bank under the cart, a boat in the way of the longer pier, a column past the paving.
- Averages: 156 thousand tokens and 10 minutes without the alarm, 154 thousand and 12 with it.
- At the end the alarm still told 37 things in the four levels made with it. At most four are mistakes (the rocks). The rest were asked for, such as the higher gate posts, or were wrong, such as a
  ladder that would fall and lanterns that hang as before. In changes of many things it speaks without reason far more often than the 7 of 96 of the dice.
- How it was counted: the height over the ground of each new or changed thing of the village and the measures of the market, with programs that share no code with the alarm; crossings with `see` and from the reports
  of the agents. Two agents for each case are few: a small difference would not be seen. The author of the alarm judged what is a mistake.
- Not tried: a smaller or cheaper model, which may need it more.

## What is new and what is not

- Not new: checks of what floats or crosses (SimWorlds, arXiv 2607.01766; WorldAgent, arXiv 2609.33208), agents that mend scenes from pictures (SpatialAct, arXiv 2605.31148), names and marks drawn over a picture (Set-of-Mark), and
  short descriptions of repeated structure (Wenzel and Förstner, 2008).
- Not found elsewhere in a short search: an engine that finds the rules of a level by itself and tells an agent only the exceptions with their repair, and the line-up of a level by kinds.

## Not measured

A smaller or cheaper model, levels of thousands of things, faults by a person, and light, which `judge` covers.

`trial/` has the levels and the scripts, whose paths are arguments; `results/` the faults and the answers. The seven models that are not made by code are not in the repository.
