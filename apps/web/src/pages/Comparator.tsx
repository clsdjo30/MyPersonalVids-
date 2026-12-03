// Comparateur de modèles : benchmark aux entrées identiques, notation humaine à l'aveugle,
// évaluation automatique optionnelle, synthèse qualité / coût par sortie exploitable.
import { useQuery } from "@tanstack/react-query";
import { Eye, Plus, Trophy } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate, useParams } from "react-router";
import { get, post } from "../api/client";
import { JobCard } from "../components/jobs";
import { MediaPlayer } from "../components/media";
import { Badge, Button, Card, Check, Empty, ErrorBox, Field, Input, Modal, PageHeader, Select, Spinner, Table, Textarea } from "../components/ui";
import { useAuth } from "../lib/auth";
import { date, duration, money, pct, toMicros } from "../lib/format";
import { useAction, useList } from "../lib/hooks";

const BENCH_CAPS = ["text_to_speech", "image_generation", "image_edit", "talking_avatar", "lip_sync", "image_to_video", "text_to_video", "transcription", "upscale", "background_removal", "music"];
const GRIDS = ["avatar_video", "voice", "image", "product", "video", "text"];
const defaultGrid = (cap: string) => ({ talking_avatar: "avatar_video", lip_sync: "avatar_video", text_to_speech: "voice", image_generation: "image", image_edit: "image", image_to_video: "video", text_to_video: "video", text_generation: "text" } as Record<string, string>)[cap] ?? "video";
const inputFor = (cap: string, line: string) => (cap === "text_to_speech" ? { text: line } : { prompt: line });

