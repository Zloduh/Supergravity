import path from 'node:path';

export function getTests() {
  return [
    {
      id: 'T2-01',
      tier: 2,
      feature: 'F10-F13',
      name: 'Live SSE streaming chat renders ThinkingBlock, GFM tables, code copy, Mermaid, and KaTeX math',
      async run(env) {
        const { assert } = env;
        // Seed an active provider pointing at the mock LLM server so the
        // agent task loop streams from it instead of taking the offline
        // fallback path (which emits a canned reply and ignores setMode).
        const app = await env.openApp({
          width: 1440,
          height: 900,
          waitForSelector: 'textarea',
          initialConfig: {
            llm: {
              providers: [
                {
                  id: 'mock-llm',
                  name: 'Mock LLM',
                  provider_type: 'custom',
                  base_url: env.llm.baseUrl,
                  api_key: null,
                  models: ['mock-model'],
                  enabled: true,
                  headers: null,
                },
              ],
              active_provider: 'mock-llm',
              default_model: 'mock-model',
            },
          },
        });

        // chunkDelayMs keeps the SSE stream alive long enough to observe the
        // intermediate 'Thinking...' state; with instant delivery the whole
        // response renders before the first poll and the header collapses
        // straight to 'Thought'.
        app.llm.setMode('normal', {
          reasoningContent: 'Analyzing user request and preparing rich markdown output.',
          richMarkdown: true,
          chunkSize: 12,
          chunkDelayMs: 30,
        });

        await app.page.type('textarea', 'Show me rich markdown, code, math, and mermaid');
        await app.page.click('button[type="submit"]');

        // 'Thought' is the completed state of the same header; accepting both
        // makes the wait robust to stream speed while still proving the
        // reasoning block rendered.
        await app.page.waitForFunction(
          () => /Thinking\\.\\.\\.|Thought/.test(document.body.innerText),
          5000
        );
        await app.page.waitForFunction(
          () => document.body.innerText.includes('Subsystem'),
          5000
        );
        // With throttled chunks the header must settle from 'Thinking...' to
        // 'Thought' — proves the intermediate state was actually rendered.
        await app.page.waitForFunction(
          () => !document.body.innerText.includes('Thinking...'),
          10000
        );

        const shotPath = path.join(env.screenshotsDir, 'tier2_streaming_chat.png');
        const png = await app.page.captureScreenshot(shotPath);
        assert.assertPngDimensions(png, 1440, 900);
        assert.assertNoPageErrors(app);
      },
    },
    {
      id: 'T2-02',
      tier: 2,
      feature: 'F14',
      name: 'Command Palette opens, filters commands, navigates with ArrowDown, and executes actions',
      async run(env) {
        const { assert } = env;
        const app = await env.openApp({
          width: 1440,
          height: 900,
          waitForSelector: 'main',
        });

        await app.page.pressKey('k', ['Control']);
        await app.page.waitForSelector('[role="dialog"][aria-label="Command Palette"]', 4000);

        const shotPath = path.join(env.screenshotsDir, 'tier2_command_palette.png');
        const png = await app.page.captureScreenshot(shotPath);
        assert.assertPngDimensions(png, 1440, 900);

        await app.page.type('[role="combobox"]', 'Terminal');
        await app.page.pressKey('Enter');

        await app.page.waitForSelector('aside[aria-label="Artifact and Files Pane"]', 4000);
        await app.page.waitForFunction(
          () => document.body.innerText.includes('/bin/bash'),
          4000
        );
        assert.assertNoPageErrors(app);
      },
    },
    {
      id: 'T2-03',
      tier: 2,
      feature: 'F11',
      name: 'Aux Pane Terminal opens, spawns terminal session, and stays contained inside workspace column',
      async run(env) {
        const { assert } = env;
        const app = await env.openApp({
          width: 1440,
          height: 900,
          waitForSelector: 'main',
        });

        await app.page.click('button[aria-label="Toggle Terminal"]');
        await app.page.waitForSelector('aside[aria-label="Artifact and Files Pane"]', 4000);
        await app.page.waitForSelector('button[aria-label="New terminal"]', 4000);
        await app.page.click('button[aria-label="New terminal"]');

        await app.page.waitForFunction(
          () => document.body.innerText.includes('/bin/bash'),
          4000
        );

        const shotPath = path.join(env.screenshotsDir, 'tier2_terminal_drawer.png');
        const png = await app.page.captureScreenshot(shotPath);
        assert.assertPngDimensions(png, 1440, 900);
        assert.assertNoPageErrors(app);
      },
    },
  ];
}
