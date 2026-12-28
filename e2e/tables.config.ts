import { defineConfig } from "@playwright/test";

// Live tables on the native host. Each test starts its own host, so there is no web server here.
// Build first: `cargo build --manifest-path core/Cargo.toml --bin enedi_host` and `bash studio/web/build.sh`.
export default defineConfig({
  testDir: "./tables",
  workers: 1,
  timeout: 240_000,
  projects: ["chromium", "firefox", "webkit"].map((name) => ({
    name,
    use: { browserName: name as "chromium" | "firefox" | "webkit" },
  })),
});