function NewBenchmark({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation();
  const nav = useNavigate();
  const [s, setS] = useState({ name: "", capability: "text_to_speech", grid: "voice", models: [] as string[], lines: "", reps: 1, cap: "1", judge: "" });
  const models = useList<any>("models", "/models", { capability: s.capability });
  const judges = useList<any>("models", "/models", { capability: "quality_judge" });
  const inputs = s.lines.split("\n").map((l) => l.trim()).filter(Boolean);
  const ok = s.name.trim() && s.models.length >= 2 && inputs.length > 0 && Number(s.cap) > 0;
  const create = useAction(() => post<any>("/benchmarks", { name: s.name, capability: s.capability, grid: s.grid, inputs: inputs.map((l) => inputFor(s.capability, l)), model_ids: s.models, repetitions: s.reps, budget_cap_micros: toMicros(s.cap), judge_model_id: s.judge || undefined }),
    { success: "bench.created", invalidate: ["benchmarks"], onSuccess: (r) => nav(`/comparateur/${r.benchmark.id}`) });
  return (
    <Modal open onClose={onClose} title={t("bench.new")} wide>
      <div className="space-y-4">
        <div className="grid gap-4 sm:grid-cols-2">
          <Field label={t("fields.name")}>{(id) => <Input id={id} value={s.name} onChange={(e) => setS({ ...s, name: e.target.value })} />}</Field>
          <Field label={t("models.capability")}>{(id) => <Select id={id} value={s.capability} onChange={(e) => setS({ ...s, capability: e.target.value, grid: defaultGrid(e.target.value), models: [] })}>{BENCH_CAPS.map((c) => <option key={c} value={c}>{t(`capability.${c}`)}</option>)}</Select>}</Field>
          <Field label={t("bench.grid")}>{(id) => <Select id={id} value={s.grid} onChange={(e) => setS({ ...s, grid: e.target.value })}>{GRIDS.map((g) => <option key={g} value={g}>{t(`grid.${g}`)}</option>)}</Select>}</Field>
          <Field label={t("bench.repetitions")}>{(id) => <Input id={id} type="number" min={1} max={10} value={s.reps} onChange={(e) => setS({ ...s, reps: Number(e.target.value) })} />}</Field>
        </div>
        <fieldset>
          <legend className="mb-2 text-xs font-medium uppercase tracking-wide text-muted">{t("bench.models")}</legend>
          <div className="grid gap-2 sm:grid-cols-2">{models.data?.map((m) => <Check key={m.id} label={`${m.name} · ${m.provider_id}${m.maturity === "simulated" ? ` (${t("maturity.simulated")})` : ""}`} hint={!m.enabled || !m.provider_usable ? t("engine.unavailable") : undefined} checked={s.models.includes(m.id)} onChange={(v) => setS({ ...s, models: v ? [...s.models, m.id] : s.models.filter((x) => x !== m.id) })} />)}</div>
        </fieldset>
        <Field label={t("bench.inputs")} hint={t("bench.inputs_hint")}>{(id) => <Textarea id={id} value={s.lines} onChange={(e) => setS({ ...s, lines: e.target.value })} />}</Field>
        <div className="grid gap-4 sm:grid-cols-2">
          <Field label={t("bench.cap")} hint={t("bench.cap_hint")}>{(id) => <Input id={id} type="number" min={0.01} step="0.01" value={s.cap} onChange={(e) => setS({ ...s, cap: e.target.value })} />}</Field>
          <Field label={t("bench.judge")}>{(id) => <Select id={id} value={s.judge} onChange={(e) => setS({ ...s, judge: e.target.value })}><option value="">{t("bench.no_judge")}</option>{judges.data?.map((m) => <option key={m.id} value={m.id}>{m.name}</option>)}</Select>}</Field>
        </div>
        <p className="text-xs text-muted">{t("bench.runs_count", { n: s.models.length * inputs.length * s.reps })}</p>
        <div className="flex justify-end"><Button variant="primary" disabled={!ok} loading={create.isPending} onClick={() => create.mutate(undefined)}>{t("bench.start")}</Button></div>
      </div>
    </Modal>
  );
}

function ScoreForm({ bench, run, criteria, flags }: { bench: string; run: any; criteria: any[]; flags: string[] }) {
  const { t } = useTranslation();
  const [sc, setSc] = useState<Record<string, number>>(Object.fromEntries(criteria.map((c) => [c.key, run.human_scores?.criteria?.[c.key] ?? 70])));
  const [fl, setFl] = useState<string[]>(run.blocking_flags ?? []);
  const [comment, setComment] = useState("");
  const save = useAction(() => post(`/benchmarks/${bench}/runs/${run.id}/score`, { criteria: sc, flags: fl, comment: comment || undefined }), { success: "bench.scored", invalidate: ["benchmarks"] });
  return (
    <div className="space-y-3">
      {criteria.map((c) => (
        <Field key={c.key} label={`${c.label} (${c.weight} %) : ${sc[c.key]}`}>{(id) => <input id={id} type="range" min={0} max={100} step={5} value={sc[c.key]} onChange={(e) => setSc({ ...sc, [c.key]: Number(e.target.value) })} className="w-full accent-[var(--color-accent)]" />}</Field>
      ))}
      <div className="grid gap-1 sm:grid-cols-2">{flags.map((f) => <Check key={f} label={t(`flag.${f}`)} checked={fl.includes(f)} onChange={(v) => setFl(v ? [...fl, f] : fl.filter((x) => x !== f))} />)}</div>
      <Input aria-label={t("bench.comment")} placeholder={t("bench.comment")} value={comment} onChange={(e) => setComment(e.target.value)} />
      <Button size="sm" variant="primary" loading={save.isPending} onClick={() => save.mutate(undefined)}>{run.human_scores ? t("bench.rescore") : t("bench.score")}</Button>
    </div>
  );
}

function BenchDetail({ id }: { id: string }) {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const [reveal, setReveal] = useState(false);
  const q = useQuery({ queryKey: ["benchmarks", id, reveal], queryFn: () => get<any>(`/benchmarks/${id}?reveal=${reveal}`), refetchInterval: (x) => (x.state.data?.benchmark?.status === "running" ? 5000 : false) });
  const models = useList<any>("models", "/models");
  if (q.isLoading) return <Spinner />;
  if (q.error) return <ErrorBox error={q.error} />;
  const { benchmark: b, runs, revealed, criteria, blocking_flags } = q.data;
  const name = (mid: string) => models.data?.find((m) => m.id === mid)?.name ?? mid?.slice(0, 8);
  const job = runs.find((r: any) => r.job_id)?.job_id;
  const sum = b.summary;
  return (
    <>
      <PageHeader title={b.name} subtitle={`${t(`capability.${b.capability}`)} · ${t(`grid.${b.grid}`)} · ${t("bench.cap_v", { v: money(b.budget_cap_micros) })}`}
        actions={<><Badge tone={b.status === "completed" ? "ok" : b.status === "running" ? "info" : "muted"}>{t(`bench.status.${b.status}`)}</Badge>{!revealed && <Button size="sm" icon={<Eye className="size-4" />} onClick={() => setReveal(true)}>{t("bench.reveal")}</Button>}</>} />
      {!revealed && <p className="mb-4 rounded-lg border border-info/40 bg-info/10 p-3 text-sm text-info">{t("bench.blind_hint")}</p>}
      {sum && revealed && (
        <Card title={t("bench.summary")} className="mb-6">
          <div className="mb-4 flex flex-wrap gap-3 text-sm">
            {sum.best_quality && <Badge tone="ok"><Trophy className="size-3.5" /> {t("bench.best_quality", { m: sum.best_quality.model })}</Badge>}
            {sum.best_cost_per_usable && <Badge tone="accent">{t("bench.best_cost", { m: sum.best_cost_per_usable.model })}</Badge>}
            <Badge>{t("bench.total_cost", { v: money(sum.total_cost) })}</Badge>
          </div>
          <Table head={[t("models.model"), t("bench.mean_score"), t("bench.accepted"), t("models.success_rate"), t("bench.mean_duration"), t("bench.cost_per_usable"), t("bench.human")]}>
            {sum.models.map((m: any) => (
              <tr key={m.model_id}><td>{m.model} <span className="text-xs text-muted">{m.provider}</span></td><td>{m.aggregate.mean_score != null ? Math.round(m.aggregate.mean_score) : "—"}</td><td>{m.aggregate.accepted}/{m.aggregate.runs}</td>
                <td>{pct(m.aggregate.success_rate)}</td><td>{duration(m.aggregate.mean_duration_ms)}</td><td>{m.aggregate.cost_per_usable != null ? money(m.aggregate.cost_per_usable) : "—"}</td><td>{m.human_scored ? "✓" : "—"}</td></tr>
            ))}
          </Table>
        </Card>
      )}
      {job && b.status === "running" && <div className="mb-6"><JobCard jobId={job} showOutput={false} /></div>}
      {!runs.length ? <Empty title={t("bench.no_runs")} /> : (
        <ul className="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
          {runs.map((r: any) => (
            <li key={r.id}><Card title={<>{t("bench.output", { label: r.blind_label })}{revealed && r.model_id && <span className="ml-2 text-xs text-muted">{name(r.model_id)}</span>}</>} actions={<Badge>{t(`bench.run_status.${r.status}`, { defaultValue: r.status })}</Badge>}>
              <p className="mb-2 text-xs text-muted">{t("bench.input_n", { n: r.input_index + 1, rep: r.repetition + 1 })}{r.final_score != null ? ` · ${t("bench.score_v", { v: Math.round(r.final_score) })}` : ""}{revealed && r.cost_micros != null ? ` · ${money(r.cost_micros)}` : ""}</p>
              {r.output_asset_id && <MediaPlayer asset={{ id: r.output_asset_id, kind: b.capability === "text_to_speech" ? "audio" : b.capability.includes("image") ? "image" : b.capability === "text_generation" ? "document" : "video", name: r.blind_label }} />}
              {r.auto_scores && <p className="mt-2 text-xs text-muted">{t("bench.auto")} : {t("bench.technical", { v: Math.round(r.auto_scores.technical ?? 0) })}{r.auto_scores.comment ? ` · ${r.auto_scores.comment}` : ""}</p>}
              {canWrite && ["succeeded", "awaiting_human", "scored"].includes(r.status) && <div className="mt-3 border-t border-line pt-3"><ScoreForm bench={id} run={r} criteria={criteria} flags={blocking_flags} /></div>}
            </Card></li>
          ))}
        </ul>
      )}
    </>
  );
}

function BenchList() {
  const { t } = useTranslation();
  const { isAdmin } = useAuth();
  const [creating, setCreating] = useState(false);
  const list = useList<any>("benchmarks", "/benchmarks");
  return (
    <>
      <PageHeader title={t("bench.title")} subtitle={t("bench.subtitle")} actions={isAdmin && <Button variant="primary" icon={<Plus className="size-4" />} onClick={() => setCreating(true)}>{t("bench.new")}</Button>} />
      {list.isLoading ? <Spinner /> : list.error ? <ErrorBox error={list.error} /> : !list.data?.length ? <Empty title={t("bench.empty")} hint={t("bench.empty_hint")} /> : (
        <Card>
          <Table head={[t("fields.name"), t("models.capability"), t("bench.models"), t("fields.status"), t("bench.cap"), t("jobs.created")]}>
            {list.data.map((b) => <tr key={b.id}><td><Link className="text-accent" to={`/comparateur/${b.id}`}>{b.name}</Link></td><td>{t(`capability.${b.capability}`)}</td><td>{b.model_ids.length}</td><td><Badge>{t(`bench.status.${b.status}`)}</Badge></td><td>{money(b.budget_cap_micros)}</td><td>{date(b.created_at)}</td></tr>)}
          </Table>
        </Card>
      )}
      {creating && <NewBenchmark onClose={() => setCreating(false)} />}
    </>
  );
}

export default function Comparator() {
  const { id } = useParams();
  return id ? <BenchDetail id={id} /> : <BenchList />;
}
