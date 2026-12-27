import { defineConfig } from '@playwright/test';

const port = Number(process.env.YUNXIN_DEV_PORT) || 5191;
export default defineConfig({
  testDir: './tests',
  timeout: 60_000,
  workers: 1,
  use: { baseURL: `http://localhost:${port}`, channel: 'chrome', headless: true, deviceScaleFactor: 1, actionTimeout: 10_000 },
  webServer: { command: `YUNXIN_TEST=1 npx --no-install vite --port ${port} --strictPort --bypass-lock`, url: `http://localhost:${port}`, reuseExistingServer: true },
});
