"""Register UX-900 concept crops into a reproducible, deliberately small test atlas."""
import json
from pathlib import Path

from PIL import Image

LAB = Path(__file__).resolve().parents[1]
SOURCE = LAB.parents[1] / "assets/concepts/ux-900/characters"
OUTPUT = LAB / "assets/ux-900"
WIDTH, HEIGHT = 44, 52
ANCHOR = (20, 49)
CHARACTER_HEIGHT = 48
COLUMNS = 4


def register(source, sole_x, left=0, right=None):
    with Image.open(SOURCE / source) as image:
        crop = image.crop((left, 0, right or image.width, image.height))
    # Remove faint generation halos before resizing, then clip the resampling edge.
    crop.putalpha(crop.getchannel("A").point(lambda alpha: 255 if alpha >= 128 else 0))
    x, y, end_x, end_y = crop.getchannel("A").getbbox()
    scale = CHARACTER_HEIGHT / (end_y - y)
    sprite = crop.crop((x, y, end_x, end_y)).resize(
        (round((end_x - x) * scale), CHARACTER_HEIGHT), Image.Resampling.LANCZOS
    )
    sprite.putalpha(sprite.getchannel("A").point(lambda alpha: 255 if alpha >= 128 else 0))
    cell = Image.new("RGBA", (WIDTH, HEIGHT))
    dx = ANCHOR[0] - round((sole_x - left - x) * scale)
    dy = ANCHOR[1] - CHARACTER_HEIGHT
    assert 0 <= dx and dx + sprite.width <= WIDTH
    cell.alpha_composite(sprite, (dx, dy))
    assert cell.getchannel("A").getbbox()[3] == ANCHOR[1]
    return cell


def build():
    poses = "handoff-key-poses.png"
    # Sole centers are keyed in the source, independent of props and silhouettes.
    giver_idle = register("w-02.png", 232)
    receiver_idle = register("s-01.png", 190)
    carried = register(poses, 161, 50, 270)
    contact = register(poses, 440, 310, 560)
    passing = register(poses, 693, 600, 820)
    reach = register(poses, 982, 865, 1130)
    give = register(poses, 1278, 1180, 1430)
    receive = register(poses, 1510, 1430, 1640)
    empty = register(poses, 1793, 1670, 1900)
    received = register(poses, 2017, 1910, 2135)

    groups = [
        ("giver-idle", "east", True, [("carrying", 600, giver_idle)]),
        ("receiver-idle", "west", True, [("ready", 600, receiver_idle)]),
        ("walk", "east", True, [("contact", 120, contact), ("passing", 100, passing)]),
        ("face", "east", False, [("planted", 100, carried)]),
        ("give", "east", False, [
            ("reach", 120, reach), ("contact", 100, give), ("release", 120, empty),
        ]),
        ("receive", "west", False, [
            ("ready", 120, receiver_idle), ("contact", 100, receive), ("retract", 120, received),
        ]),
        ("giver-settle", "east", False, [("empty", 160, empty)]),
        ("receiver-settle", "west", False, [("holding", 160, received)]),
    ]
    size = (WIDTH * COLUMNS, HEIGHT * ((sum(len(group[3]) for group in groups) + COLUMNS - 1) // COLUMNS))
    atlas = Image.new("RGBA", size)
    frames, tags, registrations, clips = [], [], [], {}
    for tag, facing, loop, poses in groups:
        start = len(frames)
        clips[tag] = {"loop": loop}
        for pose, duration, cell in poses:
            i = len(frames)
            x, y = i % COLUMNS * WIDTH, i // COLUMNS * HEIGHT
            atlas.alpha_composite(cell, (x, y))
            rect = {"x": 0, "y": 0, "w": WIDTH, "h": HEIGHT}
            frames.append({
                "filename": f"{tag}/{pose}",
                "frame": dict(rect, x=x, y=y),
                "rotated": False,
                "trimmed": False,
                "spriteSourceSize": rect,
                "sourceSize": {"w": WIDTH, "h": HEIGHT},
                "duration": duration,
            })
            registrations.append({"footAnchor": ANCHOR, "facing": facing})
        tags.append({"name": tag, "from": start, "to": len(frames) - 1, "direction": "forward"})

    atlas.save(OUTPUT / "test-atlas.png")
    write("test-atlas.json", {
        "frames": frames,
        "meta": {"image": "test-atlas.png", "size": dict(zip(("w", "h"), size)), "frameTags": tags},
    })
    write("manifest.json", {
        "version": 1,
        "kind": "test atlas",
        "logicalCharacterHeight": CHARACTER_HEIGHT,
        "tileSize": 16,
        "frames": registrations,
        "clips": clips,
        "walk": {"rearSoleX": -10, "frontSoleX": 8, "passingSoleX": 0, "plantedRearSoleX": -4, "steps": 3},
        "handoff": {"giverFromReceiver": [-30, 0], "giverSocket": [20, -17], "receiverSocket": [-10, -17]},
    })


def write(filename, value):
    (OUTPUT / filename).write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    build()
