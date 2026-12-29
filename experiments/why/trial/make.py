import json,os,shutil,subprocess,random
T='/tmp/trial'
F=[
("hazards.rs","                // Water washes the poison off.\n                world.state.poison = 0;\n","","straight","The mushroom at x = 3 poisons the player and the pond at x = 7 should cure that, but with `inputs/straight.json` the health goes on falling after the player has been in the pond."),
("items.rs","armour.min(MOST_ARMOUR)","armour.max(MOST_ARMOUR)","fire","A single piece of armour stops far too much: with `inputs/long.json` the hits of the guards take much less health than they should."),
("combat.rs","if blocked { 1.0 - SHIELD } else","if blocked { SHIELD } else","block","The shield hardly helps: with `inputs/block.json` the player holds it from tick 560 on and still loses far too much health with each hit."),
("guards.rs",'guard.flag("chasing")','guard.flag("chase")',"straight","The guards should only run once the keep is on alert, but with `inputs/straight.json` `guard_1` runs almost as soon as it sees the player for the first time."),
("scene","pond",[5,1,3],"straight","The fire at x = 11 burns too little: with `inputs/straight.json` the player walks through all of it and loses almost no health there."),
("scene_value","guard_1",("most_health",6),"straight","`guard_1` has 60 of health and a strike takes 20, but with `inputs/long.json` it is beaten by the first strike."),
("combat.rs","world.state.gold += 5;","world.state.keys += 1;","straight","With `inputs/straight.json` the gate opens although the player never took the key."),
("combat.rs","    world.state.calm = 0;\n    world.emit(\"hit\"","    world.emit(\"hit\"","block","With `inputs/block.json` the health of the player comes back in the middle of a fight, while the guard goes on hitting."),
]
def make(dst,f,arm):
    shutil.copytree(f'{T}/keep',dst)
    if f:
        where,a,b=f[0],f[1],f[2]
        if where.startswith('scene'):
            p=dst+'/scenes/keep.json'; d=json.load(open(p))
            e=next(x for x in d['entities'] if x['id']==a)
            if where=='scene': e['size']=b
            else: e['values'][b[0]]=b[1]
            json.dump(d,open(p,'w'),indent=1)
        else:
            p=f'{dst}/src/{where}'; s=open(p).read(); assert s.count(a)==1,(where,a); open(p,'w').write(s.replace(a,b))
    if arm:
        os.makedirs(dst+'/src/bin'); shutil.copy(T+'/assist/why.rs',dst+'/src/bin/why.rs')
        p=dst+'/Cargo.toml'; s=open(p).read().replace('/trial/engine/','/trial/engine_why/').replace('version = "0.1.0"','version = "0.1.0"\ndefault-run = "keep"'); open(p,'w').write(s)
if __name__=='__main__':
    shutil.rmtree(T+'/runs',ignore_errors=True); os.makedirs(T+'/runs')
    jobs=[(i,a) for i in range(8) for a in (0,1)]; random.Random(5).shuffle(jobs)
    make(T+'/runs/good',None,0); make(T+'/runs/goodwhy',None,1)
    m={}
    for n,(i,a) in enumerate(jobs,1):
        make(f'{T}/runs/run_{n:02}',F[i],a); m[f'run_{n:02}']=[i+1,a,F[i][4]]
    json.dump(m,open(T+'/map.json','w'),indent=1)
