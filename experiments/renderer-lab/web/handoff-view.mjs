import {createCanvasPair, createPixiPair, sceneCueText} from './handoff-draw.mjs';
import {createHandoffSampler, durationMs} from './handoff-sampler.mjs';

const byId = id => document.getElementById(id);
const cursor = byId('cursor');
const play = byId('play');
const scenario = byId('scenario');
const reduced = byId('reduced');
const motionPreference = matchMedia('(prefers-reduced-motion: reduce)');
reduced.checked = motionPreference.matches;
const params = new URLSearchParams(location.search);
const renderer = params.get('renderer') ?? 'pixi-canvas';
const capture = params.get('capture') === '1';

async function readAsset(name, format) {
  const response = await fetch(`/assets/ux-900/${name}`);
  if (!response.ok) throw new Error(`Missing handoff asset ${name}`);
  return response[format]();
}

async function createDrawer(atlas, canvas) {
  if (renderer === 'canvas') return createCanvasPair(canvas, atlas);
  const bundle = new Promise((resolve, reject) => {
    const script = document.createElement('script');
    script.src = '/pixi-8.22.min.js';
    script.onload = resolve;
    script.onerror = () => reject(new Error('Prepare the pinned PixiJS bundle with scripts/prepare-assets.mjs.'));
    document.head.appendChild(script);
  });
  const [data] = await Promise.all([readAsset('test-atlas.json', 'json'), bundle]);
  // This dedicated page drives rendering explicitly, including in interactive
  // mode. Prevent Pixi's renderer scheduler from starting its own RAF loop.
  globalThis.PIXI.Ticker.system.autoStart = false;
  globalThis.PIXI.Ticker.system.stop();
  const {draw} = await createPixiPair(globalThis.PIXI, canvas, atlas, data);
  return draw;
}

async function start() {
  const atlas = new Image();
  atlas.src = '/assets/ux-900/test-atlas.png';
  const [sampler] = await Promise.all([
    readAsset('presentation.wasm', 'arrayBuffer').then(createHandoffSampler), atlas.decode(),
  ]);
  const draw = await createDrawer(atlas, byId('scene'));
  function show(time) {
    const scene = sampler(time, scenario.value, reduced.checked);
    draw(scene);
    cursor.value = scene.time_ms;
    const cues = sceneCueText(scene);
    byId('cue-label').hidden = !cues;
    byId('cues').hidden = !cues;
    for (const [id, value] of Object.entries({
      time: `${scene.time_ms} ms`,
      status: scene.status,
      coverage: scene.owner_contact ? 'Current in fixture' : 'Stale · outcome unknown',
      report: scene.report,
      phase: scene.phase,
      paper: scene.paper,
      cues,
    })) byId(id).textContent = value;
    return scene;
  }

  if (capture) {
    // No initial draw or playback listeners. Each call renders exactly once.
    globalThis.handoff = {
      seek({time, fixture = 'normal', reducedMotion = false}) {
        scenario.value = fixture;
        reduced.checked = reducedMotion;
        return show(time);
      },
    };
    return;
  }

  let animation = null;
  function pause() {
    if (animation !== null) cancelAnimationFrame(animation);
    animation = null;
    play.textContent = 'Play';
  }

  cursor.addEventListener('input', () => { pause(); show(Number(cursor.value)); });
  scenario.addEventListener('change', () => { pause(); show(0); });
  reduced.addEventListener('change', () => show(Number(cursor.value)));
  motionPreference.addEventListener('change', event => {
    reduced.checked = event.matches;
    show(Number(cursor.value));
  });
  play.addEventListener('click', () => {
    if (animation !== null) { pause(); return; }
    const initial = Number(cursor.value) === durationMs ? 0 : Number(cursor.value);
    const startTime = performance.now();
    const tick = now => {
      const time = Math.min(durationMs, initial + now - startTime);
      show(time);
      if (time < durationMs) animation = requestAnimationFrame(tick);
      else pause();
    };
    play.textContent = 'Pause';
    animation = requestAnimationFrame(tick);
  });
  show(0);
}

start().catch(error => {
  byId('error').textContent = error.message;
  play.disabled = true;
});
