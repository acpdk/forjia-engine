# Experiment: an auction of the time of a picture between its effects

Not for `main`. The question: light, shadows, reflections and sharpness compete in each picture for the
milliseconds there are, and what improves the picture most for each one wins. Is it better than
`resolution.rs` (PR 82), which only lowers the sharpness?

**Answer: no.** The same bids always win, so one fixed order for every game is as good as asking again in each
picture: first a little work of the effects, and only then pixels. And over the rule of the last 4 pictures, which the
experiment of the rehearsals left ready, that order adds nothing that can be measured here (see "Over the rule of the last 4 pictures"). It is worth another look only if
a graphics card shows that sparing the effects saves more than a tenth of a picture.

No graphics card was used. All times are of llvmpipe on 4 processors, so what each effect costs will be
different on a real one, and no picture was drawn in 16.7 ms.

## What was built

- `View.effort` in the shaders: how many places the contact shade and the reflections look at, and how many
  looks the edge of a shadow has. No effect is ever turned off.
- `ladder.rs`: gives up in the fixed order. It needs nothing from the game or from the AI that makes it. It learns while playing what each
  step saves. `describe` says what was given up, for how much of the play, in which ticks and why.
- `auction.rs`: draws the same pictures with every bid (`table`), or lets several ways to choose draw one
  walk at the same time, taking turns (`--live`). `auction.py` and `live.py` compare them.

## What each thing costs and is worth

Reference courtyard, day and night, with and without reflections, 640 x 360, 6 places in each. The mistake is one less
the likeness (SSIM) to the whole picture, multiplied by 1000. Time is a share of the whole picture.

| Given up | Mistake | Time saved |
|---|---|---|
| Contact shade, 20 looks in the depth to 4 for each pixel | 0.4 to 2.6 | 1 to 2 % |
| Edge of shadows, 4 looks to 1 | 1.6 to 2.1 | 2 to 3 % |
| Reflections, 48 steps to 12 | 3.2 to 5.0 | 8 to 9 % |
| The three together | 2 to 8 | 1 to 4 % without reflections, 10 to 12 % with them |
| Pixels, 0.9 of the width | 31 to 54 | 3 to 9 %: enlarging takes 4 to 8 % |
| Pixels, 0.8 of the width | 34 to 63 | 12 to 18 % |
| Pixels, 0.5 of the width | 73 to 157 | 36 to 45 % |

With the time known for every bid and place, one order for all four scenes makes nearly the same mistake as the best choice for each
place. For example 72.7 against 72.1, and 62.3 against 62.3, with 0.8 of the time. This stays so if the effects cost 2 or 4 times as much
(`--effects`), as may happen on a graphics card; then the effects alone are enough more often. The order
was found in the same courtyard where it was tried.

## Playing

A walk of 360 pictures with bursts of particles. The first 30 do not count. The budget was chosen so that a quarter of the whole pictures are late.
"Late" is over the budget.

| Way | Day: late, over 1.2, mistake, changes | Night |
|---|---|---|
| Whole | 25.8 %, 10.3 %, 0, 0 | 29.1 %, 10.6 %, 0, 0 |
| `resolution.rs` | 7.6 %, 3.3 %, 143, 4 | 6.4 %, 1.8 %, 62, 5 |
| `ladder.rs`, only pixels | 7.9 %, 1.5 %, 112, 7 | 2.7 %, 1.5 %, 57, 6 |
| `ladder.rs` | 6.7 %, 1.2 %, 107, 8 | 1.8 %, 1.2 %, 53, 6 |

Most of what is won over `resolution.rs` comes from reacting sooner to the last 4 pictures and from coming back sooner, not from the
effects, which add 5 to 6 %. Bursts of particles hide the rest: nothing here gives up particles.

The same way to choose with three lists, in another run. It chooses again in each picture, so it changes too often for a game:

| List | Day: late, over 1.2, mistake, changes | Night, 232 pictures |
|---|---|---|
| Only pixels | 8.5 %, 0.6 %, 110, 47 | 13.8 %, 5.2 %, 55, 34 |
| One order for the scene | 5.2 %, 0.6 %, 93, 88 | 14.2 %, 1.7 %, 48, 56 |
| The auction, that knows each place | 5.8 %, 0.6 %, 97, 89 | 13.8 %, 2.2 %, 49, 61 |

The night was cut there because other programs began to run. With the same way to choose, the effects are worth 13 to 15 % of the
mistake, and knowing the place adds nothing. The best way to choose is between this one and `ladder.rs`: as quick to
come back, but with fewer changes.

## Over the rule of the last 4 pictures

`quick.rs` is `resolution.rs` with the patch of the rehearsals (`resolucion-antes-del-tiron.patch`), and may also spare the effects first
(`four-effects`). Four walks of 330 pictures that count. The rule without the effects drew each walk twice, to know the noise.

