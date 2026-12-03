// Détail d'un projet : informations, scripts versionnés, médias, rendus et générations.
import { useQuery } from "@tanstack/react-query";
import { FileText, History, Pencil, Trash2, Wand2 } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate, useParams } from "react-router";
import { get, post } from "../api/client";
import { BriefForm, briefValid, cleanBrief, emptyBrief } from "../components/brief";
import { ConfirmButton, EntityForm } from "../components/forms";
import { EngineSelect, JobRow, Launcher, ScriptView } from "../components/jobs";
import { AssetGrid, MediaPlayer, Uploader, type Asset } from "../components/media";
import { Badge, Button, Card, Empty, ErrorBox, Field, Input, Modal, PageHeader, Spinner, Tabs, Textarea } from "../components/ui";
import { useAuth } from "../lib/auth";
import { date, relative } from "../lib/format";
import { useAction, useCrud, useList } from "../lib/hooks";
import { useProjectFields } from "./Projects";

export function ScriptEditor({ projectId, base, onClose }: { projectId: string; base?: any; onClose: () => void }) {
  const { t } = useTranslation();
  const [s, setS] = useState({ title: base?.title ?? "", hook: base?.hook ?? "", body: base?.body ?? "", cta: base?.cta ?? "" });
  const save = useAction(() => post("/scripts", { project_id: projectId, lineage_id: base?.lineage_id, ...s, scenes: base?.scenes ?? [], brief: base?.brief && Object.keys(base.brief).length ? base.brief : undefined }), { success: "scripts.saved", invalidate: ["scripts"], onSuccess: onClose });
  return (
    <div className="space-y-4">
      <Field label={t("script.title")}>{(id) => <Input id={id} value={s.title} onChange={(e) => setS({ ...s, title: e.target.value })} />}</Field>
      <Field label={t("script.hook")}>{(id) => <Textarea id={id} className="min-h-16" value={s.hook} onChange={(e) => setS({ ...s, hook: e.target.value })} />}</Field>
      <Field label={t("script.body")}>{(id) => <Textarea id={id} className="min-h-40" value={s.body} onChange={(e) => setS({ ...s, body: e.target.value })} />}</Field>
      <Field label={t("script.cta")}>{(id) => <Input id={id} value={s.cta} onChange={(e) => setS({ ...s, cta: e.target.value })} />}</Field>
      <p className="text-xs text-muted">{t("script.words", { n: `${s.hook} ${s.body} ${s.cta}`.split(/\s+/).filter(Boolean).length })}</p>
      <div className="flex justify-end gap-2"><Button variant="ghost" onClick={onClose}>{t("common.cancel")}</Button><Button variant="primary" loading={save.isPending} disabled={!s.hook.trim() && !s.body.trim()} onClick={() => save.mutate(undefined)}>{base ? t("scripts.save_version") : t("common.save")}</Button></div>
    </div>
  );
}

