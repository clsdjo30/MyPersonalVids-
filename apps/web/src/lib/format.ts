// Formats français : montants (micro-unités → devise), durées, dates, tailles.

export const MICROS = 1_000_000;

export function money(micros: number | null | undefined, currency = "EUR", precise = false): string {
  if (micros === null || micros === undefined) return "—";
  const v = micros / MICROS;
  const digits = precise || (Math.abs(v) < 1 && v !== 0) ? 4 : 2;
  return new Intl.NumberFormat("fr-FR", { style: "currency", currency, minimumFractionDigits: 2, maximumFractionDigits: digits }).format(v);
}

export const toMicros = (eur: string | number) => Math.round(Number(String(eur).replace(",", ".")) * MICROS);

export function duration(ms: number | null | undefined): string {
  if (!ms && ms !== 0) return "—";
  const s = Math.round(ms / 1000);
  if (s < 60) return `${s} s`;
  const m = Math.floor(s / 60);
  return `${m} min ${String(s % 60).padStart(2, "0")} s`;
}

export function date(d: string | null | undefined, withTime = true): string {
  if (!d) return "—";
  return new Intl.DateTimeFormat("fr-FR", withTime ? { dateStyle: "medium", timeStyle: "short" } : { dateStyle: "medium" }).format(new Date(d));
}

export function relative(d: string | null | undefined): string {
  if (!d) return "—";
  const diff = (Date.now() - new Date(d).getTime()) / 1000;
  const rtf = new Intl.RelativeTimeFormat("fr", { numeric: "auto" });
  if (Math.abs(diff) < 60) return rtf.format(-Math.round(diff), "second");
  if (Math.abs(diff) < 3600) return rtf.format(-Math.round(diff / 60), "minute");
  if (Math.abs(diff) < 86400) return rtf.format(-Math.round(diff / 3600), "hour");
  return rtf.format(-Math.round(diff / 86400), "day");
}

export function bytes(n: number | null | undefined): string {
  if (!n && n !== 0) return "—";
  const u = ["o", "Ko", "Mo", "Go"];
  let i = 0, v = n;
  while (v >= 1024 && i < u.length - 1) { v /= 1024; i++; }
  return `${v.toLocaleString("fr-FR", { maximumFractionDigits: 1 })} ${u[i]}`;
}

export const pct = (r: number | null | undefined) => (r === null || r === undefined ? "—" : `${Math.round(r * 100)} %`);
