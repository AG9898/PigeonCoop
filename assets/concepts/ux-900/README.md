# Cedar Index workspace studies

Cedar Index is a synthetic fixture shared by the desktop and 80×24 terminal
studies. S-01 is the Claude Code owner, W-02 is the selected worker and IDX-102
is their selected task. The recorded example links `src/index.rs`,
`cargo test index`, its result and a reported paper handoff. W-03 adds a
separate recorded session in the larger courtyard. The original
[review draft](../ux-900-draft/README.md) remains available.

| Study | Design brief | Source |
| --- | --- | --- |
| [Single-task workspace](compositions/single-task.png) | One Work desk and a wide inspector. Show the reported action, task prerequisites and captured command output. | The two session cutouts, Work, tree, plant, rocks and both tiles below, composed on a 12×11 tile field. |
| [Multi-session workspace](compositions/multi-session.png) | Open room for three sessions and the Plan, Work and Check desks. Keep selected evidence readily visible. | Session cutouts, W-02’s walk key pose, the three desks, tree, plant, rocks and both tiles below, composed on a 19×13 tile field. |
| [Scene state review](compositions/scene-states.png) | Read review waiting, failure, stale contact, replay, simulation and fallback inside the scene. | Independent actor/desk/tile PNGs below, including the standing W-02 from the settle key pose. Markers and text are composed over them. |
| [48 vs 64 px](compositions/scale-comparison.png) | Compare the same pair and foot positions on 16 px tiles at 2× zoom. | W-02, S-01 and paving PNGs below. The outlined tile is 16 logical px (32 screen px). |
| [80×24 terminal screens](terminal/terminal-80x24.txt) | Show running, review, failure, stale contact, replay, mock, reduced motion, and ASCII command focus. | Text study based on the same Cedar Index run, adapted from [the draft terminal set](../ux-900-draft/terminal-80x24.txt). Captions outside each frame do not count toward the grid. |
| [README.md](README.md) | Record choices, review observations and provenance. | UX-900 draft feedback and final checks. |

Art comes from built-in ImageGen. The desktop studies assemble those PNGs at
integer zoom with native sans-serif labels and monospace evidence. Square ground
tiles and low tables share an elevated three-quarter viewpoint. Session
silhouettes and station art are independently placed, so a Review desk can
appear for a review gate and a Check desk can appear for failed verification.
No scene event, station or pose initiates execution.

## Review notes

- **Character fidelity and scene scale.** The 2026-12-07 review favored the
  first draft's compact proportions, finer stepped outlines and layered shading
  over the strict low-resolution study. In the
  [single-task study](compositions/single-task.png) and
  [size comparison](compositions/scale-comparison.png), 48 logical px on 16 px
  tiles keeps the figure's hair, cuffs, satchel and paper readable at 2× zoom.
  Use 64 logical px for a focused pair where the gesture takes priority over
  space for movement and additional sessions.
- **State in the courtyard.** Review holds the paper at the Review desk with
  an amber pause marker. Failure shows a planted W-02 at Check on a red plate
  with an exclamation mark. Stale contact leaves the last positions visible and
  greys S-01 with a question mark. Replay marks the historical Patch pose with a
  blue rewind marker and an in-scene timestamp. The mock scene has an in-scene
  label, a dashed frame and fixture markers. The fallback panel combines a
  stationary W-02 with a labeled neutral S-01 token.
- **80×24.** The overview gives session glyphs one optional row. The
  ASCII command-focus case gives output the width and keeps identity and
  the selected action in text. `g` toggles the row in the proposed client.
  Each frame is 80 columns by 24 rows with single-cell line/block glyphs.
- **Known limitations.** The walk study shows a long contact stride and a
  tucked passing pose with a common foot baseline. It covers one direction and
  one contact/passing pair. UI-RUN-902 owns the complementary poses, registered
  test atlas, frame cleanup and in-motion checks. The static studies leave
  native viewer rendering, playback and keyboard behavior to implementation
  verification.

## Raster sources and prompts

The revised characters come from built-in ImageGen. Their saved source paths
are relative to `~/.codex/generated_images/01a25166-db10-7f23-af93-85c279d3711d/`.
The [first-draft handoff strip](../ux-900-draft/interaction-clip-keyposes.png)
and [running workspace](../ux-900-draft/desktop-workspace-running.png) set the
fidelity. The three individual cutouts share a 448×640 RGBA canvas and 576 px
figure height. The handoff strip retains its generated frame. The courtyard
compositor resamples the art from its visible alpha bounds and uses handoff
poses for the walk and planted worker where indicated.

The four character prompts used the following shared suffix.

```text
Match the FIRST draft reference closely: detailed small stepped pixels, layered shading clusters, dark fine outlines, big head and compact body, boots and visible upper planes in elevated 3/4 top-down orthographic square-aligned camera. Match first draft proportions and illustrative pixel density exactly; avoid oversized coarse pixel blocks, gradients, glossy vector look, diamond perspective or a floor. True transparent alpha all around, no checkerboard, no shadows, no text, no connector lines.
```

