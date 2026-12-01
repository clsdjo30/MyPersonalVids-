// Catalogue des modèles IA : fournisseurs (maturité simulé / intégré / validé, clés présentes,
// disjoncteur), modèles par capacité (tarifs modifiables sans redéploiement), taux de change.
import { useQuery } from "@tanstack/react-query";
import { Activity, RefreshCw } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { get, patch, post, put } from "../api/client";
import { Badge, Button, Card, Check, Empty, ErrorBox, Field, Input, Modal, PageHeader, Select, Spinner, Table, Tabs, Textarea } from "../components/ui";
import { useAuth } from "../lib/auth";
import { CAPABILITIES, maturityTone } from "../lib/domain";
import { MICROS, date, duration, money, pct, toMicros } from "../lib/format";
import { useAction, useList } from "../lib/hooks";
import { useToast } from "../lib/toast";

const UNITS = ["request", "output_second", "kilo_character", "mega_token", "gpu_second", "image", "free"];

export function PriceLabel({ p }: { p: any }) {
  const { t } = useTranslation();
  if (!p || p.unit === "free") return <span>{t("models.free")}</span>;
  return <span>{money(p.price_micros, p.currency, true)} / {t(`unit.${p.unit}`)}</span>;
}

function Providers() {
  const { t } = useTranslation();
  const { isAdmin } = useAuth();
  const toast = useToast();
  const list = useList<any>("providers", "/providers");
  const upd = useAction(({ id, ...b }: any) => patch(`/providers/${id}`, b), { success: "common.saved", invalidate: ["providers", "models"] });
  const health = useAction((id: string) => post<any>(`/providers/${id}/health`), { onSuccess: (r) => toast.push({ tone: r.ok ? "ok" : "bad", title: r.ok ? t("models.health_ok") : t("models.health_ko"), body: r.error ?? undefined }) });
  const [validate, setValidate] = useState<any | null>(null);
  const [note, setNote] = useState("");
  if (list.isLoading) return <Spinner />;
  if (list.error) return <ErrorBox error={list.error} />;
  return (
    <>
      <p className="mb-4 text-sm text-muted">{t("models.maturity_legend")}</p>
      <ul className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
        {list.data!.map((p) => (
          <li key={p.id}><Card>
            <div className="flex items-start gap-2">
              <div className="flex-1"><p className="font-medium">{p.name}</p><p className="text-xs text-muted">{t(`provider_kind.${p.kind}`, { defaultValue: p.kind })} · {p.id}</p></div>
              <Badge tone={maturityTone(p.maturity)}>{t(`maturity.${p.maturity}`)}</Badge>
            </div>
            <div className="mt-3 flex flex-wrap gap-1">
              <Badge tone={p.enabled ? "ok" : "muted"}>{p.enabled ? t("models.enabled") : t("models.disabled")}</Badge>
              {p.secret_env && <Badge tone={p.key_present ? "ok" : "warn"} title={p.secret_env}>{p.key_present ? t("models.key_present") : t("models.key_missing", { env: p.secret_env })}</Badge>}
              {!p.adapter && <Badge tone="warn">{t("models.no_adapter")}</Badge>}
              {p.circuit !== "closed" && <Badge tone="bad">{t(`circuit.${p.circuit}`, { defaultValue: p.circuit })}</Badge>}
              {p.monthly_cap_micros != null && <Badge tone="info">{t("models.cap", { v: money(p.monthly_cap_micros, p.currency) })}</Badge>}
            </div>
            {p.validation_note && <p className="mt-2 text-xs text-muted">{p.validation_note}{p.validated_at ? ` · ${date(p.validated_at)}` : ""}</p>}
            {isAdmin && (
              <div className="mt-3 flex flex-wrap gap-2">
                <Button size="sm" variant={p.enabled ? "secondary" : "primary"} disabled={!p.enabled && !p.configured} title={!p.configured ? t("models.configure_first") : undefined} onClick={() => upd.mutate({ id: p.id, enabled: !p.enabled })}>{p.enabled ? t("models.disable") : t("models.enable")}</Button>
                <Button size="sm" variant="ghost" icon={<Activity className="size-4" />} loading={health.isPending} onClick={() => health.mutate(p.id)}>{t("models.health")}</Button>
                {p.kind !== "mock" && p.maturity !== "validated" && <Button size="sm" variant="ghost" onClick={() => { setValidate(p); setNote(""); }}>{t("models.mark_validated")}</Button>}
              </div>
            )}
            {isAdmin && <CapEditor p={p} onSave={(v) => upd.mutate({ id: p.id, monthly_cap_micros: v })} />}
          </Card></li>
        ))}
      </ul>
      <Modal open={!!validate} onClose={() => setValidate(null)} title={t("models.mark_validated")} footer={<Button variant="primary" disabled={!note.trim()} onClick={() => upd.mutate({ id: validate.id, mark_validated: true, validation_note: note }, { onSuccess: () => setValidate(null) })}>{t("common.confirm")}</Button>}>
        <div className="space-y-3"><p className="text-sm text-muted">{t("models.validate_hint")}</p><Field label={t("models.validation_note")}>{(id) => <Textarea id={id} value={note} onChange={(e) => setNote(e.target.value)} />}</Field></div>
      </Modal>
    </>
  );
}

