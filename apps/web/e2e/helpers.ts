import { expect, type Page } from "@playwright/test";

export const BASE = `http://127.0.0.1:${process.env.E2E_PORT ?? 8090}`;

/** Connexion de développement (activée uniquement sur l'instance de test). */
export async function login(page: Page, role: "admin" | "operator" | "viewer" = "admin") {
  const r = await page.request.post("/api/v1/auth/dev-login", { data: { role }, headers: { Origin: BASE } });
  expect(r.ok()).toBeTruthy();
}

/** Appel API authentifié (cookie de session du contexte + jeton CSRF). */
export async function api(page: Page, method: string, path: string, data?: unknown) {
  const me = await (await page.request.get("/api/v1/auth/me")).json();
  const r = await page.request.fetch(`/api/v1${path}`, { method, data, headers: { "X-CSRF-Token": me.csrf_token, Origin: BASE } });
  if (!r.ok()) throw new Error(`${method} ${path} → ${r.status()} ${await r.text()}`);
  return r.status() === 204 ? null : r.json();
}

export const uniq = (p: string) => `${p} ${Date.now().toString(36)}`;
