import { defineConfig, devices } from "@playwright/test";

// Studio in a browser, served by the native host. Build both first:
//   (cd core && cargo build --bin enedi_host) && (cd studio && bash web/build.sh)
// Each test starts its own host on its own library, so nothing here is shared.
const view = { actionTimeout: 10_000, viewport: { width: 1280, height: 1000 } };
// Studio draws with WebGL. A machine without a graphics card needs the software one.
const software = ["--enable-unsafe-swiftshader", "--use-gl=angle", "--use-angle=swiftshader"];

export default defineConfig({
  testDir: "./tests",
  testMatch: /studio/,
  timeout: 90_000,
  projects: [
    {
      name: "studio",
      use: {
        ...devices["Desktop Chrome"],
        ...view,
        channel: "chromium",
        launchOptions: { args: software },
      },
    },
    { name: "studio-firefox", use: { ...devices["Desktop Firefox"], ...view } },
    { name: "studio-webkit", use: { ...devices["Desktop Safari"], ...view } },
  ],
});
