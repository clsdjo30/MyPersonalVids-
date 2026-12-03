// Bibliothèque multimédia : filtres, téléversement, aperçu, métadonnées, rétention, partage.
import { useQuery } from "@tanstack/react-query";
import { Copy, Download, Link2, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useSearchParams } from "react-router";
import { get, mediaUrl, patch, post } from "../api/client";
import { ConfirmButton } from "../components/forms";
import { AssetGrid, MediaPlayer, MaturityBadge, Uploader, type Asset } from "../components/media";
import { Badge, Button, Empty, ErrorBox, Field, Input, Modal, PageHeader, Select, Spinner } from "../components/ui";
import { useAuth } from "../lib/auth";
import { ASSET_KINDS } from "../lib/domain";
import { bytes, date, duration } from "../lib/format";
import { useAction, useCrud, useList } from "../lib/hooks";
import { useToast } from "../lib/toast";

function AssetDetail({ id, onClose }: { id: string; onClose: () => void }) {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const toast = useToast();
  const q = useQuery({ queryKey: ["assets", "one", id], queryFn: () => get<{ asset: Asset & { metadata: any }; usage: any }>(`/assets/${id}`) });
  const projects = useList<any>("projects", "/projects");
  const crud = useCrud("assets", "/assets");
  const [form, setForm] = useState({ name: "", tags: "", retention: "keep", project_id: "" });
  const [share, setShare] = useState<string | null>(null);
  useEffect(() => { const a = q.data?.asset; if (a) setForm({ name: a.name, tags: a.tags.join(", "), retention: a.retention, project_id: a.project_id ?? "" }); }, [q.data]);
  const save = useAction(() => patch(`/assets/${id}`, { name: form.name, tags: form.tags.split(",").map((s) => s.trim()).filter(Boolean), retention: form.retention, project_id: form.project_id || null }), { success: "common.saved", invalidate: ["assets"] });
  const doShare = useAction(() => post<{ url: string }>(`/assets/${id}/share?ttl_minutes=1440`), { onSuccess: (r) => setShare(new URL(r.url, window.location.origin).toString()) });
  const a = q.data?.asset;
  return (
    <Modal open onClose={onClose} title={a?.name ?? t("common.loading")} wide>
      {q.isLoading ? <Spinner /> : q.error ? <ErrorBox error={q.error} /> : a && (
        <div className="grid gap-6 lg:grid-cols-2">
          <div className="space-y-3">
            <MediaPlayer asset={a} />
            <div className="flex flex-wrap gap-2 text-xs text-muted">
              <Badge>{t(`asset_kind.${a.kind}`)}</Badge><Badge>{t(`source.${a.source}`)}</Badge><MaturityBadge m={a.maturity} />
              <span>{a.mime}</span><span>{bytes(a.size_bytes)}</span>{a.width && <span>{a.width}×{a.height}</span>}{a.duration_ms ? <span>{duration(a.duration_ms)}</span> : null}
            </div>
            <p className="text-xs text-muted">{t("media.created", { d: date(a.created_at) })}{a.expires_at ? ` · ${t("media.expires", { d: date(a.expires_at) })}` : ""}</p>
            {a.job_id && <Link to={`/generations/${a.job_id}`} className="text-sm text-accent">{t("media.from_job")}</Link>}
            {q.data?.usage && <p className="text-xs text-muted">{t("media.usage", { actors: q.data.usage.actors, voices: q.data.usage.voices, renders: q.data.usage.renders })}</p>}
            {a.metadata?.prompt && <p className="rounded bg-panel-2 p-2 text-xs"><span className="text-muted">{t("creation.prompt")} : </span>{a.metadata.prompt}</p>}
          </div>
          <div className="space-y-4">
            <Field label={t("fields.name")}>{(fid) => <Input id={fid} value={form.name} disabled={!canWrite} onChange={(e) => setForm({ ...form, name: e.target.value })} />}</Field>
            <Field label={t("media.tags")} hint={t("media.tags_hint")}>{(fid) => <Input id={fid} value={form.tags} disabled={!canWrite} onChange={(e) => setForm({ ...form, tags: e.target.value })} />}</Field>
            <Field label={t("media.retention")} hint={t(`media.retention_hint.${form.retention}`)}>{(fid) => <Select id={fid} value={form.retention} disabled={!canWrite} onChange={(e) => setForm({ ...form, retention: e.target.value })}>{["keep", "draft", "intermediate"].map((r) => <option key={r} value={r}>{t(`media.retention_${r}`)}</option>)}</Select>}</Field>
            <Field label={t("fields.project")}>{(fid) => <Select id={fid} value={form.project_id} disabled={!canWrite} onChange={(e) => setForm({ ...form, project_id: e.target.value })}><option value="">—</option>{projects.data?.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}</Select>}</Field>
            <div className="flex flex-wrap gap-2">
              {canWrite && <Button variant="primary" loading={save.isPending} onClick={() => save.mutate(undefined)}>{t("common.save")}</Button>}
              <a href={mediaUrl(id)} download={a.name} className="inline-flex items-center gap-2 rounded-lg border border-line bg-panel-2 px-4 py-2 text-sm"><Download className="size-4" />{t("media.download")}</a>
              {canWrite && <Button icon={<Link2 className="size-4" />} loading={doShare.isPending} onClick={() => doShare.mutate(undefined)}>{t("media.share")}</Button>}
              {canWrite && <ConfirmButton label={t("common.delete")} icon={<Trash2 className="size-4" />} confirm={t("media.confirm_delete")} onConfirm={() => crud.remove.mutate(id, { onSuccess: onClose })} />}
            </div>
            {share && (
              <div className="space-y-2 rounded-lg border border-line p-3">
                <p className="text-xs text-muted">{t("media.share_hint")}</p>
                <div className="flex gap-2"><Input readOnly value={share} aria-label={t("media.share")} onFocus={(e) => e.target.select()} /><Button size="sm" icon={<Copy className="size-4" />} onClick={() => { void navigator.clipboard?.writeText(share); toast.push({ tone: "ok", title: t("common.copied") }); }} aria-label={t("common.copy")} /></div>
              </div>
            )}
          </div>
        </div>
      )}
    </Modal>
  );
}

