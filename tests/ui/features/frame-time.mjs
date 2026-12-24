// Settings › Frame time: a readout of frames per second and how
// long each frame takes, for reporting slowness on a device.
export default {
  name: 'frame-time',
  features: ['UI-17'],
  sizes: ['desktop', 'phone'],
  title: 'Frame time readout',
  async run(t) {
    await t.open();
    await t.tap('Settings');
    await t.tap('Frame time');
    const r = await t.find(/fps · .* ms a frame/, { ms: 5000 });
    t.check(/\d+ fps/.test(r.label || r.value), 'the readout shows frames per second');
    await t.shot('readout');
  },
};
