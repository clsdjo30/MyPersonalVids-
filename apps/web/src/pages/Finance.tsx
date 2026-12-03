// Tableau de bord financier : réel / à confirmer / réservé, budgets et alertes, répartitions,
// journal des coûts (export CSV), anomalies, rapprochement des factures.
import { useQuery } from "@tanstack/react-query";
import { Download, Plus } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { get, post } from "../api/client";
import { FormModal, type FieldDef } from "../components/forms";
import { Badge, Button, Card, Empty, ErrorBox, Field, Input, PageHeader, Progress, Select, Spinner, Stat, Table, Tabs } from "../components/ui";
import { useAuth } from "../lib/auth";
import { date, duration, money, pct, toMicros } from "../lib/format";
import { qs, useAction, useCrud, useList } from "../lib/hooks";

type Period = { from: string; to: string };
const monthStart = () => { const d = new Date(); return new Date(d.getFullYear(), d.getMonth(), 1).toISOString().slice(0, 10); };
const iso = (p: Period) => ({ from: p.from ? new Date(p.from).toISOString() : undefined, to: p.to ? new Date(new Date(p.to).getTime() + 86_400_000).toISOString() : undefined });

function Breakdown({ rows, currency, title }: { rows: any[]; currency: string; title: string }) {
  const { t } = useTranslation();
  const max = Math.max(1, ...rows.map((r) => r.actual + r.pending + r.reserved));
  return (
    <Card title={title}>
      {!rows.length ? <p className="text-sm text-muted">—</p> : (
        <ul className="space-y-2 text-sm">
          {rows.map((r, i) => (
            <li key={i}>
              <div className="flex justify-between gap-2"><span className="truncate">{r.label ?? r.key ?? t("finance.unassigned")}</span><span>{money(r.actual + r.pending, currency)}</span></div>
              <div className="mt-1 flex h-1.5 overflow-hidden rounded-full bg-panel-2" aria-hidden>
                <div className="bg-ok" style={{ width: `${(r.actual / max) * 100}%` }} /><div className="bg-warn" style={{ width: `${(r.pending / max) * 100}%` }} /><div className="bg-info" style={{ width: `${(r.reserved / max) * 100}%` }} />
              </div>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

function Daily({ rows, currency }: { rows: any[]; currency: string }) {
  const { t } = useTranslation();
  const max = Math.max(1, ...rows.map((r) => r.actual + r.pending));
  return (
    <Card title={t("finance.daily")}>
      {!rows.length ? <p className="text-sm text-muted">—</p> : (
        <div className="flex h-40 items-end gap-1" role="img" aria-label={t("finance.daily")}>
          {rows.map((r) => (
            <div key={r.key} className="flex flex-1 flex-col justify-end" title={`${r.label ?? r.key} : ${money(r.actual + r.pending, currency)}`}>
              <div className="rounded-t bg-warn/80" style={{ height: `${(r.pending / max) * 100}%` }} />
              <div className="bg-ok" style={{ height: `${(r.actual / max) * 100}%` }} />
            </div>
          ))}
        </div>
      )}
      <p className="mt-2 flex gap-4 text-xs text-muted"><span className="flex items-center gap-1"><span className="size-2 rounded-full bg-ok" />{t("finance.actual")}</span><span className="flex items-center gap-1"><span className="size-2 rounded-full bg-warn" />{t("finance.pending")}</span><span className="flex items-center gap-1"><span className="size-2 rounded-full bg-info" />{t("finance.reserved")}</span></p>
    </Card>
  );
}

function Budgets({ budgets }: { budgets: any[] }) {
  const { t } = useTranslation();
  const { isAdmin } = useAuth();
  const projects = useList<any>("projects", "/projects");
  const crud = useCrud("finance", "/budgets");
  const [edit, setEdit] = useState<any | null>(null);
  const fields: FieldDef[] = [
    { name: "scope", label: t("finance.scope"), type: "select", required: true, options: ["monthly", "project", "job_default", "tests"].map((s) => ({ value: s, label: t(`finance.scopes.${s}`) })) },
    { name: "project_id", label: t("fields.project"), type: "select", options: projects.data?.map((p) => ({ value: p.id, label: p.name })) },
    { name: "limit_micros", label: t("finance.limit"), type: "money", required: true },
    { name: "alert_ratio", label: t("finance.alert_ratio"), type: "number", hint: t("finance.alert_ratio_hint") },
    { name: "confirm_threshold_micros", label: t("finance.confirm_threshold"), type: "money", hint: t("finance.confirm_threshold_hint") },
  ];
  return (
    <Card title={t("finance.budgets")} actions={isAdmin && <Button size="sm" icon={<Plus className="size-4" />} onClick={() => setEdit({})}>{t("common.add")}</Button>}>
      {!budgets.length ? <Empty title={t("finance.no_budget")} hint={t("finance.no_budget_hint")} /> : (
        <Table head={[t("finance.scope"), t("finance.limit"), t("finance.alert_ratio"), t("finance.confirm_threshold"), ""]}>
          {budgets.map((b) => (
            <tr key={b.id}><td>{t(`finance.scopes.${b.scope}`)}{b.project_id && <span className="text-xs text-muted"> · {projects.data?.find((p) => p.id === b.project_id)?.name}</span>}</td><td>{money(b.limit_micros, b.currency)}</td><td>{pct(b.alert_ratio)}</td><td>{money(b.confirm_threshold_micros, b.currency)}</td>
              <td className="text-right">{isAdmin && <Button size="sm" variant="ghost" onClick={() => setEdit(b)}>{t("common.edit")}</Button>}</td></tr>
          ))}
        </Table>
      )}
      <FormModal open={!!edit} onClose={() => setEdit(null)} title={t("finance.budget")} fields={fields} initial={edit?.id ? edit : undefined} defaults={{ scope: "monthly", alert_ratio: 0.7 }}
        submitting={crud.create.isPending || crud.update.isPending}
        onSubmit={(v) => (edit?.id ? crud.update.mutate({ id: edit.id, ...v }, { onSuccess: () => setEdit(null) }) : crud.create.mutate(v, { onSuccess: () => setEdit(null) }))} />
    </Card>
  );
}

function Ledger({ period }: { period: Period }) {
  const { t } = useTranslation();
  const [provider, setProvider] = useState("");
  const providers = useList<any>("providers", "/providers");
  const params = { ...iso(period), provider_id: provider, limit: 500 };
  const q = useQuery({ queryKey: ["finance", "ledger", params], queryFn: () => get<{ items: any[] }>(`/finance/ledger${qs(params)}`) });
  return (
    <Card title={t("finance.ledger")} actions={<a className="inline-flex items-center gap-2 text-sm text-accent" href={`/api/v1/finance/ledger.csv${qs({ ...iso(period), provider_id: provider })}`}><Download className="size-4" />{t("finance.csv")}</a>}>
      <Select className="mb-3 max-w-xs" aria-label={t("models.provider")} value={provider} onChange={(e) => setProvider(e.target.value)}><option value="">{t("finance.all_providers")}</option>{providers.data?.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}</Select>
      {q.isLoading ? <Spinner /> : q.error ? <ErrorBox error={q.error} /> : !q.data?.items.length ? <Empty title={t("finance.no_entries")} /> : (
        <Table head={[t("finance.date"), t("finance.type"), t("models.provider"), t("models.model"), t("fields.project"), t("finance.amount"), t("finance.reference"), t("finance.gpu")]}>
          {q.data.items.map((l) => (
            <tr key={l.id}>
              <td className="whitespace-nowrap">{date(l.created_at)}</td>
              <td><Badge tone={l.entry_type === "actual" ? "ok" : l.entry_type === "pending_confirmation" ? "warn" : l.entry_type === "reserved" ? "info" : "muted"}>{t(`ledger.${l.entry_type}`)}</Badge>{l.is_test && <Badge>{t("finance.test")}</Badge>}</td>
              <td>{l.provider_id ?? "—"}</td><td>{l.model ?? "—"}</td><td>{l.project ?? "—"}</td>
              <td>{money(l.amount_micros, l.currency)}</td><td>{money(l.reference_micros)}</td><td>{l.gpu_ms ? duration(l.gpu_ms) : "—"}</td>
            </tr>
          ))}
        </Table>
      )}
    </Card>
  );
}

function Invoice() {
  const { t } = useTranslation();
  const providers = useList<any>("providers", "/providers");
  const [s, setS] = useState({ provider_id: "", amount: "", currency: "USD", invoice_ref: "", note: "" });
  const save = useAction(() => post("/finance/invoices", { provider_id: s.provider_id, amount_micros: toMicros(s.amount), currency: s.currency, invoice_ref: s.invoice_ref, note: s.note || undefined }), { success: "finance.invoice_saved", invalidate: ["finance"], onSuccess: () => setS({ ...s, amount: "", invoice_ref: "", note: "" }) });
  return (
    <Card title={t("finance.invoice")}>
      <p className="mb-3 text-sm text-muted">{t("finance.invoice_hint")}</p>
      <div className="grid gap-3 sm:grid-cols-5">
        <Field label={t("models.provider")}>{(id) => <Select id={id} value={s.provider_id} onChange={(e) => setS({ ...s, provider_id: e.target.value })}><option value="">—</option>{providers.data?.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}</Select>}</Field>
        <Field label={t("finance.amount")}>{(id) => <Input id={id} type="number" step="0.01" value={s.amount} onChange={(e) => setS({ ...s, amount: e.target.value })} />}</Field>
        <Field label={t("models.currency")}>{(id) => <Input id={id} maxLength={3} value={s.currency} onChange={(e) => setS({ ...s, currency: e.target.value.toUpperCase() })} />}</Field>
        <Field label={t("finance.invoice_ref")}>{(id) => <Input id={id} value={s.invoice_ref} onChange={(e) => setS({ ...s, invoice_ref: e.target.value })} />}</Field>
        <div className="flex items-end"><Button variant="primary" disabled={!s.provider_id || !s.amount || !s.invoice_ref.trim()} loading={save.isPending} onClick={() => save.mutate(undefined)}>{t("common.save")}</Button></div>
      </div>
    </Card>
  );
}

export default function Finance() {
  const { t } = useTranslation();
  const { isAdmin } = useAuth();
  const [period, setPeriod] = useState<Period>({ from: monthStart(), to: new Date().toISOString().slice(0, 10) });
  const [tab, setTab] = useState<"overview" | "ledger" | "anomalies">("overview");
  const q = useQuery({ queryKey: ["finance", "dashboard", period], queryFn: () => get<any>(`/finance/dashboard${qs(iso(period))}`) });
  const anomalies = useQuery({ queryKey: ["finance", "anomalies"], queryFn: () => get<{ items: any[] }>("/finance/anomalies"), enabled: tab === "anomalies" });
  const d = q.data?.dashboard;
  return (
    <>
      <PageHeader title={t("finance.title")} subtitle={t("finance.subtitle")} actions={
        <div className="flex flex-wrap items-end gap-2">
          <Field label={t("finance.from")}>{(id) => <Input id={id} type="date" value={period.from} onChange={(e) => setPeriod({ ...period, from: e.target.value })} />}</Field>
          <Field label={t("finance.to")}>{(id) => <Input id={id} type="date" value={period.to} onChange={(e) => setPeriod({ ...period, to: e.target.value })} />}</Field>
        </div>
      } />
      {q.error && <ErrorBox error={q.error} onRetry={() => q.refetch()} />}
      {q.isLoading ? <Spinner /> : d && (
        <>
          <div className="mb-4 grid grid-cols-2 gap-3 lg:grid-cols-5">
            <Stat label={t("finance.actual")} value={money(d.month_actual, d.currency)} hint={q.data.legend.actual} />
            <Stat label={t("finance.pending")} value={money(d.month_pending, d.currency)} hint={q.data.legend.pending} />
            <Stat label={t("finance.reserved")} value={money(d.month_reserved, d.currency)} hint={q.data.legend.reserved} />
            <Stat label={t("finance.budget")} value={d.monthly_limit != null ? money(d.monthly_limit, d.currency) : t("finance.no_budget")} tone={d.alert ? "warn" : undefined}
              hint={d.usage_ratio != null ? <span className="block space-y-1"><span>{t("finance.used", { p: pct(d.usage_ratio) })}</span><Progress value={d.usage_ratio * 100} /></span> : undefined} />
            <Stat label={t("finance.tests")} value={money(d.tests_actual, d.currency)} hint={t("finance.gpu_time", { v: duration(q.data.runpod_gpu_ms) })} />
          </div>
          {d.alert && <p role="alert" className="mb-4 rounded-lg border border-warn/40 bg-warn/10 p-3 text-sm text-warn">{t("finance.alert")}</p>}
          {q.data.awaiting_confirmation > 0 && <Link to="/generations?statut=awaiting_confirmation" className="mb-4 block rounded-lg border border-warn/40 bg-warn/10 p-3 text-sm text-warn">{t("dashboard.awaiting", { count: q.data.awaiting_confirmation })}</Link>}
        </>
      )}
      <Tabs value={tab} onChange={setTab} items={[{ id: "overview", label: t("finance.tab_overview") }, { id: "ledger", label: t("finance.ledger") }, { id: "anomalies", label: t("finance.anomalies") }]} />
      {tab === "overview" && d && (
        <div className="space-y-6">
          <Daily rows={d.daily} currency={d.currency} />
          <div className="grid gap-6 lg:grid-cols-2">
            <Breakdown title={t("finance.by_provider")} rows={d.by_provider} currency={d.currency} />
            <Breakdown title={t("finance.by_model")} rows={d.by_model} currency={d.currency} />
            <Breakdown title={t("finance.by_project")} rows={d.by_project} currency={d.currency} />
            <Breakdown title={t("finance.by_type")} rows={d.by_production_type.map((r: any) => ({ ...r, label: r.key ? t(`kind.${r.key}`, { defaultValue: r.key }) : null }))} currency={d.currency} />
          </div>
          <Budgets budgets={q.data.budgets} />
          {isAdmin && <Invoice />}
        </div>
      )}
      {tab === "ledger" && <Ledger period={period} />}
      {tab === "anomalies" && (anomalies.isLoading ? <Spinner /> : !anomalies.data?.items.length ? <Empty title={t("finance.no_anomaly")} /> : (
        <Card><Table head={[t("finance.type"), t("finance.estimated"), t("finance.actual"), t("finance.detail"), ""]}>
          {anomalies.data.items.map((a, i) => <tr key={i}><td>{t(`anomaly.${a.kind}`, { defaultValue: a.kind })}</td><td>{money(a.estimated)}</td><td>{money(a.actual)}</td><td>{a.detail}</td><td>{a.job_id && <Link className="text-accent" to={`/generations/${a.job_id}`}>{t("common.open")}</Link>}</td></tr>)}
        </Table></Card>
      ))}
    </>
  );
}
