import path from 'node:path';

export function getTests() {
  return [
    {
      id: 'T1-01',
      tier: 1,
      feature: 'F1-F15',
      name: 'App boots cleanly in headless Chromium with no default providers and zero console/page errors',
      async run(env) {
        const { assert } = env;
        const app = await env.openApp({
          width: 1440,
          height: 900,
          waitForSelector: 'main',
        });

        const titleText = await app.page.evaluate(() => document.body.innerText);
        assert.ok(titleText.includes('Supergravity'), 'Expected Supergravity header in UI');

        const shotPath = path.join(env.screenshotsDir, 'tier1_initial_desktop.png');
        const png = await app.page.captureScreenshot(shotPath);
        assert.assertPngDimensions(png, 1440, 900);
        assert.assertNoPageErrors(app);
      },
    },
    {
      id: 'T1-02',
      tier: 1,
      feature: 'F2-F3',
      name: 'No default providers preserved on fresh config',
      async run(env) {
        const { assert, bridge } = env;
        const cfg = await bridge.invoke('get_config');
        assert.equal(cfg.llm.active_provider, null);
        assert.equal(cfg.llm.providers.length, 0);
      },
    },
  ];
}
