"""Check real atlas pixels after export, including the registered contact points."""
import json
from PIL import Image

from pathlib import Path

ROOT = Path(__file__).resolve().parents[1] / "assets/ux-900"
data = json.loads((ROOT / "test-atlas.json").read_text())
manifest = json.loads((ROOT / "manifest.json").read_text())
atlas = Image.open(ROOT / data["meta"]["image"])
assert atlas.mode == "RGBA" and atlas.size == tuple(data["meta"]["size"].values())

poses = {}
for frame, registration in zip(data["frames"], manifest["frames"], strict=True):
    x, y, w, h = (frame["frame"][key] for key in ("x", "y", "w", "h"))
    assert 0 <= x < x + w <= atlas.width and 0 <= y < y + h <= atlas.height
    assert frame["duration"] > 0 and not frame["rotated"] and not frame["trimmed"]
    foot_x, foot_y = registration["footAnchor"]
    assert 0 < foot_x < w and 0 < foot_y < h
    assert registration["facing"] in ("east", "west")
    alpha = atlas.crop((x, y, x + w, y + h)).getchannel("A")
    assert alpha.getextrema() == (0, 255) and not any(alpha.histogram()[1:255])
    assert alpha.getbbox()[1::2] == (foot_y - manifest["logicalCharacterHeight"], foot_y)
    poses[frame["filename"]] = alpha, foot_x, foot_y


def solid(name, dx, dy):
    alpha, foot_x, foot_y = poses[name]
    return alpha.getpixel((foot_x + dx, foot_y + dy)) == 255


walk = manifest["walk"]
for name, sole in [
    ("walk/contact", "rearSoleX"),
    ("walk/contact", "frontSoleX"),
    ("walk/passing", "passingSoleX"),
    ("face/planted", "plantedRearSoleX"),
]:
    assert solid(name, walk[sole], -1), (name, sole)
assert poses["walk/contact"][0].tobytes() != poses["walk/passing"][0].tobytes()

pair = manifest["handoff"]
assert [a + b for a, b in zip(pair["giverFromReceiver"], pair["giverSocket"], strict=True)] == pair["receiverSocket"]
gx, gy = pair["giverSocket"]
rx, ry = pair["receiverSocket"]
# The giver socket is at the paper's outer boundary. The adjacent two-pixel
# neighborhood admits the stair-stepped edge while requiring the receiver's hand.
assert any(solid("give/contact", gx - dx, gy + dy) for dx in (1, 2) for dy in (-1, 0, 1))
assert solid("receive/contact", rx, ry)
print(f"Checked {len(poses)} RGBA frames, soles and contact seam in the {atlas.width}×{atlas.height} test atlas.")
