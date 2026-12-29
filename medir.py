#!/usr/bin/env python3
"""Mide cuánto tarda la tarjeta gráfica con cada efecto del motor, vigilando el calor.

    python3 medir.py --repo CARPETA_DEL_MOTOR --out CARPETA_DE_RESULTADOS [--card 1050]

Va de poca carga a mucha. Entre una medida y otra deja enfriar. Si el procesador o la tarjeta pasan de su
límite, la compilación se detiene hasta que se enfríe y una medida se corta y ya no empieza ninguna más.
No instala nada, no pide permisos de administrador y solo escribe en --out y en la carpeta `target` del motor.
Guarda cada medida al terminarla, así que lo hecho no se pierde. Acaba con 1 si no pudo hacerlo todo.
"""

import argparse
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

CPU_SENSORS = {"coretemp", "k10temp", "zenpower"}
CARD_SENSORS = {"nouveau", "amdgpu"}
LOOK_EFFECTS = ("steady", "contact_shade", "mirrors", "bounced_light", "many_lamps", "skip_hidden")


def heat():
    """Grados del procesador y de la tarjeta; None si no se pueden leer."""
    cpu, card = [], []
    for sensor in Path("/sys/class/hwmon").glob("hwmon*"):
        try:
            name = (sensor / "name").read_text().strip()
        except OSError:
            continue
        found = cpu if name in CPU_SENSORS else card if name in CARD_SENSORS else None
        if found is None:
            continue
        for value in sensor.glob("temp*_input"):
            try:
                found.append(int(value.read_text()) / 1000)
            except (OSError, ValueError):
                pass
    if shutil.which("nvidia-smi"):
        try:
            told = subprocess.run(["nvidia-smi", "--query-gpu=temperature.gpu", "--format=csv,noheader,nounits"],
                                  capture_output=True, text=True, timeout=5).stdout.split()
            card += [float(value) for value in told if value.isdigit()]
        except subprocess.TimeoutExpired:
            pass
    return {"cpu": max(cpu, default=None), "card": max(card, default=None)}


class Watch:
    """Sigue un programa y anota lo más caliente que se ha puesto todo."""

    def __init__(self, limits, cool):
        self.limits, self.cool, self.most = limits, cool, {"cpu": None, "card": None}

    def read(self):
        now = heat()
        for part, value in now.items():
            if value is not None:
                self.most[part] = max(value, self.most[part] or 0)
        return now

    def is_over(self, limits, now):
        return any(now[part] is not None and now[part] >= limits[part] for part in limits)

    def rest(self, longest):
        """Espera a que todo baje de `cool`, como mucho `longest` segundos. Dice si lo consiguió."""
        end = time.monotonic() + longest
        while self.is_over(self.cool, self.read()):
            if time.monotonic() > end:
                return False
            time.sleep(2)
        return True

    def run(self, command, folder, longest, pause):
        """Devuelve lo que escribe el programa y por qué se cortó, si se cortó."""
        with tempfile.TemporaryFile("w+") as out, tempfile.TemporaryFile("w+") as errors:
            program = subprocess.Popen(command, cwd=folder, stdout=out, stderr=errors, start_new_session=True)
            end, why = time.monotonic() + longest, None
            try:
                while program.poll() is None:
                    if self.is_over(self.limits, self.read()):
                        if not pause:
                            why = "calor"
                            break
                        os.killpg(program.pid, signal.SIGSTOP)
                        is_cool = self.rest(600)
                        os.killpg(program.pid, signal.SIGCONT)
                        if not is_cool:
                            why = "calor"
                            break
                    if time.monotonic() > end:
                        why = "tiempo"
                        break
                    time.sleep(0.5)
            finally:
                if program.poll() is None:
                    os.killpg(program.pid, signal.SIGKILL)
                program.wait()
            out.seek(0)
            errors.seek(0)
            if why is None and program.returncode != 0:
                why = f"error {program.returncode}: {errors.read()[-800:]}"
            return out.read(), why


def write_scenes(repo, folder):
    """Las escenas de `scripts/pictures`, y una con todos los efectos a la vez."""
    sys.path.insert(0, str(repo / "scripts/pictures"))
    sys.dont_write_bytecode = True
    import assets

    for scene in (repo / "scripts/pictures").glob("*.json"):
        shutil.copy2(scene, folder)
    assets.write(folder)
    everything = json.loads((folder / "night.json").read_text())
    everything["look"] |= dict.fromkeys(LOOK_EFFECTS, True) | {"resolution": 1}
    (folder / "everything.json").write_text(json.dumps(everything))
    for name, ticks in (("still.txt", 60), ("play.txt", 240)):
        (folder / name).write_text(json.dumps({"format": 1, "ticks": ticks, "spans": []}))


