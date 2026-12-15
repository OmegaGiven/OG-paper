// Draw on a pasted picture: every drawing tool marks it like paper (mouse,
// finger and pen), the marks sit on top, the eraser takes only the marks,
// and only Select moves the picture. Coloring line art keeps its lines.
import { startHub, launch, T } from '../lib.mjs';

/** Paste line art (a black frame and middle bar on white) at (x, y). */
const pasteArt = (t, x, y) => t.b.eval(`(async () => {
  const c = document.createElement('canvas'); c.width = 240; c.height = 240;
  const g = c.getContext('2d'); g.fillStyle = '#fff'; g.fillRect(0, 0, 240, 240);
  g.strokeStyle = '#000'; g.lineWidth = 12; g.strokeRect(6, 6, 228, 228);
  g.beginPath(); g.moveTo(120, 0); g.lineTo(120, 240); g.stroke();
  const blob = await new Promise(r => c.toBlob(r, 'image/png'));
  const dt = new DataTransfer(); dt.items.add(new File([blob], 'art.png', { type: 'image/png' }));
  const tgt = document.querySelector('canvas');
  document.dispatchEvent(new PointerEvent('pointermove', { clientX: ${x}, clientY: ${y} }));
  tgt.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }));
})()`);

const run = async (t, cmds) => {
  await t.b.eval(`window.ogPaper.run(${JSON.stringify(cmds)})`);
  await t.beat(250);
  return t.b.eval('window.ogPaper.results()');
};
/** The picture's box in CSS px from the middle of the screen, if there. */
const picture = async t => {
  const o = (await run(t, [{ get: 'objects', kinds: ['image'] }]))[0].objects[0];
  const k = await t.b.eval('devicePixelRatio');
  return o && { x: o.x / k, y: o.y / k, w: o.w / k, h: o.h / k };
};

export default {
  name: 'draw-on-picture',
  features: ['EDIT-04', 'EDIT-05', 'LIVE-01'],
  sizes: ['desktop', 'phone'],
  title: 'Draw and color on a picture',
  async run(t) {
    await t.open();
    const tool = async name => {
      const n = { Brush: 1, Highlighter: 3, Eraser: 5, Select: 6 }[name];
      await t.key(String(n));
      await t.wait(async () => (await t.state()).tool === name, `${name} in hand`);
    };
    await tool('Brush');
    const [cx, cy] = [t.w / 2, t.h * 0.4];
    await t.caption('Paste a picture');
    await pasteArt(t, cx, cy);
    await t.wait(() => picture(t), 'a picture');
    t.check((await t.state()).tool === 'Brush', 'the brush stays in hand');
    const p0 = await picture(t);
    const x0 = t.w / 2 + p0.x, y0 = t.h / 2 + p0.y;
    const at = (u, v) => [x0 + p0.w * u, y0 + p0.h * v];
    const still = async why => {
      const p = await picture(t);
      t.check(p && Math.abs(p.x - p0.x) < 0.5 && Math.abs(p.y - p0.y) < 0.5 && Math.abs(p.w - p0.w) < 0.5, `the picture stays put: ${why}`);
    };
    const strokes = async () => (await t.state()).drawn;

    await t.caption('The next stroke draws on it');
    let n = await strokes();
    await t.drag([at(0.15, 0.2), at(0.3, 0.22), at(0.42, 0.2)]);
    await t.wait(async () => (await strokes()) === n + 1, 'a stroke starting on the picture');
    const dark = await t.pixel(...at(0.3, 0.215));
    t.check(dark[0] < 120, `the ink shows above the picture (${dark})`);
    await still('brush');
    n = await strokes();
    await t.drag([[x0 + p0.w * 0.8, y0 + p0.h + 40], at(0.8, 0.9), at(0.8, 0.2)]);
    await t.wait(async () => (await strokes()) === n + 1, 'a stroke crossing onto it');

    if (!t.phone) {
      n = await strokes();
      const pen = (type, [x, y], force) => t.b.send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1, pointerType: 'pen', force });
      await pen('mousePressed', at(0.15, 0.42), 0.5);
      for (let i = 1; i <= 10; i++) await pen('mouseMoved', at(0.15 + i * 0.025, 0.42), 0.8);
      await pen('mouseReleased', at(0.4, 0.42), 0);
      await t.wait(async () => (await strokes()) === n + 1, 'a pen stroke on it');
    }

    await t.caption('Color it in with the highlighter');
    await tool('Highlighter');
    for (let v = 0.55; v < 0.9; v += 0.07) await t.drag([at(0.12, v), at(0.88, v)], 500);
    const col = await t.pixel(...at(0.25, 0.69));
    t.check(col[2] < 200 && col[0] > 220, `white turns yellow (${col})`);
    const line = await t.pixel(...at(0.5, 0.69));
    t.check(line[0] < 60, `the black line stays black (${line})`);
    await still('highlighter');
    await t.shot('colored');

    await t.caption('The eraser takes the mark, not the picture');
    await tool('Eraser');
    await t.drag([at(0.3, 0.14), at(0.3, 0.26)]);
    await t.wait(async () => (await t.pixel(...at(0.3, 0.215)))[0] > 240, 'the mark is gone, the picture is white there');
    await still('eraser');
    await t.tap('Tools');
    await t.tap('Undo');
    await t.wait(async () => (await t.pixel(...at(0.3, 0.215)))[0] < 120, 'undo brings the mark back');

    await t.caption('Select moves the picture');
    await tool('Select');
    await t.drag([at(0.65, 0.1), at(0.65, 0.3)]);
    await t.wait(async () => Math.abs((await picture(t)).y - p0.y) > 10, 'Select moves it');
    await t.shot('moved');

    // Live: the marks show above the picture on someone else's screen.
    const hub = await startHub();
    const link = await hub.pageLink('First page');
    const join = async u => {
      await u.open(undefined, { hash: `join=${link.replace('?', '&')}` });
      await u.wait(async () => /^(Live|Synced)/.test((await u.state()).net), 'joined the page', 8000);
    };
    await join(t);
    const b2 = await launch(t.size);
    try {
      const u = new T(b2, { name: 'draw-on-picture-guest', out: t.out });
      await join(u);
      await t.key('1');
      await pasteArt(t, cx, cy);
      await t.wait(() => picture(t), 'a picture on the shared page');
      await t.key('3');
      await t.drag([at(0.12, 0.6), at(0.88, 0.6)]);
      await u.wait(() => picture(u), 'the guest gets the picture', 8000);
      const q = await picture(u);
      // Near its end: the middle is tinted as "changed by others" at first.
      const [gx, gy] = [u.w / 2 + q.x + q.w * 0.095, u.h / 2 + q.y + q.h * 0.6];
      await u.wait(async () => { const p = await u.pixel(gx, gy); return p[2] < 200 && p[0] > 220; }, "the guest sees the mark above the picture", 8000);
      await u.shot('guest');
    } finally {
      await b2.close();
      hub.stop();
    }
  },
};