### [characters/handoff-key-poses.png](characters/handoff-key-poses.png)

Saved source `exec-63c832e0-5a44-450b-9935-cb305f064b65.png`  
Reference inputs. First-draft handoff strip and running workspace.

```text
Use case: stylized-concept. Create a wide, six-group key-pose strip, matching the layout and identities of the first image. Left to right: 1 standing holding paper, 2 rightward walk contact (long split stride, forward heel at common baseline, trailing boot toe back), 3 clearly DIFFERENT passing pose (upright body over a planted straight support leg, bent lifted swing leg tucked directly beneath hips, both boots close horizontally, no forward stride), 4 planted right-facing with paper extended, 5 paired left worker handing one cream sheet to left-facing green owner with orange-tied dark bun, 6 paired after handoff with green owner holding the only sheet. Identical W-02 head and body scale across all poses; green owner same scale. Common foot baseline across every group, at least one sole touches it, generous blank gutters between groups, no guides/dividers/labels. Show eight complete figures across all six groups.
```

### [characters/s-01.png](characters/s-01.png)

Saved source `exec-7962c129-d5dd-47b9-947e-b79090f153c6.png`  
Reference inputs. First-draft handoff strip and running workspace.

```text
Use case: stylized-concept. Create a single isolated full-body S-01, same scale and proportions and camera as W-02. Match the right-hand character from the courtyard draft: dark hair bun with ORANGE tie, green clothes, cream sleeves, tan satchel, dark trousers and brown boots. Standing in three-quarter view facing left, empty hands ready together at the waist to receive the paper. Entire figure with clear margins.
```

### [characters/w-02.png](characters/w-02.png)

Saved source `exec-9c055324-defe-4fcf-943b-d345959609d1.png`  
Reference inputs. First-draft handoff strip and running workspace.

```text
Use case: stylized-concept. Create a single isolated full-body W-02 in a planted three-quarter stance facing right, holding the small cream paper ready at the chest, matching the leftmost pose of the draft sheet. Tousled chestnut hair, teal jacket with pale cuffs, tan satchel, charcoal trousers and brown boots. Entire figure with clear margins.
```

### [characters/w-03.png](characters/w-03.png)