| Walk, budget against the middle whole picture | Rule: late, mistake | With the effects first |
|---|---|---|
| Day, 0.94 | 10.3 and 11.2 %, 136 and 136 | 11.2 %, 129 |
| Night, 1.02 | 7.9 and 7.9 %, 53 and 58 | 5.5 %, 57 |
| Day, 1.45 | 1.5 and 1.5 %, 83 and 80 | 1.5 %, 84 |
| Night, 1.31 | 1.5 and 1.5 %, 43 and 41 | 1.8 %, 40 |
| Middle of the four | 5.4 %, 78.7 | 5.0 %, 77.5 |

The difference is no more than the noise. The effects alone were enough in 0 to 14 % of the pictures: with a camera that moves, much of a
picture here is work of the processor, so they save less than in the first table.

`simulate.rs` plays recorded times again with other savings. When the effects save 4 % of a picture they change little.
With 11 %, the mistake goes down 7 to 36 %; with 20 %, 13 to 59 %; with 30 %, 29 to 70 %; the late pictures stay equal or go down.
It takes the mistakes of the first table, and it promised more than the live walks gave.

So the number to look for on a graphics card is what contact shade, mirrors and the edges of shadows take there. The
measure prepared for it already gives the first two (`milliseconds_on_card`).

## What is seen

- A change of size makes the same picture jump by 25 to 160; a change of the effects alone, by 0.4 to 11.
- With a slow camera, what a smaller size changes from one picture to the next and the whole picture does not is
  3.4 to 4.1 steps of 255 by day; with less work in the effects, 0.8. At night, 1.1 to 1.4 against 0.3.
- These are numbers. Nobody has watched it move.

## Equal on every platform

`docs/platforms.md` says that only the resolution may differ and that a slow device never turns an effect off.
Less work in an effect is a new difference, though smaller than the one that is already allowed. If it enters, these limits:

1. The same order and the same least work for every device, written in the engine. No setting for a device, a maker or a game.
2. No effect is turned off, and none goes under the steps of `ladder.rs`. The whole difference of the effects stays under 10 in
   the scale above, against 157 that the resolution may already make.
3. Nothing that says something about the game changes: which shadows, lamps, things and particles there are.
4. `capture` always draws whole. The rules never know what was given up.
5. What differs between machines is only how far down the same order each one is, and `play` says it.

## Four looks instead of nine

Found on the way, and useful alone. The edge of a shadow was the middle of 9 looks at its map. Four looks between
pixels give the same result, because the card already joins 4 pixels in each look. The largest mean difference was 0.00008
steps of 255. llvmpipe takes 1 to 3 % less, about as much as its noise. A graphics card reads less than half as many times, but its weights have
fewer decimals, so the picture has to be compared there.

## What is not known

- Everything on a graphics card: what each effect costs, the order of the steps, and 60 pictures per second at 1080p.
- `steady`, `many_lamps`, `bounced_light`, the lit fog and the smoke have no steps yet. `steady` may hide a smaller size
  and also the noise of the effects, so the order may change with it.
- On a card that cannot say the time of each part (E171), or in a browser (E34), `ladder.rs` still only needs the time of the whole picture.

## Others did this before

- Funkhouser and Séquin, 1993: choose the detail of each object by what it gives for what it costs, within the time of a picture.
  https://pixl.cs.princeton.edu/pubs/Funkhouser_1993_ADA/index.php
- Wang and others, 2016: the same for the settings of effects, prepared before, to save power.
  https://graphics.unizar.es/papers/budget_rendering.pdf
- Zhang and others, 2018: without preparing anything. It chooses every 200 pictures and changes over 2 seconds.
  https://arxiv.org/pdf/1807.11760
- Unity ships scalers that each say their cost and how much they are seen:
  https://docs.unity3d.com/Packages/com.unity.adaptiveperformance@5.1/api/UnityEngine.AdaptivePerformance.AdaptivePerformanceScaler.html
- Unreal gives budgets that change their own resolution:
  https://dev.epicgames.com/documentation/unreal-engine/API/Runtime/RenderCore/FBudget

So the idea is not new. What was not found is one order for every game, with the same limits on every machine.

## Again

The scenes are those of the reference courtyard, whose models are CC0 and are not here. Reflections need
`look.mirrors` and an entity with `water`.

    PROGRAM auction SCENE --inputs INPUTS --cameras A,B,C --frames 6 --mirrors > table_x.jsonl
    python3 auction.py table_*.jsonl --learn FOLDER
    PROGRAM auction SCENE --inputs INPUTS --cameras A,B,C --frames 360 --mirrors --live FOLDER/x.json --budget MS > live.jsonl
    python3 live.py live.jsonl MS -v
    PROGRAM auction SCENE --inputs INPUTS --cameras A,B,C --frames 2400 --mirrors --shakes
    PROGRAM auction ... --live FOLDER/x.json --budget MS --ways whole,four,four-effects,four-again

`simulate.rs` is a program of its own: it needs `serde_json`, and `quick.rs` beside it without `ready_to_enlarge`, its two `use` and its tests.
