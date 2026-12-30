# Examples

What the engine does not do by itself, because each game wants it another way. Each folder has a scene and
its files: copy them to a game and change them. Nothing in the engine uses them, and tests check that they
work.

    cargo run -p starter -- capture examples/drawn/scene.json --inputs games/starter/inputs/idle.json \
        --tick 1 --width 1280 --height 720 --out drawn.png

| Folder | What it shows |
|---|---|
| [drawn](drawn) | A drawing: light in two steps and shadows that end in a line (`drawn.wgsl`), and a dark line around what is in front (`ink.wgsl`). With `edge`, a character has a bright edge |
| [smoke](smoke) | Smoke that takes the shape of the rooms: rules that move it in the cells of a grid (`src/cloud.rs`), and a material that `fills` a box and draws it with its light and shadows (`smoke.wgsl`). `lumps.png` is its noise. `cargo run -p smoke -- capture examples/smoke/scene.json …` draws it |
| [untiled](untiled) | A large ground with a small image that is not seen to repeat (`untiled.wgsl`): pieces of it, moved and turned by chance. `repeats` is how many times the image fits along the side, `pieces` how many pieces fit along the image, fewer to keep large features whole, `turn` how far they turn, in degrees (0 for a wall or rock with layers), and `edge` how narrow the mix between them is. It suits earth, grass, rock and plaster. Long cracks and boards are cut. For tiles that are all as large, `steps` says how many steps of whole tiles fit along the image, and `turn` is 0: `[2, 2]` for a chequered one of 4 by 4. Bricks laid by hand still show some mix |
