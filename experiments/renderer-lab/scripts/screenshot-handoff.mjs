// From experiments/renderer-lab:
// systemd-run --user --scope -p MemoryMax=2G node scripts/screenshot-handoff.mjs
import {access, mkdir} from 'node:fs/promises';
import {fileURLToPath} from 'node:url';
import {chromium} from 'playwright';
import {startServer} from './serve.mjs';

const chrome = '/usr/bin/google-chrome';
const output = new URL('../evidence/ux-900-handoff/', import.meta.url);
const shots = [
  ['01-walk-contact', 460],
  ['02-walk-passing', 580],
  ['03-walk-next-contact', 680],
  ['04-feet-planted', 900],
  ['05-reach', 1040],
  ['06-paper-contact', 1140],
  ['07-release-receive', 1260],
  ['08-settled', 1500],
  ['09-stale-contact', 1140, 'stale'],
  ['10-cancelled', 1160, 'cancelled'],
  ['11-superseded', 1140, 'superseded'],
  ['12-reduced-motion', 1140, 'normal', true],
];

const captureBudgetMs = 40_000;
const overallLimitMs = 45_000;
const started = performance.now();
const hardStop = setTimeout(() => {
  console.error('Handoff capture exceeded the 45-second limit, including cleanup.');
  process.exit(1);
}, overallLimitMs);

let server;
let browser;
let captureTimer;
let expired = false;
try {
  await access(chrome);
  await access(new URL('../web/pixi-8.22.min.js', import.meta.url)).catch(() => {
    throw new Error('Prepare the pinned PixiJS bundle with npm ci and node scripts/prepare-assets.mjs.');
  });
  await mkdir(output, {recursive: true});
  server = await startServer();
  browser = await chromium.launch({executablePath: chrome, headless: true, timeout: 10_000});

  const deadline = new Promise((_, reject) => {
    captureTimer = setTimeout(() => {
      expired = true;
      reject(new Error('Handoff capture exceeded its 40-second capture budget.'));
    }, Math.max(0, captureBudgetMs - (performance.now() - started)));
  });

  async function capture() {
    const page = await browser.newPage({
      viewport: {width: 1024, height: 600},
      deviceScaleFactor: 1,
    });
    page.setDefaultTimeout(8_000);
    await page.goto(`http://127.0.0.1:${server.address().port}/handoff?capture=1`);
    await page.waitForFunction(
      () => Boolean(globalThis.handoff || document.querySelector('#error')?.textContent),
      undefined,
      {polling: 50},
    );
    const error = await page.locator('#error').textContent();
    if (error) throw new Error(error);

    for (const [name, time, fixture, reducedMotion] of shots) {
      if (expired) return;
      await page.evaluate(options => globalThis.handoff.seek(options), {time, fixture, reducedMotion});
      if (expired) return;
      const path = fileURLToPath(new URL(`${name}.png`, output));
      await page.screenshot({path});
      console.log(`Captured ${name}.png (${time} ms)`);
    }
  }

  await Promise.race([capture(), deadline]);
} finally {
  clearTimeout(captureTimer);
  try {
    const cleanup = await Promise.allSettled([
      browser?.close(),
      server && new Promise((resolve, reject) => {
        server.close(error => error ? reject(error) : resolve());
        server.closeAllConnections();
      }),
    ]);
    const errors = cleanup.filter(result => result.status === 'rejected');
    if (errors.length) throw new AggregateError(errors.map(result => result.reason), 'Capture cleanup failed');
  } finally {
    clearTimeout(hardStop);
  }
}