function CapEditor({ p, onSave }: { p: any; onSave: (v: number | null) => void }) {
  const { t } = useTranslation();
  const [v, setV] = useState(p.monthly_cap_micros != null ? String(p.monthly_cap_micros / MICROS) : "");
  return (
    <div className="mt-3 flex items-end gap-2">
      <Field label={t("models.monthly_cap", { cur: p.currency })} className="flex-1">{(id) => <Input id={id} type="number" min={0} step="0.01" value={v} onChange={(e) => setV(e.target.value)} placeholder={t("models.no_cap")} />}</Field>
      <Button size="sm" onClick={() => onSave(v === "" ? null : toMicros(v))}>{t("common.save")}</Button>
    </div>
  );
}

function ModelDetail({ id, onClose }: { id: string; onClose: () => void }) {
  const { t } = useTranslation();
  const { isAdmin } = useAuth();
  const q = useQuery({ queryKey: ["models", id], queryFn: () => get<any>(`/models/${id}`) });
  const fx = useQuery({ queryKey: ["fx"], queryFn: () => get<any>("/fx-rates") });
  const [pr, setPr] = useState<any>(null);
  const [flags, setFlags] = useState({ enabled: false, trusted: false, notes: "" });
  useEffect(() => { const m = q.data?.model; if (m) { setPr({ ...m.pricing, price: String((m.pricing.price_micros ?? 0) / MICROS), min: String((m.pricing.min_charge_micros ?? 0) / MICROS) }); setFlags({ enabled: m.enabled, trusted: m.trusted, notes: m.notes }); } }, [q.data]);
  const save = useAction(() => {
    const { price, min, ...rest } = pr;
    return patch(`/models/${id}`, { pricing: { ...rest, price_micros: toMicros(price || 0), min_charge_micros: toMicros(min || 0) }, enabled: flags.enabled, trusted: flags.trusted, notes: flags.notes });
  }, { success: "models.saved", invalidate: ["models"] });
  const m = q.data?.model;
  return (
    <Modal open onClose={onClose} title={m?.name ?? ""} wide>
      {q.isLoading || !m || !pr ? <Spinner /> : (
        <div className="grid gap-6 lg:grid-cols-2">
          <div className="space-y-3 text-sm">
            <p className="text-muted">{m.provider_id} · {m.slug} · v{m.version}{m.remote_id ? ` · ${m.remote_id}` : ""}</p>
            <div className="flex flex-wrap gap-1">{m.capabilities.map((c: string) => <Badge key={c}>{t(`capability.${c}`)}</Badge>)}</div>
            <dl className="grid grid-cols-2 gap-2">
              <dt className="text-muted">{t("models.license")}</dt><dd>{m.license} · {t(`commercial.${m.commercial_use}`, { defaultValue: m.commercial_use })}</dd>
              <dt className="text-muted">{t("models.languages")}</dt><dd>{m.languages.join(", ") || "—"}</dd>
              <dt className="text-muted">{t("models.quality")}</dt><dd>{m.quality_score != null ? `${Math.round(m.quality_score)}/100 (${m.quality_samples})` : "—"}</dd>
              <dt className="text-muted">{t("models.success_rate")}</dt><dd>{pct(m.success_rate)} · {t("models.runs", { n: m.total_runs })}</dd>
              <dt className="text-muted">{t("models.latency")}</dt><dd>{duration(m.avg_latency_ms)}</dd>
              <dt className="text-muted">{t("models.availability")}</dt><dd>{m.availability}</dd>
            </dl>
            {m.pricing_overridden && <Badge tone="info">{t("models.price_overridden")}</Badge>}
            <h3 className="pt-2 text-xs uppercase tracking-wide text-muted">{t("models.recent")}</h3>
            {!q.data.recent_attempts.length ? <p className="text-muted">—</p> : <ul className="space-y-1 text-xs">{q.data.recent_attempts.map((a: any) => <li key={a.job_id + a.started_at} className="flex justify-between"><span>{date(a.started_at)}</span><span>{t(`status.${a.status}`, { defaultValue: a.status })}</span><span>{money(a.cost_micros)}</span></li>)}</ul>}
          </div>
          <div className="space-y-4">
            <h3 className="text-xs uppercase tracking-wide text-muted">{t("models.pricing")}</h3>
            <div className="grid grid-cols-2 gap-3">
              <Field label={t("models.unit")}>{(fid) => <Select id={fid} disabled={!isAdmin} value={pr.unit} onChange={(e) => setPr({ ...pr, unit: e.target.value })}>{UNITS.map((u) => <option key={u} value={u}>{t(`unit.${u}`)}</option>)}</Select>}</Field>
              <Field label={t("models.currency")}>{(fid) => <Select id={fid} disabled={!isAdmin} value={pr.currency} onChange={(e) => setPr({ ...pr, currency: e.target.value })}>{fx.data?.items.map((f: any) => <option key={f.currency} value={f.currency}>{f.currency}</option>)}</Select>}</Field>
              <Field label={t("models.price")}>{(fid) => <Input id={fid} disabled={!isAdmin} type="number" step="0.0001" min={0} value={pr.price} onChange={(e) => setPr({ ...pr, price: e.target.value })} />}</Field>
              <Field label={t("models.min_charge")}>{(fid) => <Input id={fid} disabled={!isAdmin} type="number" step="0.0001" min={0} value={pr.min} onChange={(e) => setPr({ ...pr, min: e.target.value })} />}</Field>
            </div>
            <Check label={t("models.enabled")} checked={flags.enabled} onChange={(v) => isAdmin && setFlags({ ...flags, enabled: v })} />
            <Check label={t("models.trusted")} hint={t("models.trusted_hint")} checked={flags.trusted} onChange={(v) => isAdmin && setFlags({ ...flags, trusted: v })} />
            <Field label={t("models.notes")}>{(fid) => <Textarea id={fid} disabled={!isAdmin} value={flags.notes} onChange={(e) => setFlags({ ...flags, notes: e.target.value })} />}</Field>
            {isAdmin && <Button variant="primary" loading={save.isPending} onClick={() => save.mutate(undefined)}>{t("common.save")}</Button>}
            <p className="text-xs text-muted">{t("models.pricing_hint")}</p>
          </div>
        </div>
      )}
    </Modal>
  );
}

