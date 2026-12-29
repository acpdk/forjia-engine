"""What `see` finds without any agent: alone.py PROGRAM INPUTS FOLDER_WITH_FAULTS LEVEL..."""
import json, os, subprocess, sys, tempfile, time

program, inputs, source = sys.argv[1:4]


def lines(path):
    text = tempfile.mktemp(suffix=".txt")
    start = time.time()
    subprocess.run([program, "see", path, "--inputs", inputs, "--text", text], check=True, capture_output=True)
    whole = open(text).read()
    os.remove(text)
    found = [it[2:] for it in whole.split("\n\n")[0].split("\n")[1:] if it]
    return {it.split(": ")[0]: it for it in found}, len(whole), time.time() - start


for level in sys.argv[4:]:
    good, _, _ = lines(f"{source}/{level}/level.json")
    bad, size, seconds = lines(f"{source}/{level}/faulty.json")
    faults = json.load(open(f"{source}/{level}/faults.json"))
    new = {k: v for k, v in bad.items() if good.get(k) != v}
    ids = lambda it: {it["entity"], *it.get("also_accept", [])}
    exact = [it for it in faults if it["entity"] in new]
    near = [it for it in faults if it not in exact and any(k in ids(it) for k in new)]
    other = [v for k, v in new.items() if not any(k in ids(it) for it in faults)]
    missed = [(it["kind"], it["entity"]) for it in faults if it not in exact and it not in near]
    print(f"{level}: {len(faults)} faults; names {len(exact)}, names what is beside {len(near)}; {len(bad)} lines, {len(new)} new, {len(other)} new without a fault; {size} bytes in {seconds:.1f} s")
    print("  missed", missed)
    for it in other:
        print("  other", it[:170])
