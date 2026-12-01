// Administration : état de l'instance (files, workers, stockage, disque), journal d'audit,
// maintenance (purge des médias expirés, reprise des jobs interrompus).
import { useQuery } from "@tanstack/react-query";
import { Wrench } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { get, post } from "../api/client";
import { Badge, Button, Card, ErrorBox, Input, PageHeader, Spinner, Stat, Table } from "../components/ui";
import { useAuth } from "../lib/auth";
import { date, pct, relative } from "../lib/format";
import { qs, useAction } from "../lib/hooks";

export default function Admin() {
  const { t } = useTranslation();
  const { isAdmin } = useAuth();
  const info = useQuery({ queryKey: ["info"], queryFn: () => get<any>("/info"), refetchInterval: 15_000 });
  const ready = useQuery({ queryKey: ["readyz"], queryFn: () => fetch("/api/v1/readyz").then((r) => r.json()), refetchInterval: 30_000 });
  const [action, setAction] = useState("");
  const audit = useQuery({ queryKey: ["audit", action], queryFn: () => get<{ items: any[] }>(`/audit${qs({ action, limit: 300 })}`), enabled: isAdmin });
  const [result, setResult] = useState<any>(null);
  const maint = useAction(() => post("/admin/maintenance"), { success: "admin.maintenance_done", invalidate: ["info", "audit"], onSuccess: setResult });
  if (!isAdmin) return <ErrorBox error={new Error(t("admin.forbidden"))} />;
  const i = info.data;
  return (
    <>
      <PageHeader title={t("admin.title")} subtitle={t("admin.subtitle")} actions={<Button icon={<Wrench className="size-4" />} loading={maint.isPending} onClick={() => maint.mutate(undefined)}>{t("admin.maintenance")}</Button>} />
      {info.error && <ErrorBox error={info.error} />}
      {info.isLoading ? <Spinner /> : i && (
        <div className="mb-6 grid grid-cols-2 gap-3 lg:grid-cols-5">
          <Stat label={t("admin.version")} value={i.version} hint={i.env} />
          <Stat label={t("admin.storage")} value={i.storage} hint={ready.data ? (ready.data.storage ? t("admin.ok") : t("admin.ko")) : undefined} tone={ready.data && !ready.data.storage ? "bad" : undefined} />
          <Stat label={t("admin.database")} value={ready.data?.database ? t("admin.ok") : ready.data ? t("admin.ko") : "…"} tone={ready.data && !ready.data.database ? "bad" : "ok"} />
          <Stat label={t("admin.disk")} value={i.disk_usage_ratio != null ? pct(i.disk_usage_ratio) : "—"} tone={i.disk_usage_ratio > 0.85 ? "bad" : i.disk_usage_ratio > 0.7 ? "warn" : undefined} />
          <Stat label={t("admin.rate_limit")} value={i.rate_limit_backend} hint={i.redis ? "Redis" : t("admin.memory")} />
        </div>
      )}
      {i && !i.allow_simulated && <p className="mb-4 text-sm text-muted">{t("admin.no_simulated")}</p>}
      {result && <Card title={t("admin.maintenance_result")} className="mb-6"><pre className="text-xs text-muted">{JSON.stringify(result, null, 2)}</pre></Card>}
      <div className="mb-6 grid gap-6 lg:grid-cols-2">
        <Card title={t("admin.queues")}>
          {!i?.queues?.length ? <p className="text-sm text-muted">{t("admin.queues_empty")}</p> : (
            <Table head={[t("jobs.queue"), t("fields.status"), t("admin.count")]}>{i.queues.map((q: any, k: number) => <tr key={k}><td>{q.queue}</td><td>{t(`status.${q.status}`)}</td><td>{q.count}</td></tr>)}</Table>
          )}
        </Card>
        <Card title={t("admin.workers")}>
          {!i?.workers?.length ? <p className="text-sm text-muted">{t("admin.workers_idle")}</p> : (
            <Table head={[t("admin.worker"), t("admin.jobs"), t("admin.heartbeat")]}>{i.workers.map((w: any) => <tr key={w.worker}><td><code className="text-xs">{w.worker}</code></td><td>{w.jobs}</td><td>{relative(w.last_heartbeat)}</td></tr>)}</Table>
          )}
        </Card>
      </div>
      <Card title={t("admin.audit")}>
        <Input className="mb-3 max-w-xs" placeholder={t("admin.audit_filter")} aria-label={t("admin.audit_filter")} value={action} onChange={(e) => setAction(e.target.value)} />
        {audit.isLoading ? <Spinner /> : audit.error ? <ErrorBox error={audit.error} /> : (
          <Table head={[t("finance.date"), t("admin.action"), t("admin.user"), t("admin.outcome"), "IP", t("admin.target")]}>
            {audit.data?.items.map((a) => (
              <tr key={a.id}>
                <td className="whitespace-nowrap">{date(a.at)}</td><td><code className="text-xs">{a.action}</code></td><td>{a.user_email ?? "—"}</td>
                <td><Badge tone={a.outcome === "success" ? "ok" : "bad"}>{t(`admin.outcomes.${a.outcome}`, { defaultValue: a.outcome })}</Badge></td><td className="text-xs">{a.ip ?? "—"}</td>
                <td className="max-w-xs truncate text-xs text-muted" title={JSON.stringify(a.details)}>{a.target_type ? `${a.target_type}:${String(a.target_id).slice(0, 8)}` : ""} {a.details && Object.keys(a.details).length ? JSON.stringify(a.details) : ""}</td>
              </tr>
            ))}
          </Table>
        )}
      </Card>
    </>
  );
}
