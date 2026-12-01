// Gestionnaire des générations : file, états, progression temps réel, détail (sélection,
// tentatives, coûts, journal), confirmation de dépense et annulation.
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useParams, useSearchParams } from "react-router";
import { get } from "../api/client";
import { JobCard, StatusBadge, type Job } from "../components/jobs";
import { Badge, Card, Empty, ErrorBox, PageHeader, Progress, Select, Spinner, Table } from "../components/ui";
import { JOB_KINDS, JOB_STATUSES, TERMINAL } from "../lib/domain";
import { date, duration, money, relative } from "../lib/format";
import { useList } from "../lib/hooks";

function JobList() {
  const { t } = useTranslation();
  const [params, setParams] = useSearchParams();
  const status = params.get("statut") ?? "";
  const kind = params.get("type") ?? "";
  const [limit, setLimit] = useState(50);
  const list = useList<Job>("jobs", "/jobs", { status, kind, limit }, { refetchInterval: 20_000 });
  const setF = (k: string, v: string) => { const p = new URLSearchParams(params); if (v) p.set(k, v); else p.delete(k); setParams(p); };
  return (
    <>
      <PageHeader title={t("jobs.title")} subtitle={t("jobs.subtitle")} />
      <div className="mb-4 grid gap-3 sm:grid-cols-3">
        <Select aria-label={t("fields.status")} value={status} onChange={(e) => setF("statut", e.target.value)}><option value="">{t("jobs.all_statuses")}</option>{JOB_STATUSES.map((s) => <option key={s} value={s}>{t(`status.${s}`)}</option>)}</Select>
        <Select aria-label={t("jobs.kind")} value={kind} onChange={(e) => setF("type", e.target.value)}><option value="">{t("jobs.all_kinds")}</option>{JOB_KINDS.map((k) => <option key={k} value={k}>{t(`kind.${k}`)}</option>)}</Select>
      </div>
      {list.isLoading ? <Spinner /> : list.error ? <ErrorBox error={list.error} /> : !list.data?.length ? <Empty title={t("jobs.empty")} /> : (
        <Card>
          <Table head={[t("fields.status"), t("jobs.kind"), t("jobs.progress"), t("jobs.estimate"), t("jobs.created"), ""]}>
            {list.data.map((j) => (
              <tr key={j.id}>
                <td><StatusBadge status={j.status} /></td>
                <td>{t(`kind.${j.kind}`)}{j.attempts > 1 && <span className="ml-2 text-xs text-muted">{t("jobs.attempts", { n: j.attempts })}</span>}</td>
                <td className="w-40">{TERMINAL.includes(j.status) ? (j.finished_at ? duration(new Date(j.finished_at).getTime() - new Date(j.created_at).getTime()) : "—") : <Progress value={j.progress} />}</td>
                <td>{money(j.estimated_micros, j.currency)}</td>
                <td title={date(j.created_at)}>{relative(j.created_at)}</td>
                <td><Link className="text-accent" to={`/generations/${j.id}`}>{t("common.details")}</Link></td>
              </tr>
            ))}
          </Table>
          {list.data.length >= limit && <button className="mt-3 text-sm text-accent" onClick={() => setLimit(limit + 50)}>{t("common.load_more")}</button>}
        </Card>
      )}
    </>
  );
}

