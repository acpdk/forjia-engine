# Experiment: eyes for an agent

Not for `main`. The question: can the engine show a level in a form made for an agent, so that it finds and mends more mistakes than with a picture and the level file?

**Result: as something to look at, no. As an alarm after each change, promising, and still to be tried in real work.**

## What was built

`see SCENE --inputs FILE` (`crates/forja-eyes`), a command that no game runs. Three forms:

- **Rules and exceptions** (`--text`). The engine finds the rules that a level follows without being told any (each lantern has its place under a chain, benches look at
  the fountain, columns go in steps of 3.5 m) and writes them in a line for each kind of thing. Then it writes what breaks them, with the number that would mend it. It also
  measures with the real triangles what floats, what goes into what, and what walkers cross.
- **Line-up** (`--lineup`). Each group of things that touch is cut out of the level and drawn beside its kin, at one scale and from the same side.
- **Marked** (`--marked`). Only what breaks a rule, framed in red, beside one of its kind that does not.
- `--before OLD_SCENE` tells only what a change broke. It was added after the trial.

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

## `see` alone, without an agent

`alone.py`: what `see` says of the level with faults and did not say of the good one.

| | Faults | Names the thing | Names one beside it | Nothing | Lines without a fault |
|---|---|---|---|---|---|
| market | 14 | 12 | 1 | 1 | 0 |
| house | 14 | 10 | 1 | 3 | 2 |
| village | 16 | 9 | 2 | 5 | 3 |

35 of 44, in 10 seconds or less and without a token until something is found; for the village the answer has 1,575 bytes. It does not see: a light of a wrong colour that is the only one of its kind, a step of another height,
a ladder that leans on nothing, a fence that does not follow the slope, a lift that stops short, how fast an animation should go.

## What is new and what is not

- Not new: checks of what floats or crosses (SimWorlds, arXiv 2607.01766; WorldAgent, arXiv 2609.33208), agents that mend scenes from pictures (SpatialAct, arXiv 2605.31148), names and marks drawn over a picture (Set-of-Mark), and
  short descriptions of repeated structure (Wenzel and Förstner, 2008).
- Not found elsewhere in a short search: an engine that finds the rules of a level by itself and tells an agent only the exceptions with their repair, and the line-up of a level by kinds.

## Not measured

A smaller or cheaper model, an agent that builds a level step by step with `--before`, levels of thousands of things, faults by a person, and light, which `judge` covers.

`trial/` has the levels and the scripts, whose paths are arguments; `results/` the faults and the answers. The seven models that are not made by code are not in the repository.
