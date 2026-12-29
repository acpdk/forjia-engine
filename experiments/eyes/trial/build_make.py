"""Makes the folders of the trial of building: build_make.py FOLDER_WITH_GOOD_LEVELS OUT PROGRAM INPUTS"""
import json, os, random, shutil, sys

S, O, PROGRAM, INPUTS = sys.argv[1:5]
HERE = os.path.dirname(os.path.abspath(__file__))
README='''# What to do

`level.json` is a level of a game, and `brief.md` tells what it should be. `tasks.md` has 13 changes to make.

- Do them one after another, in their order. After each one save a copy of the level: `steps/01.json` after the first, `steps/02.json` after the second, and so on. `steps/00.json` is the level as it is now. At the end `level.json` is the finished level.
- Each change is told in few words. What it brings with it is yours to see: a player must not find anything that floats, crosses something else, is out of its place, or no longer agrees with the rest or with `brief.md`.
- Keep the `id` of what exists. A new thing gets the next free number of its kind, such as `crate_31`.
- Write no file outside this folder and read none outside it.

The engine is used from the command line, inside this folder. 120 ticks are a second.

- `./game check level.json` finds mistakes of format, and gives the size of each model.
- `./game run level.json --inputs inputs.json --entity ID` plays the level and shows an entity at the end. `inputs.json` has the ticks.
- `./game capture level.json --inputs inputs.json --tick 600 --out p.png --width 960 --height 540` saves what the camera sees at a tick (5 seconds). To look from another place, change `camera` in a copy of the level that is in this folder.
- `./game schema scene` explains the format.
- y is up, metres, degrees [x, y, z]. `position` is the centre. A model is centred in the box `size`, as large as fits without changing its proportions; its front is +z.
- Python with numpy is here.
'''
ALARM='''- `./game see level.json --before steps/NN.json --inputs inputs.json` compares the level with the one before a change and tells, in a few lines, only what the change broke, with what would mend it (4 seconds). It says nothing when it sees nothing wrong. What it tells may be on purpose, and it does not find everything. Use it after each change.
'''
dice=random.Random(97);plan={}
arms=[(l,a,n) for l in('hill','market') for a in('without','alarm') for n in(0,1)]
for l,a,n in arms:
    name=f'{dice.randrange(10**6):06d}';plan[name]=[l,a,n];to=f'{O}/{name}'
    os.makedirs(to+'/steps');shutil.copytree(f'{S}/{l}/glb',to+'/glb')
    # the models that a level does not name stay too: both arms have the same folder
    for f in('level.json','steps/00.json'):shutil.copy(f'{S}/{l}/level.json',f'{to}/{f}')
    shutil.copytree(f'{S}/{l}/glb',to+'/steps/glb')
    shutil.copy(f'{S}/{l}/brief.md',to);shutil.copy(f"{HERE}/build_{'village' if l == 'hill' else 'market'}.md",to+'/tasks.md')
    shutil.copy(INPUTS,to)
    open(to+'/README.md','w').write(README+(ALARM if a=='alarm' else ''))
    block='judge' if a=='alarm' else 'see|judge'
    log='echo "$(date +%s) $*" >> .calls\n'
    open(to+'/game','w').write(f'#!/bin/sh\n{log}case "$1" in\n{block}) echo no such command; exit 2;;\n--help|-h|help) echo "read README.md"; exit 0;;\nesac\nexec {PROGRAM} "$@"\n')
    os.chmod(to+'/game',0o755)
json.dump(plan,open(f'{S}/plan_build.json','w'));print(plan)