function Scripts({ projectId }: { projectId: string }) {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const list = useList<any>("scripts", "/scripts", { project_id: projectId });
  const [sel, setSel] = useState<string | null>(null);
  const [editing, setEditing] = useState<any | null | undefined>(undefined);
  const [gen, setGen] = useState(false);
  const [brief, setBrief] = useState(emptyBrief());
  const [engine, setEngine] = useState({ mode: "balanced", model: null as string | null });
  const current = list.data?.find((s) => s.id === sel) ?? list.data?.[0];
  const versions = useQuery({ queryKey: ["scripts", "versions", current?.id], queryFn: () => get<{ items: any[] }>(`/scripts/${current!.id}/versions`), enabled: !!current });
  const [shown, setShown] = useState<any | null>(null);
  const view = shown && versions.data?.items.some((v) => v.id === shown.id) ? shown : current;
  return (
    <div className="grid gap-6 lg:grid-cols-3">
      <Card title={t("scripts.title")} actions={canWrite && <><Button size="sm" icon={<Wand2 className="size-4" />} onClick={() => setGen(true)}>{t("scripts.generate")}</Button><Button size="sm" onClick={() => setEditing(null)}>{t("common.add")}</Button></>}>
        {list.isLoading ? <Spinner /> : !list.data?.length ? <Empty title={t("scripts.empty")} /> : (
          <ul className="space-y-1">{list.data.map((s) => (
            <li key={s.id}><button onClick={() => { setSel(s.id); setShown(null); }} className={`w-full rounded-lg px-2 py-2 text-left text-sm hover:bg-panel-2 ${current?.id === s.id ? "bg-panel-2" : ""}`}>
              <span className="flex items-center gap-2"><FileText className="size-4 text-muted" /><span className="flex-1 truncate">{s.title || t("scripts.untitled")}</span><Badge>v{s.version}</Badge></span>
              <span className="text-xs text-muted">{t(`source.${s.source}`)} · {relative(s.created_at)}</span>
            </button></li>
          ))}</ul>
        )}
      </Card>
      <Card title={view ? `${view.title || t("scripts.untitled")} · v${view.version}` : t("scripts.title")} className="lg:col-span-2"
        actions={view && canWrite && <Button size="sm" icon={<Pencil className="size-4" />} onClick={() => setEditing(view)}>{t("scripts.edit_new_version")}</Button>}>
        {!view ? <Empty title={t("scripts.empty")} /> : (
          <div className="space-y-4">
            <ScriptView s={view} />
            <div className="flex flex-wrap gap-2 text-xs text-muted">{view.platform && <Badge>{t(`platform.${view.platform}`)}</Badge>}{view.duration_s && <Badge>{view.duration_s} s</Badge>}<Badge>{view.language}</Badge>{view.job_id && <Link className="text-accent" to={`/generations/${view.job_id}`}>{t("scripts.from_job")}</Link>}</div>
            <div>
              <p className="mb-2 flex items-center gap-2 text-xs uppercase tracking-wide text-muted"><History className="size-3.5" />{t("scripts.versions")}</p>
              <ul className="flex flex-wrap gap-2">{versions.data?.items.map((v) => <li key={v.id}><Button size="sm" variant={v.id === view.id ? "primary" : "secondary"} onClick={() => setShown(v)}>v{v.version} · {date(v.created_at, false)}</Button></li>)}</ul>
            </div>
            <Link to={`/creation?projet=${projectId}&script=${view.id}`} className="inline-block text-sm text-accent hover:underline">{t("scripts.produce")}</Link>
          </div>
        )}
      </Card>
      <Modal open={editing !== undefined} onClose={() => setEditing(undefined)} title={editing ? t("scripts.edit_new_version") : t("scripts.new")} wide>
        {editing !== undefined && <ScriptEditor projectId={projectId} base={editing ?? undefined} onClose={() => setEditing(undefined)} />}
      </Modal>
      <Modal open={gen} onClose={() => setGen(false)} title={t("scripts.generate")} wide>
        <div className="space-y-4">
          <BriefForm value={brief} onChange={setBrief} />
          <EngineSelect kind="script_generate" mode={engine.mode} modelId={engine.model} onChange={(mode, model) => setEngine({ mode, model })} />
          <Launcher disabled={!briefValid(brief)}
            preview={{ kind: "script_generate", input: { brief: cleanBrief(brief) }, project_id: projectId, mode: engine.mode, model_id: engine.model }}
            submit={() => post("/scripts/generate", { project_id: projectId, brief: cleanBrief(brief), mode: engine.mode, model_id: engine.model, lineage_id: current && sel ? current.lineage_id : undefined })} />
        </div>
      </Modal>
    </div>
  );
}

