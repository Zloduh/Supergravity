# E2E Test Suite

The e2e suite runs the built frontend against a mock Tauri backend and mock LLM server in headless Chrome for Testing (Playwright).

## Requirements

- Node.js 20+
- Built frontend (`npm run build` produces `dist/`)
- Chrome for Testing (Playwright-managed Chromium)

## Running the tests

```bash
# Build the frontend first
npm run build

# Run all tests
node e2e/run_e2e.mjs

# Run a specific tier
node e2e/run_e2e.mjs --tier=2
```

## Browser setup

The suite requires Chrome for Testing. Install it with:

```bash
npx playwright install chromium
```

### MDM-locked machines

On corporately managed macOS machines where:
- `/usr/bin/chromium` is absent (default path the suite tries first)
- Microsoft Edge or Chrome are installed but MDM policy blocks DevTools remote debugging (`/Library/Managed Preferences/com.microsoft.Edge.plist` sets `RemoteDebuggingAllowed = false`)

...the suite must use the Playwright-installed Chrome for Testing binary. Set the `CHROMIUM_PATH` environment variable:

```bash
export CHROMIUM_PATH="$HOME/Library/Caches/ms-playwright/chromium-*/chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing"
node e2e/run_e2e.mjs
```

The `cdp_client.mjs` already supports `CHROMIUM_PATH`; this is just the missing documentation.

### Common failure mode

If you see `Failed to spawn /usr/bin/chromium: spawn /usr/bin/chromium ENOENT`, the default chromium path is wrong. Install Chrome for Testing and set `CHROMIUM_PATH` as shown above.