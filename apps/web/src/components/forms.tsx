// Formulaire déclaratif pour les ressources simples (création / modification).
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { toMicros, MICROS } from "../lib/format";
import { AssetPicker } from "./media";
import { Button, Check, Field, Input, Modal, Select, Textarea } from "./ui";

export type FieldDef = {
  name: string; label: string; hint?: string; required?: boolean;
  type?: "text" | "textarea" | "number" | "money" | "select" | "bool" | "list" | "asset" | "date" | "datetime" | "url";
  options?: { value: string; label: string }[]; assetKind?: string; wide?: boolean;
};

/** Convertit une valeur API vers l'état du formulaire, et inversement. */
const toForm = (f: FieldDef, v: any) => {
  if (v === null || v === undefined) return f.type === "bool" ? false : "";
  if (f.type === "money") return String(v / MICROS);
  if (f.type === "list") return (v as string[]).join("\n");
  if (f.type === "datetime") { const d = new Date(v); return new Date(d.getTime() - d.getTimezoneOffset() * 60000).toISOString().slice(0, 16); }
  if (f.type === "date") return String(v).slice(0, 10);
  return v;
};
const fromForm = (f: FieldDef, v: any) => {
  if (f.type === "bool") return !!v;
  if (v === "" || v === undefined) return f.type === "list" ? [] : null;
  if (f.type === "money") return toMicros(v);
  if (f.type === "number") return Number(v);
  if (f.type === "list") return String(v).split("\n").map((s) => s.trim()).filter(Boolean);
  if (f.type === "datetime") return new Date(v).toISOString();
  return v;
};

export function EntityForm({ fields, initial, defaults, onSubmit, submitting, submitLabel, onCancel }: { fields: FieldDef[]; initial?: Record<string, any>; defaults?: Record<string, any>; onSubmit: (v: Record<string, any>) => void; submitting?: boolean; submitLabel?: string; onCancel?: () => void }) {
  const { t } = useTranslation();
  const [s, setS] = useState<Record<string, any>>({});
  useEffect(() => { setS(Object.fromEntries(fields.map((f) => [f.name, toForm(f, (initial ?? defaults)?.[f.name])]))); }, [initial]); // eslint-disable-line react-hooks/exhaustive-deps
  const set = (k: string, v: any) => setS((o) => ({ ...o, [k]: v }));
  const missing = fields.filter((f) => f.required && (s[f.name] === "" || s[f.name] === undefined || s[f.name] === null));
  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    if (missing.length) return;
    const out: Record<string, any> = {};
    for (const f of fields) {
      const v = fromForm(f, s[f.name]);
      // En modification, on n'envoie que les champs changés.
      if (initial && JSON.stringify(v) === JSON.stringify(initial[f.name] ?? (f.type === "list" ? [] : f.type === "bool" ? false : null))) continue;
      if (!initial && (v === null || (Array.isArray(v) && !v.length))) continue;
      out[f.name] = v;
    }
    onSubmit(out);
  };
  return (
    <form onSubmit={submit} className="grid gap-4 sm:grid-cols-2">
      {fields.map((f) => {
        const cls = f.wide || f.type === "textarea" || f.type === "list" || f.type === "asset" ? "sm:col-span-2" : "";
        const label = f.label + (f.required ? " *" : "");
        if (f.type === "bool") return <div key={f.name} className={cls}><Check label={f.label} hint={f.hint} checked={!!s[f.name]} onChange={(v) => set(f.name, v)} /></div>;
        if (f.type === "asset") return <div key={f.name} className={cls}><AssetPicker label={label} kind={f.assetKind} value={s[f.name] || null} onChange={(id) => set(f.name, id ?? "")} /></div>;
        return (
          <Field key={f.name} label={label} hint={f.hint} className={cls}>
            {(id) => f.type === "textarea" || f.type === "list" ? <Textarea id={id} value={s[f.name] ?? ""} onChange={(e) => set(f.name, e.target.value)} placeholder={f.type === "list" ? t("form.one_per_line") : undefined} />
              : f.type === "select" ? <Select id={id} value={s[f.name] ?? ""} onChange={(e) => set(f.name, e.target.value)}>{!f.required && <option value="">—</option>}{f.options?.map((o) => <option key={o.value} value={o.value}>{o.label}</option>)}</Select>
              : <Input id={id} required={f.required} value={s[f.name] ?? ""} onChange={(e) => set(f.name, e.target.value)}
                  type={f.type === "number" || f.type === "money" ? "number" : f.type === "date" ? "date" : f.type === "datetime" ? "datetime-local" : f.type === "url" ? "url" : "text"}
                  step={f.type === "money" ? "0.01" : f.type === "number" ? "any" : undefined} min={f.type === "money" ? 0 : undefined} />}
          </Field>
        );
      })}
      <div className="flex justify-end gap-2 sm:col-span-2">
        {onCancel && <Button type="button" variant="ghost" onClick={onCancel}>{t("common.cancel")}</Button>}
        <Button type="submit" variant="primary" loading={submitting} disabled={missing.length > 0}>{submitLabel ?? t("common.save")}</Button>
      </div>
    </form>
  );
}

export function FormModal({ open, onClose, title, ...p }: { open: boolean; onClose: () => void; title: string } & Parameters<typeof EntityForm>[0]) {
  return <Modal open={open} onClose={onClose} title={title} wide={p.fields.length > 6}>{open && <EntityForm {...p} onCancel={onClose} />}</Modal>;
}

/** Confirmation explicite avant une action destructive. */
export function ConfirmButton({ onConfirm, label, confirm, loading, variant = "danger", icon }: { onConfirm: () => void; label: string; confirm: string; loading?: boolean; variant?: "danger" | "secondary"; icon?: React.ReactNode }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button size="sm" variant={variant} icon={icon} loading={loading} onClick={() => setOpen(true)}>{label}</Button>
      <Modal open={open} onClose={() => setOpen(false)} title={label} footer={<><Button variant="ghost" onClick={() => setOpen(false)}>{t("common.cancel")}</Button><Button variant="danger" onClick={() => { setOpen(false); onConfirm(); }}>{t("common.confirm")}</Button></>}>
        <p className="text-sm">{confirm}</p>
      </Modal>
    </>
  );
}
