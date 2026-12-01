// Générations : choix du moteur, estimation du coût avant lancement, confirmation de dépense,
// suivi temps réel et aperçu des sorties.
import { useQuery } from "@tanstack/react-query";
import { Ban, CircleDollarSign, Play, ShieldAlert } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { ApiError, get, post } from "../api/client";
import { useAuth } from "../lib/auth";
import { KIND_CAPABILITY, MODES, TERMINAL, statusTone } from "../lib/domain";
import { money, relative } from "../lib/format";
import { useAction, useList } from "../lib/hooks";
import { useToast } from "../lib/toast";
import { AssetThumb, MediaPlayer, MaturityBadge } from "./media";
import { Badge, Button, Field, Progress, Select, cx } from "./ui";

export type JobRequest = { kind: string; input: Record<string, unknown>; mode?: string; model_id?: string | null; project_id?: string | null; constraints?: Record<string, unknown> };
export type Job = { id: string; kind: string; status: string; progress: number; estimated_micros: number; currency: string; created_at: string; finished_at?: string; output?: any; error?: any; project_id?: string | null; model_id?: string | null; selection_mode: string; attempts: number; input: any };
export type Created = { job: Job; created: boolean; needs_confirmation: boolean; budget_alert: boolean; selection?: any };

export function StatusBadge({ status }: { status: string }) {
  const { t } = useTranslation();
  return <Badge tone={statusTone(status)}>{t(`status.${status}`)}</Badge>;
}

/** Mode de sélection + modèle manuel optionnel, filtré par capacité. */
export function EngineSelect({ kind, mode, modelId, onChange }: { kind: string; mode: string; modelId?: string | null; onChange: (mode: string, modelId: string | null) => void }) {
  const { t } = useTranslation();
  const cap = KIND_CAPABILITY[kind];
  const models = useList<any>("models", "/models", { capability: cap }, { enabled: !!cap });
  return (
    <div className="grid gap-3 sm:grid-cols-2">
      <Field label={t("engine.mode")} hint={t(`engine.mode_hint.${mode}`)}>
        {(id) => (
          <Select id={id} value={mode} onChange={(e) => onChange(e.target.value, e.target.value === "manual" ? modelId ?? null : null)}>
            {MODES.map((m) => <option key={m} value={m}>{t(`mode.${m}`)}</option>)}
          </Select>
        )}
      </Field>
      {mode === "manual" && (
        <Field label={t("engine.model")}>
          {(id) => (
            <Select id={id} value={modelId ?? ""} onChange={(e) => onChange("manual", e.target.value || null)}>
              <option value="">{t("engine.choose_model")}</option>
              {models.data?.map((m) => (
                <option key={m.id} value={m.id} disabled={!m.enabled || !m.provider_usable}>
                  {m.name} · {m.provider_id}{!m.enabled || !m.provider_usable ? ` (${t("engine.unavailable")})` : ""}{m.maturity === "simulated" ? ` – ${t("maturity.simulated")}` : ""}
                </option>
              ))}
            </Select>
          )}
        </Field>
      )}
    </div>
  );
}

/** Estimation avant génération (FI-01) : coût, modèle retenu, replis et exclusions. */
export function SpendPreview({ request, enabled = true, path = "/jobs/preview" }: { request: JobRequest | Record<string, unknown> | null; enabled?: boolean; path?: string }) {
  const { t } = useTranslation();
  const [debounced, setDebounced] = useState(request);
  useEffect(() => { const h = window.setTimeout(() => setDebounced(request), 400); return () => window.clearTimeout(h); }, [JSON.stringify(request)]); // eslint-disable-line react-hooks/exhaustive-deps
  const q = useQuery({ queryKey: ["preview", path, debounced], queryFn: () => post<any>(path, debounced), enabled: enabled && !!debounced, retry: false, staleTime: 30_000 });
  if (!enabled || !request) return null;
  if (q.isLoading) return <div className="rounded-lg border border-line bg-bg p-3 text-sm text-muted">{t("spend.estimating")}</div>;
  if (q.error) return <div role="alert" className="rounded-lg border border-bad/40 bg-bad/10 p-3 text-sm text-bad">{(q.error as Error).message}</div>;
  const d = q.data;
  if (!d) return null;
  const sel = d.selection;
  return (
    <div className="space-y-2 rounded-lg border border-line bg-bg p-3 text-sm" data-testid="spend-preview">
      <div className="flex flex-wrap items-center gap-2">
        <CircleDollarSign className="size-4 text-accent" aria-hidden />
        <span>{t("spend.estimate")}</span>
        <strong>{money(d.estimate_micros, d.currency)}</strong>
        {d.needs_confirmation && <Badge tone="warn">{t("spend.needs_confirmation", { threshold: money(d.confirm_threshold_micros, d.currency) })}</Badge>}
      </div>
      {sel?.ranked?.length > 0 && (
        <p className="text-muted">
          {t("spend.selected")} <span className="text-ink">{sel.ranked[0].label}</span>
          {sel.ranked.length > 1 && <> · {t("spend.fallbacks", { list: sel.ranked.slice(1, 4).map((r: any) => r.label).join(", ") })}</>}
        </p>
      )}
      {sel?.explanation && <p className="text-xs text-muted">{sel.explanation}</p>}
      {d.steps && (
        <ul className="text-xs text-muted">
          {d.steps.map((s: any, i: number) => <li key={i}>{t(`kind.${s.step}`)} : {s.error ? <span className="text-bad">{s.error}</span> : <>{money(s.estimate, d.currency)}{s.model ? ` · ${s.model}` : ""}</>}</li>)}
        </ul>
      )}
      {sel?.rejected?.length > 0 && (
        <details className="text-xs text-muted"><summary className="cursor-pointer">{t("spend.rejected", { count: sel.rejected.length })}</summary>
          <ul className="mt-1 list-disc pl-5">{sel.rejected.map((r: any) => <li key={r.model_id}>{r.label} : {r.reason}</li>)}</ul>
        </details>
      )}
    </div>
  );
}

