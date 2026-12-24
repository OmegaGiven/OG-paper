// Tools come from the bar or from the reticle, never both. The bar is the
// default (with undo and redo on it); Settings › Tools from picks.
export default {
  name: 'tools-from',
  features: ['UI-05'],
  sizes: ['desktop', 'phone'],
  title: 'Bar or reticle',
  async run(t) {
    await t.open();
    await t.find('Slot 1');
    t.check(!(await t.has('Tools')), 'only the bar at first');
    await t.scribble(t.w * 0.55, t.h * 0.4, t.w * 0.3);
    await t.tap('Undo');
    await t.wait(async () => (await t.state()).strokes === 0, 'undo is on the bar');
    await t.shot('bar');

    await t.tap('Settings');
    await t.tap('Reticle');
    await t.shot('setting');
    await t.tap('Close settings');
    await t.find('Tools');
    await t.wait(async () => !(await t.has('Slot 1')), 'the reticle takes the place of the bar');
    await t.tap('Tools');
    await t.beat(400);
    await t.shot('reticle');
    await t.tap('Eraser');
    await t.wait(async () => (await t.state()).tool === 'Eraser', 'it picks tools');
    await t.tap('Tools');
    await t.tap('Inventory');
    await t.find('Basic Eraser');
    t.check(true, 'the inventory opens from it');
    await t.shot('inventory');

    // Remembered.
    await t.open(undefined, { fresh: false });
    await t.find('Tools');
    t.check(!(await t.has('Slot 1')), 'and stays after a reload');
    await t.tap('Settings');
    await t.tap('Bar');
    await t.tap('Close settings');
    await t.find('Slot 1');
    await t.wait(async () => !(await t.has('Tools')), 'back to the bar');
  },
};
