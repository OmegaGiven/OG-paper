// Files, from the top of the settings page and by key: save now (Ctrl+S),
// a new page, and the last one again from Recent.
export default {
  name: 'files',
  features: ['FILE-01'],
  sizes: ['desktop', 'phone'],
  title: 'New, save and recent',
  async run(t) {
    await t.open();
    await t.scribble(t.w * 0.55, t.h * 0.4, t.w * 0.3);
    if (t.phone) { await t.tap('Settings'); await t.tap('Save'); }
    else await t.key('s', 2);
    const toast = () => t.b.eval(`document.querySelector('.og-toast.on')?.textContent || ''`);
    await t.wait(async () => /^Saved .* in this browser/.test(await toast()), 'it says where it was saved');
    await t.shot('saved');
    // Again, with nothing new since: still saved.
    await t.wait(async () => !(await toast()), 'the message goes', 6000);
    if (t.phone) { await t.tap('Settings'); await t.tap('Save'); }
    else await t.key('s', 2);
    await t.wait(async () => !!(await toast()), 'it answers');
    t.check(/^Saved /.test(await toast()), `a second save says so too (${await toast()})`);
    await t.tap('Settings');
    await t.tap('New');
    await t.wait(async () => (await t.state()).strokes === 0, 'a new page');
    await t.scribble(t.w * 0.55, t.h * 0.55, t.w * 0.2);
    await t.tap('Settings');
    const old = await t.find(/^Open Untitled/);
    await t.shot('recent');
    const id = (await t.state()).canvas;
    await t.tap(old);
    await t.wait(async () => (await t.state()).canvas !== id, 'the last page is back');
  },
};
