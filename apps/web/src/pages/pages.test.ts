import { describe, expect, it } from "vitest";
import { autoCues } from "./Editing";
import { monthGrid } from "./Calendar";

describe("montage", () => {
  it("répartit un texte en sous-titres sur toute la durée", () => {
    const cues = autoCues("un deux trois quatre cinq six sept huit neuf dix", 10_000);
    expect(cues).toHaveLength(2);
    expect(cues[0]).toEqual({ start_ms: 0, end_ms: 5000, text: "un deux trois quatre cinq six sept" });
    expect(cues[1].end_ms).toBe(10_000);
    expect(autoCues("", 1000)).toEqual([]);
  });
});

describe("calendrier", () => {
  it("affiche des semaines complètes commençant le lundi", () => {
    const days = monthGrid(2026, 11); // décembre 2026 : commence un mardi
    expect(days[0].getDay()).toBe(1);
    expect(days[1].getDate()).toBe(1);
    expect(days.length % 7).toBe(0);
  });
});
