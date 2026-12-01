// Brief publicitaire (marque, produit, cible, plateforme, gabarit, durée, ton, CTA…).
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { PLATFORMS, TEMPLATES } from "../lib/domain";
import { useList } from "../lib/hooks";
import { Check, Field, Input, Select, Textarea } from "./ui";

export type Brief = { brand: string; product: string; audience: string; platform: string; template: string; duration_s: number; tone: string; hook: string; benefits: string[]; cta: string; offer: string; angle: string; language: string; constraints: string; affiliate: boolean };
export const emptyBrief = (): Brief => ({ brand: "", product: "", audience: "", platform: "tiktok", template: "ugc", duration_s: 30, tone: "", hook: "", benefits: [], cta: "", offer: "", angle: "", language: "fr", constraints: "", affiliate: false });
export const briefValid = (b: Brief) => (b.brand.trim() || b.product.trim()) && b.duration_s >= 5 && b.duration_s <= 180;

export function BriefForm({ value, onChange, brandId, productId, onPick }: { value: Brief; onChange: (b: Brief) => void; brandId?: string; productId?: string; onPick?: (brandId?: string, productId?: string) => void }) {
  const { t } = useTranslation();
  const brands = useList<any>("brands", "/brands");
  const products = useList<any>("products", "/products");
  const set = <K extends keyof Brief>(k: K, v: Brief[K]) => onChange({ ...value, [k]: v });
  // Préremplissage depuis la marque et le produit enregistrés.
  useEffect(() => {
    const b = brands.data?.find((x) => x.id === brandId);
    const p = products.data?.find((x) => x.id === productId);
    if (!b && !p) return;
    onChange({ ...value, brand: b?.name ?? value.brand, tone: value.tone || b?.tone || "", audience: value.audience || b?.audience || "", product: p?.name ?? value.product, benefits: p?.benefits?.length ? p.benefits : value.benefits, offer: value.offer || p?.price_text || "" });
  }, [brandId, productId, brands.data, products.data]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <div className="grid gap-4 sm:grid-cols-2">
      {onPick && (
        <>
          <Field label={t("brief.saved_brand")}>{(id) => <Select id={id} value={brandId ?? ""} onChange={(e) => onPick(e.target.value || undefined, productId)}><option value="">—</option>{brands.data?.map((b) => <option key={b.id} value={b.id}>{b.name}</option>)}</Select>}</Field>
          <Field label={t("brief.saved_product")}>{(id) => <Select id={id} value={productId ?? ""} onChange={(e) => onPick(brandId, e.target.value || undefined)}><option value="">—</option>{products.data?.filter((p) => !brandId || !p.brand_id || p.brand_id === brandId).map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}</Select>}</Field>
        </>
      )}
      <Field label={t("brief.brand")}>{(id) => <Input id={id} value={value.brand} onChange={(e) => set("brand", e.target.value)} />}</Field>
      <Field label={t("brief.product")}>{(id) => <Input id={id} value={value.product} onChange={(e) => set("product", e.target.value)} />}</Field>
      <Field label={t("brief.audience")} className="sm:col-span-2">{(id) => <Input id={id} value={value.audience} onChange={(e) => set("audience", e.target.value)} />}</Field>
      <Field label={t("brief.platform")}>{(id) => <Select id={id} value={value.platform} onChange={(e) => set("platform", e.target.value)}>{PLATFORMS.map((p) => <option key={p} value={p}>{t(`platform.${p}`)}</option>)}</Select>}</Field>
      <Field label={t("brief.template")}>{(id) => <Select id={id} value={value.template} onChange={(e) => onChange({ ...value, template: e.target.value, affiliate: e.target.value === "affiliate" || value.affiliate })}>{TEMPLATES.map((p) => <option key={p} value={p}>{t(`template.${p}`)}</option>)}</Select>}</Field>
      <Field label={t("brief.duration")} hint={t("brief.duration_hint", { words: Math.round(value.duration_s * 2.5) })}>{(id) => <Input id={id} type="number" min={5} max={180} value={value.duration_s} onChange={(e) => set("duration_s", Number(e.target.value))} />}</Field>
      <Field label={t("brief.tone")}>{(id) => <Input id={id} value={value.tone} onChange={(e) => set("tone", e.target.value)} />}</Field>
      <Field label={t("brief.angle")}>{(id) => <Input id={id} value={value.angle} onChange={(e) => set("angle", e.target.value)} />}</Field>
      <Field label={t("brief.hook")}>{(id) => <Input id={id} value={value.hook} onChange={(e) => set("hook", e.target.value)} placeholder={t("brief.hook_ph")} />}</Field>
      <Field label={t("brief.benefits")} className="sm:col-span-2" hint={t("form.one_per_line")}>{(id) => <Textarea id={id} value={value.benefits.join("\n")} onChange={(e) => set("benefits", e.target.value.split("\n"))} />}</Field>
      <Field label={t("brief.offer")}>{(id) => <Input id={id} value={value.offer} onChange={(e) => set("offer", e.target.value)} />}</Field>
      <Field label={t("brief.cta")}>{(id) => <Input id={id} value={value.cta} onChange={(e) => set("cta", e.target.value)} />}</Field>
      <Field label={t("brief.constraints")} className="sm:col-span-2">{(id) => <Textarea id={id} className="min-h-16" value={value.constraints} onChange={(e) => set("constraints", e.target.value)} />}</Field>
      <div className="sm:col-span-2"><Check label={t("brief.affiliate")} hint={t("brief.affiliate_hint")} checked={value.affiliate} onChange={(v) => set("affiliate", v)} /></div>
    </div>
  );
}

/** Nettoie le brief avant envoi (lignes vides). */
export const cleanBrief = (b: Brief) => ({ ...b, benefits: b.benefits.map((x) => x.trim()).filter(Boolean) });
