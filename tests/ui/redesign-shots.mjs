// The screenshots and the caption-free videos of the settings page and the
// tools choice, for docs/shots/ui-redesign/:
//   node tests/ui/redesign-shots.mjs [shots] [video]
import { join } from 'path';
import { copyFileSync, mkdirSync, renameSync, writeFileSync } from 'fs';
import { execFileSync } from 'child_process';
import { ROOT, SIZES, ensureWeb, launch, T, record } from './lib.mjs';

const what = process.argv.slice(2);
await ensureWeb();
const want = k => !what.length || what.includes(k);
const OUT = join(ROOT, 'docs/shots/ui-redesign');
mkdirSync(OUT, { recursive: true });
SIZES.wide = { width: 1920, height: 1080, deviceScaleFactor: 1, mobile: false };
SIZES.laptop = { width: 1366, height: 768, deviceScaleFactor: 1, mobile: false };
SIZES.tablet = { width: 834, height: 1112, deviceScaleFactor: 1.5, mobile: true };

// A browser whose captures show the canvas (headless ones sometimes only
// show the page behind it: a flat picture, a few kB).
const MODES = [
  process.env.UI_GPU_FLAGS || '--enable-features=Vulkan --use-angle=vulkan',
  '--use-angle=gl-egl --use-gl=angle --enable-features=Vulkan',
  '--enable-features=Vulkan --use-angle=vulkan --use-webgpu-adapter=swiftshader --disable-vulkan-surface',
];
async function drawn(size, opts) {
  // The first mode is the fast one: a few tries before the others.
  for (let i = 0; i < 7; i++) {
    process.env.UI_GPU_FLAGS = MODES[Math.max(0, i - 4)];
    const b = await launch(size, opts);
    const t = new T(b, { name: 'redesign', demo: !!opts?.demo, out: join(ROOT, 'out') });
    try {
      await t.open();
      let data = '';
      for (let k = 0; k < 10 && data.length <= 40000; k++) {
        await new Promise(r => setTimeout(r, 1000));
        await t.mouse('mouseMoved', t.w / 2 + k, t.h / 2);
        ({ data } = await b.send('Page.captureScreenshot', { format: 'png' }));
      }
      if (data.length > 40000) {
        // For the tests that read pixels.
        writeFileSync(join(ROOT, 'out/gpu-flags'), process.env.UI_GPU_FLAGS);
        return { b, t };
      }
      console.log(`${size}: blank capture (${data.length}), another browser`);
    } catch (e) { console.log(`${size}: ${e.message}, another browser`); }
    await b.close();
  }
  throw new Error(`${size}: every capture is blank`);
}

// A few things on the canvas, so the page has something behind it.
async function sketch(t) {
  // Fewer points in a video: each one takes a while to glide to.
  const k = t.demo ? 16 : 25;
  const wave = (x, y, w, a, n) => Array.from({ length: k + 1 }, (_, i) => [t.w * (x + (w * i) / k), t.h * (y + a * Math.sin((i / k) * Math.PI * n))]);
  await t.tap('Slot 1');
  await t.drag(wave(0.3, 0.3, 0.4, 0.05, 3), 900);
  await t.tap('Slot 3');
  await t.drag(wave(0.35, 0.45, 0.3, 0.04, 2), 700);
}

if (want('shots')) for (const size of ['wide', 'laptop', 'tablet', 'phone'].filter(z => !process.env.SIZE || process.env.SIZE === z)) {
  const { b, t } = await drawn(size);
  const snap = async label => {
    await new Promise(r => setTimeout(r, 500));
    await t.shot(label);
    copyFileSync(t.shots[t.shots.length - 1], join(OUT, `${size}-${label}.png`));
  };
  try {
    await sketch(t);
    await snap('1-bar-only');
    await t.tap('Settings');
    await snap('2-settings-files');
    if (t.phone) { await t.tap('Search settings'); await new Promise(r => setTimeout(r, 1500)); }
      await t.type('black mode');
    await snap('3-search-black-mode');
    await t.tap('Go to Dark mode');
    await snap('4-found-dark-mode');
    await t.tap('Dark mode');
    await snap('5-dark');
    await t.tap('Dark mode');
    await t.tap('Reticle');
    await snap('6-tools-from-reticle');
    await t.tap('Close settings');
    await t.tap('Tools');
    await snap('7-reticle-open');
    console.log(`shots ${size} ok`);
  } catch (e) {
    await t.shot('failed').catch(() => {});
    console.log(`shots ${size} FAILED ${e.message}`);
    process.exitCode = 1;
  } finally { await b.close(); }
}

if (want('video')) for (const size of ['desktop', 'phone']) {
  const { b, t } = await drawn(size, { demo: true });
  try {
    await record(b, join(OUT, `ui-redesign-${size}.mp4`), async () => {
      await sketch(t);
      await t.tap('Undo');
      await t.tap('Redo');
      await t.tap('Settings');
      await t.beat(1200);
      if (t.phone) { await t.tap('Search settings'); await new Promise(r => setTimeout(r, 1500)); }
      await t.type('black mode');
      await t.beat(900);
      await t.tap('Go to Dark mode');
      await t.beat(1100);
      await t.tap('Dark mode');
      await t.beat(1200);
      await t.tap('Dark mode');
      await t.tap('Reticle');
      await t.beat(900);
      await t.tap('Close settings');
      await t.tap('Tools');
      await t.beat(1000);
      await t.tap('Brush');
      await t.drag(Array.from({ length: 8 }, (_, i) => [t.w * (0.3 + 0.05 * i), t.h * (0.6 + 0.04 * Math.sin(i))]), 900);
      await t.tap('Settings');
      await t.tap('Bar');
      await t.beat(700);
      await t.tap('Close settings');
      await t.beat(1200);
    });
    // A machine that draws slowly records in slow motion: back to a pace of
    // under a minute.
    const f = join(OUT, `ui-redesign-${size}.mp4`);
    const secs = +execFileSync('ffprobe', ['-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', f]);
    if (secs > 55) {
      const g = join(ROOT, 'out', 'paced.mp4');
      execFileSync('ffmpeg', ['-y', '-loglevel', 'error', '-i', f, '-vf', `setpts=PTS*${50 / secs}`, '-r', '30', '-c:v', 'libx264', '-crf', '20', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', g]);
      renameSync(g, f);
    }
    console.log(`video ${size} ok (${Math.round(secs)} s recorded)`);
  } catch (e) {
    console.log(`video ${size} FAILED ${e.message}`);
    process.exitCode = 1;
  } finally { await b.close(); }
}
process.exit(process.exitCode || 0);