def steps(repo, scenes):
    """Nombre, programa, carpeta y argumentos de cada medida, de menos carga a más."""
    still, play = str(scenes / "still.txt"), str(scenes / "play.txt")

    def picture(scene, size, pictures):
        return (f"{scene} {size[1]}p", "starter", scenes, [f"{scene}.json", "--inputs", still, "--tick", "60",
                "--pictures", str(pictures)], size)

    def game(name, scene, size):
        return (f"partida {name} {size[1]}p", name, repo / "games" / name, [f"scenes/{scene}.json", "--inputs", play],
                size)

    tiny, small, whole = (320, 180), (1280, 720), (1920, 1080)
    yield picture("pixels", tiny, 5)
    yield picture("day", tiny, 5)
    for size in (small, whole):
        for scene in ("pixels", "drawn", "day", "night"):
            yield picture(scene, size, 30)
        for name, scene in (("minimal", "arena"), ("lift", "full"), ("starter", "main")):
            yield game(name, scene, size)
    # Las más pesadas, al final.
    for size in (small, whole):
        for scene in ("bounce", "everything"):
            yield picture(scene, size, 20)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--card", default="1050", help="parte del nombre de la tarjeta que se quiere medir")
    parser.add_argument("--cpu-limit", type=float, default=80)
    parser.add_argument("--card-limit", type=float, default=78)
    parser.add_argument("--cool", type=float, default=60, help="grados para seguir después de un descanso")
    parser.add_argument("--jobs", type=int, default=2, help="programas a la vez al compilar")
    parser.add_argument("--blind", action="store_true", help="seguir aunque no se pueda leer el calor")
    parser.add_argument("--only", type=int, help="hacer solo las primeras medidas")
    options = parser.parse_args()
    repo, out = options.repo.resolve(), options.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    watch = Watch({"cpu": options.cpu_limit, "card": options.card_limit}, {"cpu": options.cool, "card": options.cool})
    first = watch.read()
    print(f"Calor antes de empezar: {first}", flush=True)
    if None in first.values() and not options.blind:
        sys.exit("No se puede leer el calor del procesador o de la tarjeta, así que no se mide nada.")
    commit = subprocess.run(["git", "rev-parse", "HEAD"], cwd=repo, capture_output=True, text=True).stdout.strip()
    done = {"commit": commit, "before": first, "steps": [], "stopped": None}

    def save():
        done["most_heat"] = watch.most
        (out / "medidas.json").write_text(json.dumps(done, indent=1, ensure_ascii=False))

    print("Compilando", flush=True)
    start = time.monotonic()
    _, why = watch.run(["nice", "-n", "10", "cargo", "build", "-j", str(options.jobs), "--profile", "optimized",
                        "--locked", "-p", "starter", "-p", "minimal", "-p", "lift"], repo, 3600, pause=True)
    done["build_seconds"], done["build_heat"] = round(time.monotonic() - start), dict(watch.most)
    if why:
        done["stopped"] = f"compilando: {why}"
        save()
        sys.exit(done["stopped"])
    programs = Path(os.environ.get("CARGO_TARGET_DIR", repo / "target")) / "optimized"
    with tempfile.TemporaryDirectory() as folder:
        write_scenes(repo, Path(folder))
        for name, program, where, args, size in list(steps(repo, Path(folder)))[: options.only]:
            if not watch.rest(300):
                done["stopped"] = f"{name}: no se enfría"
                break
            before, start = heat(), time.monotonic()
            command = [str(programs / program), "measure", *args, "--width", str(size[0]), "--height", str(size[1])]
            told, why = watch.run(command, where, 120, pause=False)
            step = {"name": name, "seconds": round(time.monotonic() - start, 1), "heat": [before, heat()]}
            done["steps"].append(step)
            if why:
                step["cut"] = why
            else:
                step["data"] = json.loads(told)["data"]
                if options.card.lower() not in step["data"]["adapter"].lower():
                    done["stopped"] = f"dibuja {step['data']['adapter']}, no la tarjeta que se quiere medir"
            print(f"{name}: {step['seconds']} s, {step['heat'][1]} {why or 'bien'}", flush=True)
            save()
            if why == "calor":
                done["stopped"] = f"{name}: calor"
            if done["stopped"]:
                break
    save()
    if done["stopped"]:
        sys.exit(done["stopped"])
    sys.exit(1 if any("cut" in step for step in done["steps"]) else 0)


if __name__ == "__main__":
    main()