Saved source `exec-5a56029f-11d2-4ad5-b5b8-d4cb2d248980.png`  
Reference inputs. First-draft handoff strip for fidelity and the [prior W-03 cutout](#prior-w-03-reference) for costume and identity.

```text
Use case: stylized-concept. Create a single isolated full-body W-03 in a planted, relaxed three-quarter stance facing left. First reference sets head/body proportions and fidelity. Second image sets identity ONLY: dark rounded curls, ochre vest with pocket, brick-red sleeves, navy trousers and dark boots. Match the compact chibi team proportions from the FIRST reference. Entire figure with clear margins.
```

### Prior W-03 reference

The previous cutout used for W-03's identity is
`exec-17b6a281-e799-42db-bad9-5cecb18a1759.png` in the original generation
directory below.

The existing prop, station and terrain source paths are relative to
`~/.codex/generated_images/01a25158-5d23-7152-9fd1-343236d7b2b5/`.

### [props/plant.png](props/plant.png)

Saved source `exec-9841d261-a4e2-4e50-825f-36696c8b0843.png`  
Reference input. Text prompt only.

```text
A single small terracotta flowerpot with five broad sage and olive leaves. This is the only object in the image, centered and isolated. Original chunky pixel sprite with limited shades, slightly elevated front-facing orthographic view. Real transparent alpha around it, no painted checkerboard, no shadow, no background, no ground, no platform, no shelves, no buildings, no people, no animals, no birds, no additional objects or furniture.
```

### [props/rocks.png](props/rocks.png)

Saved source `exec-3bf772fb-054f-4a3e-b012-9737326b524f.png`  
Reference input. Text prompt only.

```text
Two small adjacent plain slate-grey rocks, original 16-bit pixel-art sprite, neutral grey with three flat shades. Viewed from an elevated front-facing three-quarter viewpoint, centered and isolated, together form one compact prop. Transparent alpha around them, no ground, no cast shadow, no objects, no buildings, no animals, no checkerboard.
```

### [props/tree.png](props/tree.png)

Saved source `exec-62468883-e521-4290-932c-029d5e4927a9.png`  
Reference input. Text prompt only.

```text
One compact deciduous courtyard tree, original 16-bit pixel art. Short dark brown trunk and a broadly round sage green foliage canopy with clustered flat blocks and few shades, slightly top-down front-facing orthographic camera. Ground is absent. The one tree is centered and isolated on genuinely transparent alpha. No objects, buildings, animals, lettering, cast shadow or painted checkerboard.
```

### [stations/check.png](stations/check.png)

Saved source `exec-bc8e8f04-0630-4a8f-ad49-dcfae84d4a3d.png`  
Reference input. [Retained V2 concept](../pigeoncoop-character-v2-draft.png) for the style and viewpoint.

```text
Original PigeonCoop pixel art, scene asset for Cedar Index. Single object, centered, fills most canvas with clear margins. Genuine transparent alpha, no painted checkerboard, no ground, no cast shadow, no lettering or connectors. Elevated three-quarter top-down orthographic, camera faces front with horizontal front edge and vertical sides for any furniture, square axis-aligned layout, no diamond isometric or diagonal vanishing points. Crisp chunky grid pixel clusters, flat color fills, 2–3 shades per material, no gradients or anti-aliased illustration. One low rectangular wood Check desk with a cream checklist bearing two muted slate ticks and a tiny slate instrument. Warm timber. Orthographic square aligned top and front, legs visible. Desk shape width about twice overall height.
```

### [stations/plan.png](stations/plan.png)

Saved source `exec-96fda376-405f-4f51-89fc-dbc89c4f2470.png`  
Reference input. [Retained V2 concept](../pigeoncoop-character-v2-draft.png) for the style and viewpoint.

```text
Original PigeonCoop pixel art, scene asset for Cedar Index. Single object, centered, fills most canvas with clear margins. Genuine transparent alpha, no painted checkerboard, no ground, no cast shadow, no lettering or connectors. Elevated three-quarter top-down orthographic, camera faces front with horizontal front edge and vertical sides for any furniture, square axis-aligned layout, no diamond isometric or diagonal vanishing points. Crisp chunky grid pixel clusters, flat color fills, 2–3 shades per material, no gradients or anti-aliased illustration. One low rectangular wood Plan desk with one unfolded cream blueprint showing a square diagram and modest pencil. Warm timber. Orthographic square aligned top and front, legs visible. Desk shape width about twice overall height.
```

### [stations/review.png](stations/review.png)

Saved source `exec-3e9117e6-6dfc-4b32-8ae2-a040e3c9b6ff.png`  
Reference input. [Plan desk](stations/plan.png) for proportions.

```text
A single small warm oak review desk, rectangular, viewed slightly from above with straight horizontal front and parallel square-aligned sides. On the surface: precisely one open cream ledger and one closed sage folio. Bare tabletop behind them, low visible rectangular legs. This is ONE isolated original pixel-art prop only. No people, no animals, no birds, no signage, no buildings, no shelving, no text, no ground, no other objects. True alpha surrounding the object and under the desk, no checkerboard. Chunky pixels with a limited amber and brown ramp, same proportions as the reference desk.
```

### [stations/work.png](stations/work.png)

Saved source `exec-b33e7caa-4ce9-4a40-9373-d5700b665530.png`  
Reference input. [Plan desk](stations/plan.png) for proportions.

```text
A single small warm oak workshop desk, rectangular, viewed slightly from above with straight horizontal front and parallel square-aligned sides. On the surface: precisely one steel mallet and one shallow parts tray. Bare tabletop behind them, low visible rectangular legs. This is ONE isolated original pixel-art prop only. No people, no animals, no birds, no signage, no buildings, no shelving, no text, no ground, no other objects. True alpha surrounding the object and under the desk, no checkerboard. Chunky pixels with a limited amber and brown ramp, same proportions as the reference desk.
```

### [tiles/grass.png](tiles/grass.png)

Saved source `exec-176e5d23-42ff-4e9b-84df-df84147a7e65.png`  
Reference input. Text prompt only.

```text
One top-down square ground texture tile for a pixel-art garden path editor. Only a square patch of muted sage grass with three small pixel clumps. Axis-aligned flat square like a map cell, no bevel and no angled perspective. Center the square on a transparent alpha canvas with ample empty margins. Muted greens and low contrast. Empty surface, no animals, people, furniture, buildings, objects, text, or painted checkerboard. Use large crisp pixel clusters.
```

### [tiles/paving.png](tiles/paving.png)

Saved source `exec-3f5d097d-6cbb-4c71-8dfb-b42e1716521b.png`  
Reference input. [Retained V2 concept](../pigeoncoop-character-v2-draft.png) for the style and viewpoint.

```text
Original PigeonCoop pixel art, scene asset for Cedar Index. Single object, centered, fills most canvas with clear margins. Genuine transparent alpha, no painted checkerboard, no ground, no cast shadow, no lettering or connectors. Elevated three-quarter top-down orthographic, camera faces front with horizontal front edge and vertical sides for any furniture, square axis-aligned layout, no diamond isometric or diagonal vanishing points. Crisp chunky grid pixel clusters, flat color fills, 2–3 shades per material, no gradients or anti-aliased illustration. One single isolated complete perfect front-on flat SQUARE ground tile with axis-aligned edges, no extruded sides, warm muted oatmeal flagstone with just two faint blocky flecks and faint slightly darker one-pixel lower and right grout. Tile extends edge to edge within its own square footprint, gently repeatable with itself, absolutely no bevel, no perspective, true alpha surrounding the square.
```
