# The judge of movement

`motion` tells an agent what flickers, jumps or leaves a trail while the camera and the things move: on
which entity, where, how much and in which ticks. One picture cannot show it. It needs no eyes and no
reference from outside.

    cargo run --profile optimized -p minimal -- motion SCENE.json --inputs INPUTS.json --tick 300 \
        --aside 1.5 --out MOTION.png

- `levels_off` has the numbers to make smaller, one for each kind of fault, in levels of a screen from 0 to
  255.
- `faults` has the worst 12, the worst first, and `faults_total` says how many there are. `entity` is where
  the fault is seen, or `null` for the background. `moving` is the entity that passed by there, or whose
  shadow did. A trail on the floor with `moving: "guard"` is what the guard or its shadow left.
- `levels` is how strong it is in its worst zone, `zones` how many zones of 8 pixels it has, `pixels` its
  left, top, right and bottom in the picture, `around` its place in metres, and `at_ticks` when a jump or a
  trail is worst.
- `--aside`, `--ahead` and `--turn` move the camera besides what the game does, in metres or degrees per
  second. `--turn` and `--aside` bring out what the joining of pictures does wrong, and `--ahead` the changes
  of detail.
- `--resolution` and `--spread` draw as `play` does on a slow computer.
- `--out` has the moment of the worst fault: as it is seen on top, then as it has to be, and the
  difference 4 times stronger.

## How it tells a fault from something that moves

It draws each picture twice. The first time it is drawn as a player sees it, after the ones before, with
all that the engine keeps from one picture to the next. The second time it is drawn alone: the same moment
16 times, joined, with nothing kept, and with its models finer. Leaves in the wind, water, fire and a person
who walks move in both. What is only in the first one is a fault.

Both are compared in zones of 8 pixels, a little blurred, following each surface as it and the camera move:

| Kind | What it is | From |
|---|---|---|
| `flicker` | In half of the pictures or more it changes more than the right one | 1 level |
| `jump` | At some moment it changes more, at least 3 times what it usually does | 2.5 levels |
| `trail` | It has colours that the right picture does not have there, and had up to 6 pictures before | 4 levels |

A change that the right picture does up to 4 pictures before or 2 after, in the same zone or beside it, does
not count as flicker or as a jump.

As a library: `Moment::new` takes a frame and its two pictures, and `motion` tells how they differ.

## What to know when it is used

- A small movement needs a large picture. The shadows of trees in the wind that went on by small jumps are
  6 levels wrong at 480 x 270, and 16 at 1280 x 720. The default size is for things that are near.
- It takes from 10 seconds to 2 minutes with the software driver at the default size, and more with many
  models. Fewer `--pictures` take less, and 10 are the fewest.
- `look.auto_exposure` and the eye that gets used to the light change slowly on purpose, so both pictures go
  without them.

What it does not know is debt E320, and what it already found in the engine is E321.
