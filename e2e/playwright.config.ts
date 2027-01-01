import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./tests",
  projects: [
    {
      name: "site",
      testMatch: /marketing|axe|site-/,
      use: { baseURL: "http://127.0.0.1:4173" },
    },
  ],
  webServer: [
    {
      command: "bash ../web/build.sh && python3 -m http.server 4173 --bind 127.0.0.1",
      cwd: "../site",
      url: "http://127.0.0.1:4173",
      reuseExistingServer: true,
      timeout: 180_000,
    },
  ],
});