/** Suivi d'un job (temps réel via SSE + rafraîchissement de secours). */
export function JobCard({ jobId, onDone, showOutput = true, compact }: { jobId: string; onDone?: (j: Job) => void; showOutput?: boolean; compact?: boolean }) {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const q = useQuery({
    queryKey: ["job", jobId],
    queryFn: () => get<{ job: Job; model?: any; children: Job[]; costs: any[] }>(`/jobs/${jobId}`),
    refetchInterval: (x) => (x.state.data && TERMINAL.includes(x.state.data.job.status) ? false : 4000),
  });
  const job = q.data?.job;
  const [notified, setNotified] = useState(false);
  useEffect(() => {
    if (job && TERMINAL.includes(job.status) && !notified) { setNotified(true); onDone?.(job); }
  }, [job, notified, onDone]);
  const confirm = useAction(() => post(`/jobs/${jobId}/confirm`), { success: "jobs.confirmed", invalidate: ["job", "jobs", "finance"] });
  const cancel = useAction(() => post(`/jobs/${jobId}/cancel`), { success: "jobs.cancel_requested", invalidate: ["job", "jobs"] });
  if (!job) return <div className="h-16 animate-pulse rounded-lg bg-panel-2" />;
  const assets: string[] = job.output?.asset_ids ?? [];
  return (
    <div className="space-y-3 rounded-lg border border-line bg-bg p-3" data-testid="job-card" data-status={job.status}>
      <div className="flex flex-wrap items-center gap-2 text-sm">
        <StatusBadge status={job.status} />
        <span className="font-medium">{t(`kind.${job.kind}`)}</span>
        {q.data?.model && <span className="text-muted">· {q.data.model.name}</span>}
        <span className="text-muted">· {money(job.estimated_micros, job.currency)}</span>
        <span className="ml-auto flex gap-2">
          {canWrite && job.status === "awaiting_confirmation" && <Button size="sm" variant="primary" loading={confirm.isPending} onClick={() => confirm.mutate(undefined)}>{t("jobs.confirm_spend")}</Button>}
          {canWrite && !TERMINAL.includes(job.status) && <Button size="sm" variant="ghost" icon={<Ban className="size-4" />} loading={cancel.isPending} onClick={() => cancel.mutate(undefined)}>{t("common.cancel")}</Button>}
          {!compact && <Link to={`/generations/${job.id}`} className="text-sm text-accent hover:underline">{t("common.details")}</Link>}
        </span>
      </div>
      {job.status === "awaiting_confirmation" && <p className="flex items-center gap-2 text-sm text-warn"><ShieldAlert className="size-4" />{t("jobs.awaiting_hint")}</p>}
      {!TERMINAL.includes(job.status) && job.status !== "awaiting_confirmation" && <Progress value={job.progress} label={t("jobs.progress")} />}
      {(q.data?.children?.length ?? 0) > 0 && (
        <ul className="space-y-1 text-xs">
          {q.data!.children.map((c) => <li key={c.id} className="flex items-center gap-2"><StatusBadge status={c.status} /><span>{t(`kind.${c.kind}`)}</span>{!TERMINAL.includes(c.status) && <span className="text-muted">{c.progress} %</span>}</li>)}
        </ul>
      )}
      {job.status === "failed" && <p role="alert" className="text-sm text-bad">{job.error?.message ?? t("jobs.failed")}</p>}
      {showOutput && job.status === "succeeded" && <JobOutput job={job} assets={assets} />}
    </div>
  );
}

