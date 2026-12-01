import { describe, expect, it } from "vitest";
import { bytes, duration, money, toMicros } from "./format";

describe("formats", () => {
  it("montants en micro-unités", () => {
    expect(money(1_500_000).replace(/\s/g, " ")).toBe("1,50 €");
    expect(money(12_345).replace(/\s/g, " ")).toBe("0,0123 €");
    expect(money(null)).toBe("—");
    expect(toMicros("2,5")).toBe(2_500_000);
  });
  it("durées et tailles", () => {
    expect(duration(4200)).toBe("4 s");
    expect(duration(75_000)).toBe("1 min 15 s");
    expect(bytes(2048)).toBe("2 Ko");
  });
});
