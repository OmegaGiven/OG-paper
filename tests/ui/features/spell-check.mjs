// Spell check, never autocorrect: the text box underlines misspelled words
// and offers spellings (on the web, the browser's own spell check; the
// apps have their own, see rust:ui::tests). Settings › Spell check
// turns it off.
export default {
  name: 'spell-check',
  features: ['UI-22'],
  sizes: ['desktop', 'phone'],
  title: 'Spell check in the text box',
  async run(t) {
    await t.open();
    const attrs = () => t.b.eval(`(() => { const a = document.querySelector('.og-text'); return a && [a.spellcheck, a.getAttribute('autocorrect')].join(' '); })()`);
    const typeText = async () => {
      await t.tap('Slot 9');
      await t.tap({ x: t.w * 0.45, y: t.h * 0.4 });
      await t.el('.og-text');
    };
    await t.caption('The text box checks spelling, and never changes a word');
    await typeText();
    t.check(await attrs() === 'true off', `spell check on, autocorrect off (${await attrs()})`);
    await t.type('Teh cat');
    await t.shot('typing');
    await t.key('Escape');

    await t.caption('Settings › Spell check off');
    await t.tap('Settings');
    await t.tap('Spell check');
    await t.wait(async () => (await t.state()).spell === false, 'spell check off');
    await t.tap('Close settings');
    await typeText();
    t.check(await attrs() === 'false off', `spell check off (${await attrs()})`);
  },
};
