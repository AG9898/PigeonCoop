export const width = 192;
export const height = 112;

const actorCues = {
  'stale-contact': {badge: '?', color: '#e0e6ea', muted: true, label: 'Contact unknown'},
  cancelled: {badge: '×', color: '#e1d8c9', muted: true, label: 'Visit cancelled'},
  superseded: {badge: 'NEW', color: '#a9ebdb', label: 'Visit superseded by a new report'},
};

export function sceneCueText(scene) {
  const labels = [];
  for (const actor of scene.actors) {
    const cue = actorCues[actor.cue];
    if (cue) labels.push(`${actor.id.toUpperCase()} · ${cue.label}`);
  }
  if (scene.motion === 'reduced') labels.push('Reduced motion');
  return labels.join(' / ');
}

function paintGround(context) {
  context.fillStyle = '#a2aa7d';
  context.fillRect(0, 0, width, height);
  for (let y = 16; y < height; y += 16) {
    for (let x = 0; x < width; x += 16) {
      const onPath = y >= 64 && y < 96 && x >= 16 && x < 176;
      context.fillStyle = onPath ? '#e5d3a1' : (x + y) % 32 ? '#b4bc8e' : '#b0b98a';
      context.fillRect(x, y, 15, 15);
    }
  }
  context.fillStyle = '#8f925f';
  context.fillRect(16, 85, 160, 1);
}

function paintPlate(context, text, x, y, color) {
  const w = Math.ceil(context.measureText(text).width) + 8;
  context.fillStyle = color;
  context.fillRect(x, y, w, 13);
  context.fillStyle = '#18231f';
  context.fillRect(x + 1, y + 1, w - 2, 11);
  context.fillStyle = color;
  context.fillText(text, x + 4, y + 9);
}

function paintCues(context, scene) {
  context.font = 'bold 8px monospace';
  if (scene.mode === 'replay') {
    const blue = '#b9dcff';
    context.strokeStyle = blue;
    context.strokeRect(2.5, 2.5, width - 5, height - 5);
    paintPlate(context, `REPLAY ${scene.time_ms}ms`, 6, 6, blue);
  }
  if (scene.motion === 'reduced') {
    paintPlate(context, 'REDUCED MOTION', 111, 6, '#e1edcf');
  }
  for (const actor of scene.actors) {
    const cue = actorCues[actor.cue];
    if (cue) {
      const [x, y] = actor.position;
      const halfWidth = Math.ceil((context.measureText(cue.badge).width + 8) / 2);
      paintPlate(context, cue.badge, x - halfWidth, y - actor.foot_anchor[1] - 12, cue.color);
    }
  }
}

function createCueAtlas(createCanvas, atlas) {
  // Pack the original and a muted copy together so both adapters keep the same
  // pixel geometry and alpha, including on Canvas backends without filters.
  const canvas = createCanvas(atlas.width, atlas.height * 2);
  const context = canvas.getContext('2d', {willReadFrequently: true});
  context.drawImage(atlas, 0, 0);
  const muted = context.getImageData(0, 0, atlas.width, atlas.height);
  for (let i = 0; i < muted.data.length; i += 4) {
    const lightness = 0.2126 * muted.data[i] + 0.7152 * muted.data[i + 1] + 0.0722 * muted.data[i + 2];
    const grey = 24 + lightness * 0.78;
    muted.data.fill(grey, i, i + 3);
  }
  context.putImageData(muted, 0, atlas.height);
  return canvas;
}

export function createCanvasPair(canvas, atlas) {
  const cueAtlas = createCueAtlas((w, h) => {
    const resource = document.createElement('canvas');
    resource.width = w;
    resource.height = h;
    return resource;
  }, atlas);
  const context = canvas.getContext('2d');
  context.imageSmoothingEnabled = false;
  return scene => {
    paintGround(context);
    for (const {source, position, foot_anchor, cue} of scene.actors) {
      const {x, y, w, h} = source;
      const sourceY = actorCues[cue]?.muted ? y + atlas.height : y;
      context.drawImage(cueAtlas, x, sourceY, w, h,
        position[0] - foot_anchor[0], position[1] - foot_anchor[1], w, h);
    }
    paintCues(context, scene);
  };
}

export async function createPixiPair(PIXI, canvas, atlas, atlasData) {
  if (PIXI.VERSION !== '8.22.0') throw new Error('Expected PixiJS 8.22.0');
  const renderer = new PIXI.CanvasRenderer();
  await renderer.init({canvas, width, height, antialias: false});
  const stage = new PIXI.Container();
  const {createCanvas} = PIXI.DOMAdapter.get();
  const ground = createCanvas(width, height);
  paintGround(ground.getContext('2d'));
  const groundTexture = new PIXI.Texture({
    source: new PIXI.CanvasSource({resource: ground, scaleMode: 'nearest'}),
  });
  stage.addChild(new PIXI.Sprite(groundTexture));
  const atlasCanvas = createCueAtlas(createCanvas, atlas);
  const atlasSource = new PIXI.CanvasSource({resource: atlasCanvas, scaleMode: 'nearest'});
  const frames = [0, atlas.height].flatMap(offset =>
    atlasData.frames.map(({frame: {x, y, w, h}}) =>
      new PIXI.Texture({source: atlasSource, frame: new PIXI.Rectangle(x, y + offset, w, h)})));
  const sprites = [0, 1].map(() => {
    const sprite = new PIXI.AnimatedSprite(frames, false);
    stage.addChild(sprite);
    return sprite;
  });
  const overlay = createCanvas(width, height);
  const overlayContext = overlay.getContext('2d');
  const overlayTexture = new PIXI.Texture({
    source: new PIXI.CanvasSource({resource: overlay, scaleMode: 'nearest'}),
  });
  stage.addChild(new PIXI.Sprite(overlayTexture));

  function draw(scene) {
    for (const [index, actor] of scene.actors.entries()) {
      const sprite = sprites[index];
      const frameOffset = actorCues[actor.cue]?.muted ? atlasData.frames.length : 0;
      sprite.gotoAndStop(actor.frame + frameOffset);
      sprite.position.set(actor.position[0] - actor.foot_anchor[0], actor.position[1] - actor.foot_anchor[1]);
    }
    overlayContext.clearRect(0, 0, width, height);
    paintCues(overlayContext, scene);
    overlayTexture.source.update();
    renderer.render(stage);
  }

  function destroy() {
    stage.destroy({children: true});
    for (const frame of frames) frame.destroy();
    atlasSource.destroy();
    groundTexture.destroy(true);
    overlayTexture.destroy(true);
    renderer.destroy();
  }

  return {draw, destroy};
}