export function JobOutput({ job, assets }: { job: Job; assets: string[] }) {
  const { t } = useTranslation();
  const list = useList<any>("assets", "/assets", { limit: 200 }, { enabled: assets.length > 0 });
  const found = assets.map((id) => list.data?.find((a) => a.id === id)).filter(Boolean);
  const o = job.output ?? {};
  return (
    <div className="space-y-3">
      {found.map((a: any) => <div key={a.id} className="space-y-1"><MediaPlayer asset={a} /><div className="flex items-center gap-2 text-xs text-muted">{a.name}<MaturityBadge m={a.maturity} /></div></div>)}
      {o.script && <ScriptView s={o.script} />}
      {o.result && <ResultView r={o.result} />}
      {o.text && <p className="whitespace-pre-wrap rounded bg-panel-2 p-3 text-sm">{o.text}</p>}
      {o.voice_id && <Link className="text-sm text-accent hover:underline" to="/voix">{t("jobs.voice_created")}</Link>}
      {o.render_id && <Link className="text-sm text-accent hover:underline" to={`/montage?rendu=${o.render_id}`}>{t("jobs.open_render")}</Link>}
    </div>
  );
}

export function ScriptView({ s }: { s: any }) {
  const { t } = useTranslation();
  return (
    <div className="space-y-2 rounded-lg bg-panel-2 p-3 text-sm">
      {s.title && <p className="font-semibold">{s.title}</p>}
      {s.hook && <p><span className="text-xs uppercase text-muted">{t("script.hook")} · </span>{s.hook}</p>}
      {s.body && <p className="whitespace-pre-wrap">{s.body}</p>}
      {s.cta && <p><span className="text-xs uppercase text-muted">{t("script.cta")} · </span>{s.cta}</p>}
      {Array.isArray(s.scenes) && s.scenes.length > 0 && (
        <ol className="list-decimal space-y-1 pl-5 text-xs text-muted">{s.scenes.map((sc: any, i: number) => <li key={i}>{typeof sc === "string" ? sc : [sc.visual, sc.voice ?? sc.text, sc.on_screen_text].filter(Boolean).join(" — ")}</li>)}</ol>
      )}
    </div>
  );
}

function ResultView({ r }: { r: any }) {
  if (Array.isArray(r?.hooks)) return <ul className="list-disc space-y-1 pl-5 text-sm">{r.hooks.map((h: any, i: number) => <li key={i}>{typeof h === "string" ? h : h.text ?? JSON.stringify(h)}</li>)}</ul>;
  if (typeof r?.text === "string") return <p className="whitespace-pre-wrap rounded bg-panel-2 p-3 text-sm">{r.text}</p>;
  return <pre className="scroll-thin max-h-80 overflow-auto rounded bg-panel-2 p-3 text-xs">{JSON.stringify(r, null, 2)}</pre>;
}

/**
 * Bloc standard « estimer → lancer → suivre ». `submit` appelle la route métier et renvoie
 * la réponse de création ; la confirmation de dépense éventuelle est gérée par JobCard.
 */
export function Launcher({ preview, previewPath, submit, disabled, label, onCreated, onDone, extra }: {
  preview: JobRequest | Record<string, unknown> | null; previewPath?: string; submit: () => Promise<Created | any>; disabled?: boolean; label?: string; onCreated?: (c: any) => void; onDone?: (j: Job) => void; extra?: ReactNode;
}) {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const toast = useToast();
  const [jobs, setJobs] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const go = async () => {
    setBusy(true);
    try {
      const c = await submit();
      const ids: string[] = c?.job?.id ? [c.job.id] : (c?.items ?? []).map((x: any) => x.job?.id).filter(Boolean);
      setJobs((l) => [...ids, ...l].slice(0, 6));
      if (c?.budget_alert) toast.push({ tone: "info", title: t("events.budget_alert") });
      if (c?.needs_confirmation || c?.items?.some((x: any) => x.needs_confirmation)) toast.push({ tone: "info", title: t("jobs.awaiting_hint") });
      onCreated?.(c);
    } catch (e) {
      const err = e as ApiError;
      toast.push({ tone: "bad", title: err.code === "budget_exceeded" ? t("spend.budget_exceeded") : t("common.error"), body: err.message });
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="space-y-3">
      <SpendPreview request={preview} path={previewPath} enabled={!disabled} />
      <div className="flex flex-wrap items-center gap-2">
        <Button variant="primary" icon={<Play className="size-4" />} loading={busy} disabled={disabled || !canWrite} onClick={go} data-testid="launch">{label ?? t("jobs.launch")}</Button>
        {extra}
        {!canWrite && <span className="text-xs text-muted">{t("auth.read_only")}</span>}
      </div>
      {jobs.map((id) => <JobCard key={id} jobId={id} onDone={onDone} />)}
    </div>
  );
}

export function JobRow({ j }: { j: Job }) {
  const { t } = useTranslation();
  return (
    <Link to={`/generations/${j.id}`} className={cx("flex items-center gap-3 rounded-lg px-2 py-2 hover:bg-panel-2")}>
      <StatusBadge status={j.status} />
      <span className="min-w-0 flex-1 truncate text-sm">{t(`kind.${j.kind}`)}</span>
      {!TERMINAL.includes(j.status) && <span className="w-20"><Progress value={j.progress} /></span>}
      <span className="text-xs text-muted">{relative(j.created_at)}</span>
    </Link>
  );
}

export { AssetThumb };