export default function ProjectDetail() {
  const { id = "" } = useParams();
  const { t } = useTranslation();
  const nav = useNavigate();
  const { canWrite } = useAuth();
  const [tab, setTab] = useState<"scripts" | "media" | "renders" | "jobs" | "settings">("scripts");
  const p = useQuery({ queryKey: ["projects", id], queryFn: () => get<any>(`/projects/${id}`) });
  const crud = useCrud("projects", "/projects");
  const fields = useProjectFields();
  const assets = useList<Asset>("assets", "/assets", { project_id: id, limit: 120 }, { enabled: tab === "media" });
  const renders = useList<any>("renders", "/renders", { project_id: id }, { enabled: tab === "renders" });
  const jobs = useList<any>("jobs", "/jobs", { project_id: id, limit: 50 }, { enabled: tab === "jobs" });
  const [open, setOpen] = useState<Asset | null>(null);
  if (p.isLoading) return <Spinner />;
  if (p.error) return <ErrorBox error={p.error} />;
  const proj = p.data;
  return (
    <>
      <PageHeader title={proj.name} subtitle={proj.description} actions={<><Link to={`/creation?projet=${id}`} className="rounded-lg bg-accent px-4 py-2 text-sm font-medium text-accent-ink">{t("projects.create_content")}</Link><Link to={`/montage?projet=${id}`} className="rounded-lg border border-line bg-panel-2 px-4 py-2 text-sm">{t("nav.editing")}</Link></>} />
      <Tabs value={tab} onChange={setTab} items={[{ id: "scripts", label: t("projects.tabs.scripts") }, { id: "media", label: t("projects.tabs.media") }, { id: "renders", label: t("projects.tabs.renders") }, { id: "jobs", label: t("projects.tabs.jobs") }, { id: "settings", label: t("projects.tabs.settings") }]} />
      {tab === "scripts" && <Scripts projectId={id} />}
      {tab === "media" && (
        <div className="space-y-4">
          {canWrite && <Uploader projectId={id} />}
          {assets.isLoading ? <Spinner /> : !assets.data?.length ? <Empty title={t("media.empty")} /> : <AssetGrid assets={assets.data} onOpen={setOpen} />}
          <Modal open={!!open} onClose={() => setOpen(null)} title={open?.name ?? ""} wide>{open && <MediaPlayer asset={open} />}</Modal>
        </div>
      )}
      {tab === "renders" && (renders.isLoading ? <Spinner /> : !renders.data?.length ? <Empty title={t("renders.empty")} /> : (
        <ul className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">{renders.data.map((r) => (
          <li key={r.id} className="rounded-xl border border-line bg-panel p-3">
            {r.asset?.id && <MediaPlayer asset={{ id: r.asset.id, kind: "video", name: r.asset.name }} />}
            <div className="mt-2 flex items-center gap-2 text-sm"><span className="flex-1 truncate">{r.asset?.name ?? r.format}</span>{r.approved_at ? <Badge tone="ok">{t("renders.approved")}</Badge> : <Badge>{t("renders.to_review")}</Badge>}</div>
          </li>
        ))}</ul>
      ))}
      {tab === "jobs" && (jobs.isLoading ? <Spinner /> : !jobs.data?.length ? <Empty title={t("jobs.empty")} /> : <Card><div className="divide-y divide-line/60">{jobs.data.map((j) => <JobRow key={j.id} j={j} />)}</div></Card>)}
      {tab === "settings" && (
        <Card title={t("projects.tabs.settings")} actions={canWrite && <ConfirmButton label={t("common.delete")} icon={<Trash2 className="size-4" />} confirm={t("projects.confirm_delete")} onConfirm={() => crud.remove.mutate(id, { onSuccess: () => nav("/projets") })} />}>
          {canWrite ? <EntityForm fields={fields} initial={proj} submitting={crud.update.isPending} onSubmit={(v) => Object.keys(v).length && crud.update.mutate({ id, ...v }, { onSuccess: () => p.refetch() })} /> : <p className="text-sm text-muted">{t("auth.read_only")}</p>}
        </Card>
      )}
    </>
  );
}
