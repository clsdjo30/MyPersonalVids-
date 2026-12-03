// Toute clé de traduction utilisée dans le code doit exister dans le dictionnaire français.
import { describe, expect, it } from "vitest";
import i18n from "./index";
import { ASSET_KINDS, CAPABILITIES, JOB_KINDS, JOB_STATUSES, MODES, PLATFORMS, TEMPLATES } from "../lib/domain";

const sources = import.meta.glob(["../**/*.tsx", "../**/*.ts", "!../**/*.test.ts"], { query: "?raw", import: "default", eager: true }) as Record<string, string>;

const exists = (k: string) => i18n.exists(k) || i18n.exists(`${k}_one`) || i18n.exists(`${k}_other`);

describe("dictionnaire", () => {
  it("contient toutes les clés statiques", () => {
    expect(Object.keys(sources).length).toBeGreaterThan(20);
    const missing: string[] = [];
    for (const [file, src] of Object.entries(sources)) {
      const keys = [...src.matchAll(/\bt\("([a-zA-Z0-9_.]+)"/g), ...src.matchAll(/success: "([a-zA-Z0-9_.]+)"/g), ...src.matchAll(/useCrud[^]*?done\("([a-z_.]+)"\)/g)].map((m) => m[1]);
      for (const k of keys) if (!exists(k)) missing.push(`${file}: ${k}`);
    }
    expect(missing).toEqual([]);
  });

  it("contient les libellés de toutes les énumérations", () => {
    const groups: [string, string[]][] = [["kind", JOB_KINDS], ["status", JOB_STATUSES], ["capability", CAPABILITIES], ["mode", MODES], ["platform", PLATFORMS], ["template", TEMPLATES], ["asset_kind", ASSET_KINDS], ["engine.mode_hint", MODES]];
    const missing = groups.flatMap(([p, vals]) => vals.map((v) => `${p}.${v}`)).filter((k) => !exists(k));
    expect(missing).toEqual([]);
  });

  it("formate les pluriels en français", () => {
    expect(i18n.t("editing.clips", { count: 1 })).toBe("1 plan");
    expect(i18n.t("editing.clips", { count: 3 })).toBe("3 plans");
  });
});
