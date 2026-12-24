// Search on the settings page: other words and typos find the setting, and
// picking a result scrolls to it on the page and lights it up.
export default {
  name: 'settings-search',
  features: ['UI-23'],
  sizes: ['desktop', 'phone'],
  title: 'Find any setting by any name',
  async run(t) {
    await t.open();
    const search = async (words, label) => {
      const box = await t.find('Search settings', { role: 'TextInput' }).catch(() => null);
      if (box) await t.tap(box);
      await t.type(words);
      await t.find(`Go to ${label}`);
      t.check(true, `"${words}" finds ${label}`);
    };
    const clear = async n => { for (let i = 0; i < n; i++) await t.key('Backspace'); };
    await t.tap('Settings');
    await search('black mode', 'Dark mode');
    await t.shot('black-mode');
    await t.tap('Go to Dark mode');
    await t.beat(600);
    const seen = async label => { const n = await t.find(label); return n.y > 40 && n.y + n.h < t.h - 30; };
    await t.wait(() => seen('Dark mode'), 'the page scrolled to Dark mode');
    await t.shot('found');
    await t.tap('Dark mode');
    await t.wait(async () => (await t.state()).dark, 'dark mode is on');
    await t.tap('Dark mode');
    for (const [words, label] of [['opne', 'Open'], ['rubber', 'Eraser'], ['colour', 'Brush'], ['reticle', 'Tools from']]) {
      await t.tap('Close settings');
      await t.tap('Settings');
      await search(words, label);
      await clear(words.length);
    }
  },
};
