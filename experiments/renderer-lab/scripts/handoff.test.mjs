import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import test from 'node:test';
import {normalizeAtlas, sampleAtlas} from './atlas-contract.mjs';
import {sceneCueText} from '../web/handoff-draw.mjs';
import {createHandoffSampler} from '../web/handoff-sampler.mjs';

const root = new URL('../assets/ux-900/', import.meta.url);
const read = name => readFile(new URL(name, root));
const bytes = await read('test-atlas.png');
const data = JSON.parse(await read('test-atlas.json'));
const manifest = JSON.parse(await read('manifest.json'));
const sample = await createHandoffSampler(await read('presentation.wasm'));
const atlas = normalizeAtlas(data, manifest.frames[0].footAnchor);

test('test atlas and manifest agree with the RGBA PNG dimensions and Rust draw commands', () => {
  assert.equal(bytes.subarray(12, 16).toString(), 'IHDR');
  assert.equal(bytes[25], 6); // PNG RGBA.
  assert.deepEqual(atlas.size, {w: bytes.readUInt32BE(16), h: bytes.readUInt32BE(20)});
  assert.equal(manifest.frames.length, atlas.frames.length);
  assert.deepEqual(Object.keys(manifest.clips), Object.keys(atlas.clips));
  assert.equal(new Set(data.frames.map(({filename}) => filename)).size, atlas.frames.length);
  assert.deepEqual(data.meta.frameTags.flatMap(({from, to}) =>
    Array.from({length: to - from + 1}, (_, index) => from + index)),
    atlas.frames.map(({index}) => index));
  const drawn = new Set();
  for (let t = 0; t <= 1600; t += 10) {
    for (const actor of sample(t).actors) {
      drawn.add(actor.frame);
      assert.deepEqual(actor.source, atlas.frames[actor.frame].source);
      assert.deepEqual(actor.foot_anchor, manifest.frames[actor.frame].footAnchor);
      assert.equal(actor.facing, manifest.frames[actor.frame].facing);
    }
  }
  assert.equal(drawn.size, data.frames.length);
});

test('paired clips share the exported unequal durations and remain seekable', () => {
  for (const elapsed of [339, 120, 219, 119, 220, 0, 121, 119]) {
    const [giver, receiver] = sample(1000 + elapsed).actors;
    for (const [clip, actor] of [['give', giver], ['receive', receiver]]) {
      assert.equal(actor.frame, sampleAtlas(atlas, clip, elapsed, manifest.clips[clip].loop).index);
    }
  }
  assert.throws(() => sample(Infinity));
  assert.throws(() => sample(0, 'unknown'));
});

test('WASM emits static cues at the screenshot cursors', () => {
  for (const time of [460, 580, 680, 900, 1040, 1140, 1260, 1500]) {
    const scene = sample(time);
    assert.equal(scene.mode, 'replay');
    assert.equal(scene.motion, 'full');
    assert.deepEqual(scene.actors.map(actor => actor.cue), ['none', 'none']);
  }
  for (const [time, fixture, reduced, cues, label] of [
    [1140, 'stale', false, ['none', 'stale-contact'], 'S-01 · Contact unknown'],
    [1160, 'cancelled', false, ['cancelled', 'none'], 'W-02 · Visit cancelled'],
    [1140, 'superseded', false, ['superseded', 'none'], 'W-02 · Visit superseded by a new report'],
    [1140, 'normal', true, ['none', 'none'], 'Reduced motion'],
  ]) {
    const scene = sample(time, fixture, reduced);
    assert.equal(scene.mode, 'replay');
    assert.equal(scene.motion, reduced ? 'reduced' : 'full');
    assert.deepEqual(scene.actors.map(actor => actor.cue), cues);
    assert.equal(sceneCueText(scene), label);
    assert.equal(scene.phase, reduced ? 'settled' : 'interrupted');
  }
});

test('WASM selects cues at observation boundaries on forward and reverse seeks', () => {
  for (const [fixture, cut, index, cue] of [
    ['stale', 520, 1, 'stale-contact'],
    ['cancelled', 1160, 0, 'cancelled'],
    ['superseded', 520, 0, 'superseded'],
  ]) {
    for (const reduced of [false, true]) {
      for (const [time, expected] of [[cut - 1, 'none'], [cut, cue], [cut + 1, cue], [cut - 1, 'none']]) {
        assert.equal(sample(time, fixture, reduced).actors[index].cue, expected);
      }
    }
  }
  const stale = sample(1899, 'stale');
  const reconnected = sample(1900, 'stale');
  assert.equal(stale.actors[1].cue, 'stale-contact');
  assert.equal(reconnected.actors[1].cue, 'none');
  assert.deepEqual(reconnected.actors[1].position, stale.actors[1].position);
});

if (process.env.HANDOFF_NATIVE_SNAPSHOTS) {
  test('WASM and native Rust yield identical poses and observed state in reverse seek order', async () => {
    const native = JSON.parse(await readFile(process.env.HANDOFF_NATIVE_SNAPSHOTS, 'utf8'));
    assert.equal(native.length, 1768);
    for (const [scenario, reduced, expected] of native.reverse()) {
      assert.deepEqual(sample(expected.time_ms, scenario, reduced), expected);
    }
  });
}
