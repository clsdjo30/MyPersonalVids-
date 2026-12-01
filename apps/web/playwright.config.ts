import { defineConfig, devices } from "@playwright/test";

// Tests de bout en bout contre une instance réelle (API Rust + workers + PostgreSQL) avec
// les fournisseurs simulés uniquement : aucun appel payant n'est possible.
const PORT = Number(process.env.E2E_PORT ?? 8090);
export default defineConfig({
  testDir: "e2e",
  timeout: 120_000,
  expect: { timeout: 15_000 },
  fullyParallel: false,
  workers: 1,
  retries: process.env.CI ? 1 : 0,
  reporter: process.env.CI ? [["list"], ["html", { open: "never" }]] : "list",
  use: { baseURL: `http://127.0.0.1:${PORT}`, trace: "off", screenshot: "only-on-failure", locale: "fr-FR", timezoneId: "Europe/Paris" },
  projects: [
    { name: "bureau", use: { ...devices["Desktop Chrome"] }, testIgnore: /mobile\.spec\.ts/ },
    { name: "mobile", use: { ...devices["Pixel 7"] }, testMatch: /mobile\.spec\.ts/ },
  ],
  webServer: {
    command: "../../scripts/e2e-server.sh",
    url: `http://127.0.0.1:${PORT}/api/v1/healthz`,
    reuseExistingServer: !process.env.CI,
    timeout: 120_000,
    stdout: "ignore",
    stderr: "pipe",
  },
});
