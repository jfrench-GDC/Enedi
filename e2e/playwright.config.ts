import { defineConfig, devices } from "@playwright/test";

const desks = {
  testMatch: /desks/,
  use: { baseURL: "http://127.0.0.1:4174" },
};

export default defineConfig({
  testDir: "./tests",
  projects: [
    {
      name: "site",
      testMatch: /marketing|axe|site-/,
      use: { baseURL: "http://127.0.0.1:4173" },
    },
    { name: "desks", ...desks, use: { ...desks.use, ...devices["Desktop Chrome"] } },
    { name: "desks-firefox", ...desks, use: { ...desks.use, ...devices["Desktop Firefox"] } },
    { name: "desks-webkit", ...desks, use: { ...desks.use, ...devices["Desktop Safari"] } },
  ],
  webServer: [
    {
      command: "bash ../web/build.sh site && python3 -m http.server 4173 --bind 127.0.0.1",
      cwd: "../site",
      url: "http://127.0.0.1:4173",
      reuseExistingServer: true,
      timeout: 180_000,
    },
    {
      command: "bash ../../../web/build.sh desks && python3 -m http.server 4174 --bind 127.0.0.1",
      cwd: "../engine/dmcore/web",
      url: "http://127.0.0.1:4174/gm.html",
      reuseExistingServer: true,
      timeout: 180_000,
    },
  ],
});
