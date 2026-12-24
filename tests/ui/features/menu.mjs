// The gear opens one long settings page: files first, every section on it,
// and it closes with its button.
export default {
  name: 'menu',
  features: ['UI-01', 'NAV-03'],
  sizes: ['desktop', 'phone'],
  title: 'Everything is on one settings page',
  async run(t) {
    await t.open();
    await t.tap('Settings');
    for (const item of ['New', 'Open', 'Save', 'Save as', 'Export', 'Import canvas', 'All pages', 'Paste', 'Picture / PDF', 'Search text', 'Views', 'Home', 'Dark mode', 'Tool panel', 'Pen pressure', 'Host in this browser', 'Connect', 'My account', 'Install plugin or pack…', 'Reset all']) {
      await t.find(item, { ms: 2000 });
      t.check(true, `the page has ${item}`);
    }
    // Files need no scrolling.
    for (const item of ['New', 'Open', 'Save', 'Save as']) {
      const n = await t.find(item);
      t.check(n.y + n.h < t.h * 0.6, `${item} is at the top`);
    }
    await t.shot('settings');
    await t.tap('Close settings');
    await t.wait(async () => !(await t.has('Save as')), 'the page closes');
  },
};