export default function Media() {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const [params, setParams] = useSearchParams();
  const [kind, setKind] = useState("");
  const [q, setQ] = useState("");
  const [project, setProject] = useState("");
  const [limit, setLimit] = useState(60);
  const projects = useList<any>("projects", "/projects");
  const list = useList<Asset>("assets", "/assets", { kind, q, project_id: project, limit });
  const open = params.get("id");
  return (
    <>
      <PageHeader title={t("media.title")} subtitle={t("media.subtitle")} />
      {canWrite && <div className="mb-6"><Uploader projectId={project || undefined} /></div>}
      <div className="mb-4 grid gap-3 sm:grid-cols-3">
        <Input placeholder={t("media.search_ph")} aria-label={t("common.search")} value={q} onChange={(e) => setQ(e.target.value)} />
        <Select aria-label={t("media.kind")} value={kind} onChange={(e) => setKind(e.target.value)}><option value="">{t("media.all_kinds")}</option>{ASSET_KINDS.map((k) => <option key={k} value={k}>{t(`asset_kind.${k}`)}</option>)}</Select>
        <Select aria-label={t("fields.project")} value={project} onChange={(e) => setProject(e.target.value)}><option value="">{t("media.all_projects")}</option>{projects.data?.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}</Select>
      </div>
      {list.isLoading ? <Spinner /> : list.error ? <ErrorBox error={list.error} onRetry={() => list.refetch()} /> : !list.data?.length ? <Empty title={t("media.empty")} hint={t("media.empty_hint")} /> : (
        <>
          <AssetGrid assets={list.data} onOpen={(a) => setParams({ id: a.id })} />
          {list.data.length >= limit && limit < 200 && <div className="mt-4 text-center"><Button onClick={() => setLimit(200)}>{t("common.load_more")}</Button></div>}
        </>
      )}
      {open && <AssetDetail id={open} onClose={() => setParams({})} />}
    </>
  );
}