function ModelsTab() {
  const { t } = useTranslation();
  const [cap, setCap] = useState("");
  const [open, setOpen] = useState<string | null>(null);
  const list = useList<any>("models", "/models", { capability: cap });
  return (
    <>
      <Select className="mb-4 max-w-xs" aria-label={t("models.capability")} value={cap} onChange={(e) => setCap(e.target.value)}><option value="">{t("models.all_capabilities")}</option>{CAPABILITIES.map((c) => <option key={c} value={c}>{t(`capability.${c}`)}</option>)}</Select>
      {list.isLoading ? <Spinner /> : list.error ? <ErrorBox error={list.error} /> : !list.data?.length ? <Empty title={t("common.nothing")} /> : (
        <Card>
          <Table head={[t("models.model"), t("models.provider"), t("models.capability"), t("models.pricing"), t("models.quality"), t("models.success_rate"), t("fields.status")]}>
            {list.data.map((m) => (
              <tr key={m.id} className="cursor-pointer" onClick={() => setOpen(m.id)}>
                <td><button className="text-left text-accent hover:underline" onClick={() => setOpen(m.id)}>{m.name}</button><span className="block text-xs text-muted">{m.slug}</span></td>
                <td>{m.provider_id} <Badge tone={maturityTone(m.maturity)}>{t(`maturity.${m.maturity}`)}</Badge></td>
                <td className="text-xs">{m.capabilities.map((c: string) => t(`capability.${c}`)).join(", ")}</td>
                <td className="text-xs"><PriceLabel p={m.pricing} /></td>
                <td>{m.quality_score != null ? Math.round(m.quality_score) : "—"}</td>
                <td>{pct(m.success_rate)}</td>
                <td>{m.enabled && m.provider_usable ? <Badge tone="ok">{t("models.usable")}</Badge> : <Badge>{!m.enabled ? t("models.disabled") : t("models.provider_off")}</Badge>}{m.trusted && <Badge tone="accent">{t("models.trusted")}</Badge>}</td>
              </tr>
            ))}
          </Table>
        </Card>
      )}
      {open && <ModelDetail id={open} onClose={() => setOpen(null)} />}
    </>
  );
}

