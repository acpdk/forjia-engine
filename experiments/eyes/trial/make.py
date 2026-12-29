"""Makes the folder of each agent of the trial: make.py FOLDER_WITH_FAULTY_LEVELS OUT PROGRAM LEVEL..."""
import json, os, random, shutil, sys

source, out, program = sys.argv[1:4]
TODAY = """The engine is used from the command line, inside this folder. 120 ticks are a second.

- `./game check level.json` finds mistakes of format, and gives the size of each model.
- `./game run level.json --inputs inputs.json --entity ID` plays the level and shows an entity at the end. `inputs.json` has the ticks.
- `./game capture level.json --inputs inputs.json --tick 300 --out p.png --width 960 --height 540` saves what the camera sees at a tick (5 seconds). To look from another place, change `camera` in a copy of the level.
- `./game schema scene` explains the format.
- y is up, metres, degrees [x, y, z]. `position` is the centre. A model is centred in the box `size`, as large as fits without changing its proportions; its front is +z.
"""
EXTRA = {
    "today": "",
    "text": "- `./game see level.json --inputs inputs.json --text see.txt` writes the rules that the level follows, found by the engine, what breaks them, and what moves. What it lists may be on purpose, and it does not find everything.\n",
    "lineup": "- `./game see level.json --inputs inputs.json --lineup l.png` writes a picture (and `l.2.png`...) with the things of each kind side by side: each group of things that touch, cut out of the level, at one scale and from the same side. Look for the one that is not like its kin. Things that do not differ from another alone are left out. What is large, such as walls, or moves, is not in it.\n",
    "both": "- `./game see level.json --inputs inputs.json --text see.txt --marked m.png` writes the rules that the level follows, found by the engine, what breaks them, and what moves; and a picture (and `m.2.png`...) with each thing that breaks a rule framed in red, cut out of the level, beside another of its kind that does not. What it lists may be on purpose, and it does not find everything.\n",
}
GAME = """#!/bin/sh
case "$1" in
{block}--help|-h|help) echo "read README.md"; exit 0;;
esac
exec {program} "$@"
"""
plan = {}
dice = random.Random(43)
for level in sys.argv[4:]:
    for arm, times in (("today", 2), ("text", 2), ("lineup", 2), ("both", 2)):
        for n in range(times):
            name = f"{dice.randrange(10**6):06d}"
            plan[name] = [level, arm, n]
            to = f"{out}/{name}"
            os.makedirs(to)
            shutil.copytree(f"{source}/{level}/glb", f"{to}/glb")
            shutil.copy(f"{source}/{level}/faulty.json", f"{to}/level.json")
            shutil.copy(f"{source}/{level}/brief.md", to)
            shutil.copy(f"{source}/{level}/inputs.json", to)
            with open(f"{to}/README.md", "w") as file:
                file.write(TODAY + EXTRA[arm])
            block = "see|judge) echo no such command; exit 2;;\n" if arm == "today" else "judge) echo no such command; exit 2;;\n"
            if arm == "lineup":
                # The text of the answer would tell this one what only the text ones may know.
                block += """see) case "$*" in *--text*|*--marked*) echo "only --lineup FILE.png"; exit 2;; *--lineup*) ;; *) echo "--lineup FILE.png is needed"; exit 2;; esac
    t=$(mktemp -u /tmp/seeXXXXXX.txt); %s "$@" --text $t | sed 's/"summary":"[^"]*"/"summary":"done"/'; rm -f $t; exit;;
""" % program
            with open(f"{to}/game", "w") as file:
                file.write(GAME.format(block=block, program=program))
            os.chmod(f"{to}/game", 0o755)
json.dump(plan, open(f"{source}/plan.json", "w"), indent=1)
print(json.dumps(plan, indent=0))
