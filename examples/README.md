# Examples

What the engine does not do by itself, because each game wants it another way. Each folder has a scene and
its files: copy them to a game and change them. Nothing in the engine uses them, and a test checks that they
have no mistakes.

    cargo run -p starter -- capture examples/drawn/scene.json --inputs games/starter/inputs/idle.json \
        --tick 1 --width 1280 --height 720 --out drawn.png

| Folder | What it shows |
|---|---|
| [drawn](drawn) | A drawing: light in two steps and shadows that end in a line (`drawn.wgsl`), and a dark line around what is in front (`ink.wgsl`). With `edge`, a character has a bright edge |
