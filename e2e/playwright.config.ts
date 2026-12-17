import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./tests",
  projects: [
    {
      name: "site",
      testMatch: /marketing|axe/,
      use: { baseURL: "http://127.0.0.1:4173" },
    },
    {
      name: "desks",
      testMatch: /desks/,
      use: { baseURL: "http://127.0.0.1:4174" },
    },
  ],
  webServer: [
    {
      command: "python3 -m http.server 4173 --bind 127.0.0.1",
      cwd: "../site",
      url: "http://127.0.0.1:4173",
      reuseExistingServer: true,
    },
    {
      command: "python3 -m http.server 4174 --bind 127.0.0.1",
      cwd: "../engine/dmcore/web",
      url: "http://127.0.0.1:4174/gm.html",
      reuseExistingServer: true,
    },
  ],
});