function JobDetail({ id }: { id: string }) {
  const { t } = useTranslation();
  const q = useQuery({ queryKey: ["job", id], queryFn: () => get<any>(`/jobs/${id}`) });
  const ev = useQuery({ queryKey: ["job", id, "events"], queryFn: () => get<{ items: any[] }>(`/jobs/${id}/events`), refetchInterval: () => (q.data && TERMINAL.includes(q.data.job.status) ? false : 5000) });
  if (q.isLoading) return <Spinner />;
  if (q.error) return <ErrorBox error={q.error} />;
  const { job, attempts, costs, model } = q.data;
  return (
    <>
      <PageHeader title={t(`kind.${job.kind}`)} subtitle={`${t("jobs.created")} ${date(job.created_at)} · ${t(`mode.${job.selection_mode}`)}`} actions={<Link to="/generations" className="text-sm text-muted hover:text-ink">{t("common.back")}</Link>} />
      <div className="grid gap-6 lg:grid-cols-3">
        <div className="space-y-6 lg:col-span-2">
          <JobCard jobId={id} compact />
          <Card title={t("jobs.attempts_title")}>
            {!attempts.length ? <p className="text-sm text-muted">{t("jobs.no_attempts")}</p> : (
              <Table head={["#", t("engine.model"), t("fields.status"), t("jobs.duration"), t("jobs.cost")]}>
                {attempts.map((a: any) => (
                  <tr key={a.id}><td>{a.attempt_no}</td><td>{a.model_slug ?? "—"} <span className="text-xs text-muted">{a.provider_id}</span></td><td><StatusBadge status={a.status === "running" ? "running" : a.status} /></td>
                    <td>{a.finished_at ? duration(new Date(a.finished_at).getTime() - new Date(a.started_at).getTime()) : "—"}</td><td>{money(a.cost_micros, a.currency ?? "EUR")}</td></tr>
                ))}
              </Table>
            )}
          </Card>
          <Card title={t("jobs.events")}>
            <ol className="space-y-2 text-sm">
              {ev.data?.items.map((e) => (
                <li key={e.id} className="flex gap-3"><span className="w-32 shrink-0 text-xs text-muted">{date(e.at)}</span><Badge>{t(`event.${e.kind}`, { defaultValue: e.kind })}</Badge>
                  <span className="min-w-0 break-words text-xs text-muted">{e.data?.detail ?? e.data?.error?.message ?? e.data?.model ?? e.data?.reason ?? (e.data?.progress != null ? `${e.data.progress} %` : "")}</span></li>
              ))}
            </ol>
          </Card>
        </div>
        <div className="space-y-6">
          <Card title={t("jobs.selection")}>
            <dl className="space-y-2 text-sm">
              <div><dt className="text-xs text-muted">{t("engine.model")}</dt><dd>{model ? <Link to="/modeles" className="text-accent">{model.name}</Link> : "—"} {model && <span className="text-xs text-muted">{model.provider_id} · {model.version}</span>}</dd></div>
              <div><dt className="text-xs text-muted">{t("engine.mode")}</dt><dd>{t(`mode.${job.selection_mode}`)}</dd></div>
              <div><dt className="text-xs text-muted">{t("jobs.queue")}</dt><dd>{job.queue} · {t("jobs.priority", { n: job.priority })}</dd></div>
              {job.cost_cap_micros != null && <div><dt className="text-xs text-muted">{t("jobs.cap")}</dt><dd>{money(job.cost_cap_micros, job.currency)}</dd></div>}
              {job.project_id && <div><dt className="text-xs text-muted">{t("fields.project")}</dt><dd><Link className="text-accent" to={`/projets/${job.project_id}`}>{t("common.open")}</Link></dd></div>}
              {job.parent_id && <div><dt className="text-xs text-muted">{t("jobs.parent")}</dt><dd><Link className="text-accent" to={`/generations/${job.parent_id}`}>{t("common.open")}</Link></dd></div>}
            </dl>
          </Card>
          <Card title={t("jobs.costs")}>
            {!costs.length ? <p className="text-sm text-muted">—</p> : (
              <ul className="space-y-1 text-sm">{costs.map((c: any, i: number) => <li key={i} className="flex justify-between gap-2"><Badge tone={c.entry_type === "actual" ? "ok" : c.entry_type === "reserved" ? "info" : c.entry_type === "released" ? "muted" : "warn"}>{t(`ledger.${c.entry_type}`)}</Badge><span>{money(c.amount_micros, c.currency)}</span></li>)}</ul>
            )}
          </Card>
          <Card title={t("jobs.input")}><pre className="scroll-thin max-h-96 overflow-auto text-xs text-muted">{JSON.stringify(job.input, null, 2)}</pre></Card>
        </div>
      </div>
    </>
  );
}

export default function Generations() {
  const { id } = useParams();
  return id ? <JobDetail id={id} /> : <JobList />;
}