function FxTab() {
  const { t } = useTranslation();
  const { isAdmin } = useAuth();
  const q = useQuery({ queryKey: ["fx"], queryFn: () => get<any>("/fx-rates") });
  const [f, setF] = useState({ currency: "", rate: "" });
  const save = useAction(() => put("/fx-rates", { currency: f.currency.toUpperCase(), to_reference: Number(f.rate.replace(",", ".")) }), { success: "common.saved", invalidate: ["fx"], onSuccess: () => setF({ currency: "", rate: "" }) });
  if (q.isLoading) return <Spinner />;
  return (
    <Card title={t("models.fx_title", { ref: q.data?.reference_currency })}>
      <Table head={[t("models.currency"), t("models.rate"), t("common.updated_at")]}>{q.data?.items.map((r: any) => <tr key={r.currency}><td>{r.currency}</td><td>{r.to_reference}</td><td>{date(r.updated_at)}</td></tr>)}</Table>
      {isAdmin && (
        <div className="mt-4 flex flex-wrap items-end gap-2">
          <Field label={t("models.currency")}>{(id) => <Input id={id} maxLength={3} value={f.currency} onChange={(e) => setF({ ...f, currency: e.target.value })} placeholder="USD" />}</Field>
          <Field label={t("models.rate")}>{(id) => <Input id={id} value={f.rate} onChange={(e) => setF({ ...f, rate: e.target.value })} placeholder="0.92" />}</Field>
          <Button variant="primary" disabled={f.currency.length !== 3 || !f.rate} loading={save.isPending} onClick={() => save.mutate(undefined)}>{t("common.save")}</Button>
        </div>
      )}
    </Card>
  );
}

export default function Models() {
  const { t } = useTranslation();
  const { isAdmin } = useAuth();
  const toast = useToast();
  const [tab, setTab] = useState<"providers" | "models" | "fx">("models");
  const reload = useAction(() => post<any>("/catalog/reload"), { invalidate: ["models", "providers"], onSuccess: (r) => toast.push({ tone: "ok", title: t("models.reloaded", { p: r.providers, m: r.models }) }) });
  return (
    <>
      <PageHeader title={t("models.title")} subtitle={t("models.subtitle")} actions={isAdmin && <Button icon={<RefreshCw className="size-4" />} loading={reload.isPending} onClick={() => reload.mutate(undefined)}>{t("models.reload")}</Button>} />
      <Tabs value={tab} onChange={setTab} items={[{ id: "models", label: t("models.tab_models") }, { id: "providers", label: t("models.tab_providers") }, { id: "fx", label: t("models.tab_fx") }]} />
      {tab === "providers" && <Providers />}
      {tab === "models" && <ModelsTab />}
      {tab === "fx" && <FxTab />}
    </>
  );
}
