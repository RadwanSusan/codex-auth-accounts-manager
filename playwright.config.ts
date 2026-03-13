import { existsSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { defineConfig, devices } from "@playwright/test";

function resolveInstalledChromium() {
  const localAppData = process.env.LOCALAPPDATA;
  if (!localAppData) {
    return undefined;
  }

  const root = join(localAppData, "ms-playwright");
  if (!existsSync(root)) {
    return undefined;
  }

  const versions = readdirSync(root)
    .filter((entry) => entry.startsWith("chromium-"))
    .sort()
    .reverse();

  for (const version of versions) {
    const candidates = [
      join(root, version, "chrome-win64", "chrome.exe"),
      join(root, version, "chrome-win", "chrome.exe"),
    ];

    const match = candidates.find((candidate) => existsSync(candidate));
    if (match) {
      return match;
    }
  }

  return undefined;
}

const executablePath = resolveInstalledChromium();

export default defineConfig({
  testDir: "./tests/smoke",
  fullyParallel: false,
  retries: 0,
  reporter: "list",
  use: {
    baseURL: "http://127.0.0.1:4174",
    trace: "on-first-retry",
  },
  webServer: {
    command: "bun run dev:smoke",
    url: "http://127.0.0.1:4174",
    reuseExistingServer: true,
    timeout: 120000,
  },
  projects: [
    {
      name: "chromium",
      use: {
        ...devices["Desktop Chrome"],
        launchOptions: executablePath
          ? {
              executablePath,
            }
          : undefined,
      },
    },
  ],
});
