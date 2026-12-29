"""What both levels are made of."""
import json, random


class Level:
    def __init__(self, seed):
        self.entities, self.names, self.dice = [], {}, random.Random(seed)

    def put(self, kind, place, size, color=(1, 1, 1), yaw=0, pitch=0, roll=0, **more):
        self.names[kind] = self.names.get(kind, 0) + 1
        entity = {"id": f"{kind}_{self.names[kind]}", "position": [round(v, 3) for v in place],
                  "size": [round(v, 3) for v in size], "color": list(color)}
        if yaw or pitch or roll:
            entity["rotation"] = [pitch, yaw, roll]
        self.entities.append({**entity, **more})

    def on(self, kind, x, y, z, size, **more):
        """Stands on the height y."""
        self.put(kind, (x, y + size[1] / 2, z), size, **more)

    def write(self, path, camera, models, extra):
        scene = {"format": 1, "seed": 1, "background": [0.42, 0.6, 0.85], "camera": camera,
                 "models": {it: f"glb/{file}.glb" for it, file in models.items()}, **extra}
        head = json.dumps(scene)[:-1]
        lines = ",\n".join(json.dumps(it) for it in self.entities)
        with open(path, "w") as file:
            file.write(head + ', "entities": [\n' + lines + "\n]}\n")
        print(path, len(self.entities))


MODELS = {"fern": "fern_b", "statue": "gothic_statue", "bust": "marble_bust_01", "person": "persona",
          "shrub": "shrub_a", "fire_pit": "stone_fire_pit", "chest": "treasure_chest"}
EXTENT = {"bust": (0.2718, 0.5149, 0.2997), "chest": (0.959, 0.619, 0.5229), "fern": (0.9897, 0.4277, 0.8937),
          "fire_pit": (1.4485, 0.3883, 1.4332), "shrub": (0.2006, 0.4028, 0.1512), "statue": (1.4775, 1.7399, 1.5638)}
WOOD, DARK, STONE, PALE = (0.36, 0.22, 0.11), (0.2, 0.12, 0.07), (0.45, 0.43, 0.4), (0.62, 0.58, 0.5)
IRON, CLOTH, GOLD = (0.08, 0.08, 0.09), (0.5, 0.08, 0.07), (0.9, 0.62, 0.12)


def model(level, kind, name, x, y, z, height, **more):
    """A model as high as `height` that stands on y."""
    extent = EXTENT[name]
    level.on(kind, x, y, z, [it * height / extent[1] for it in extent], model=name, **more)


def person(level, kind, x, y, z, animation, **more):
    level.on(kind, x, y, z, (0.6, 1.8, 0.5), model="person", animation={"name": animation}, **more)
