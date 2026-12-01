// Bibliothèque de personnages récurrents : identité, références visuelles, consentement,
// génération d'images de référence cohérentes et versions.
import { useQuery } from "@tanstack/react-query";
import { CopyPlus, Plus, Star, Trash2, UserRound } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate, useParams } from "react-router";
import { del, get, mediaUrl, post } from "../api/client";
import { ConfirmButton, EntityForm, FormModal, type FieldDef } from "../components/forms";
import { EngineSelect, Launcher } from "../components/jobs";
import { AssetPicker, AssetThumb } from "../components/media";
import { Badge, Button, Card, Empty, ErrorBox, Field, Input, PageHeader, Select, Spinner, Tabs } from "../components/ui";
import { useAuth } from "../lib/auth";
import { useAction, useCrud, useList } from "../lib/hooks";

const VIEWS = ["face", "profile", "three_quarter", "full_body", "other"];

function useActorFields(): FieldDef[] {
  const { t } = useTranslation();
  const voices = useList<any>("voices", "/voices");
  return [
    { name: "name", label: t("fields.name"), required: true },
    { name: "kind", label: t("actors.kind"), type: "select", required: true, options: ["synthetic", "real_person"].map((k) => ({ value: k, label: t(`actors.kinds.${k}`) })) },
    { name: "persona", label: t("actors.persona"), type: "textarea" },
    { name: "identity_prompt", label: t("actors.identity_prompt"), type: "textarea", hint: t("actors.identity_hint") },
    { name: "negative_prompt", label: t("actors.negative_prompt"), type: "textarea" },
    { name: "seed", label: t("actors.seed"), type: "number" },
    { name: "default_voice_id", label: t("actors.default_voice"), type: "select", options: voices.data?.map((v) => ({ value: v.id, label: v.name })) },
    { name: "consent_status", label: t("consent.status"), type: "select", required: true, options: ["not_required", "pending", "granted", "revoked"].map((k) => ({ value: k, label: t(`consent.${k}`) })) },
    { name: "consent_asset_id", label: t("consent.proof"), type: "asset", hint: t("consent.proof_hint") },
    { name: "rights_notes", label: t("consent.rights_notes"), type: "textarea" },
    { name: "description", label: t("fields.description"), type: "textarea" },
  ];
}

export function ConsentBadge({ s }: { s: string }) {
  const { t } = useTranslation();
  const tone = s === "granted" ? "ok" : s === "revoked" ? "bad" : s === "pending" ? "warn" : "muted";
  return <Badge tone={tone}>{t(`consent.${s}`)}</Badge>;
}

function ActorList() {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const [q, setQ] = useState("");
  const list = useList<any>("actors", "/actors", { q });
  const crud = useCrud("actors", "/actors");
  const fields = useActorFields();
  const [creating, setCreating] = useState(false);
  const nav = useNavigate();
  return (
    <>
      <PageHeader title={t("actors.title")} subtitle={t("actors.subtitle")} actions={canWrite && <Button variant="primary" icon={<Plus className="size-4" />} onClick={() => setCreating(true)}>{t("actors.new")}</Button>} />
      <Input className="mb-4 max-w-xs" placeholder={t("common.search")} aria-label={t("common.search")} value={q} onChange={(e) => setQ(e.target.value)} />
      {list.isLoading ? <Spinner /> : list.error ? <ErrorBox error={list.error} /> : !list.data?.length ? <Empty title={t("actors.empty")} hint={t("actors.empty_hint")} /> : (
        <ul className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-5">
          {list.data.map((a) => <li key={a.id}><ActorCard a={a} /></li>)}
        </ul>
      )}
      <FormModal open={creating} onClose={() => setCreating(false)} title={t("actors.new")} fields={fields} defaults={{ kind: "synthetic", consent_status: "not_required" }} submitting={crud.create.isPending}
        onSubmit={(v) => crud.create.mutate({ kind: "synthetic", consent_status: "not_required", ...v }, { onSuccess: (r: any) => { setCreating(false); nav(`/personnages/${r.id}`); } })} />
    </>
  );
}

function ActorCard({ a }: { a: any }) {
  const { t } = useTranslation();
  const refs = useQuery({ queryKey: ["actor-refs", a.id], queryFn: () => get<{ items: any[] }>(`/actors/${a.id}/references`) });
  const primary = refs.data?.items.find((r) => r.is_primary) ?? refs.data?.items[0];
  return (
    <Link to={`/personnages/${a.id}`} className="block rounded-xl border border-line bg-panel p-2 hover:border-accent/60">
      {primary ? <img src={mediaUrl(primary.asset_id)} alt={a.name} className="aspect-square w-full rounded-lg object-cover" loading="lazy" /> : <div className="flex aspect-square items-center justify-center rounded-lg bg-panel-2"><UserRound className="size-10 text-muted" /></div>}
      <p className="mt-2 truncate text-sm font-medium">{a.name}</p>
      <div className="mt-1 flex flex-wrap gap-1"><Badge>v{a.version}</Badge>{a.kind === "real_person" && <ConsentBadge s={a.consent_status} />}<Badge>{t("actors.refs", { count: refs.data?.items.length ?? 0 })}</Badge></div>
    </Link>
  );
}

function ActorDetail({ id }: { id: string }) {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const nav = useNavigate();
  const a = useQuery({ queryKey: ["actors", id], queryFn: () => get<any>(`/actors/${id}`) });
  const refs = useQuery({ queryKey: ["actor-refs", id], queryFn: () => get<{ items: any[] }>(`/actors/${id}/references`) });
  const crud = useCrud("actors", "/actors");
  const fields = useActorFields();
  const [tab, setTab] = useState<"refs" | "generate" | "identity">("refs");
  const [pick, setPick] = useState<string | null>(null);
  const [view, setView] = useState("face");
  const [scene, setScene] = useState("");
  const [count, setCount] = useState(1);
  const [engine, setEngine] = useState({ mode: "balanced", model: null as string | null });
  const addRef = useAction((b: any) => post(`/actors/${id}/references`, b), { success: "actors.ref_added", invalidate: ["actor-refs"] });
  const rmRef = useAction((asset: string) => del(`/actors/${id}/references/${asset}`), { success: "actors.ref_removed", invalidate: ["actor-refs"] });
  const version = useAction(() => post<any>(`/actors/${id}/new-version`), { success: "actors.version_created", invalidate: ["actors"], onSuccess: (r) => nav(`/personnages/${r.id}`) });
  if (a.isLoading) return <Spinner />;
  if (a.error) return <ErrorBox error={a.error} />;
  const actor = a.data;
  const revoked = actor.consent_status === "revoked";
  return (
    <>
      <PageHeader title={`${actor.name} · v${actor.version}`} subtitle={actor.persona || actor.description}
        actions={<>{actor.kind === "real_person" && <ConsentBadge s={actor.consent_status} />}{canWrite && <Button icon={<CopyPlus className="size-4" />} loading={version.isPending} onClick={() => version.mutate(undefined)}>{t("actors.new_version")}</Button>}</>} />
      {revoked && <p role="alert" className="mb-4 rounded-lg border border-bad/40 bg-bad/10 p-3 text-sm text-bad">{t("consent.revoked_hint")}</p>}
      {actor.traits?.previous_version_id && <Link className="mb-4 inline-block text-sm text-accent" to={`/personnages/${actor.traits.previous_version_id}`}>{t("actors.previous_version")}</Link>}
      <Tabs value={tab} onChange={setTab} items={[{ id: "refs", label: t("actors.tab_refs") }, { id: "generate", label: t("actors.tab_generate") }, { id: "identity", label: t("actors.tab_identity") }]} />
      {tab === "refs" && (
        <Card title={t("actors.tab_refs")}>
          {canWrite && (
            <div className="mb-4 grid items-end gap-3 sm:grid-cols-[1fr_200px_auto]">
              <AssetPicker label={t("actors.add_ref")} kind="image" value={pick} onChange={setPick} />
              <Field label={t("actors.view")}>{(fid) => <Select id={fid} value={view} onChange={(e) => setView(e.target.value)}>{VIEWS.map((v) => <option key={v} value={v}>{t(`actors.views.${v}`)}</option>)}</Select>}</Field>
              <Button variant="primary" disabled={!pick} loading={addRef.isPending} onClick={() => addRef.mutate({ asset_id: pick, view }, { onSuccess: () => setPick(null) })}>{t("common.add")}</Button>
            </div>
          )}
          {refs.isLoading ? <Spinner /> : !refs.data?.items.length ? <Empty title={t("actors.no_refs")} hint={t("actors.no_refs_hint")} /> : (
            <ul className="grid grid-cols-2 gap-3 sm:grid-cols-4 lg:grid-cols-6">
              {refs.data.items.map((r) => (
                <li key={r.asset_id} data-testid="actor-ref" className="rounded-xl border border-line p-2">
                  <AssetThumb asset={{ id: r.asset_id, kind: "image", name: r.name }} />
                  <div className="mt-2 flex items-center gap-1 text-xs">{r.is_primary && <Star className="size-3.5 text-warn" aria-label={t("actors.primary")} />}<span className="flex-1">{t(`actors.views.${r.view}`)}</span></div>
                  {canWrite && (
                    <div className="mt-1 flex gap-1">
                      {!r.is_primary && <Button size="sm" variant="ghost" onClick={() => addRef.mutate({ asset_id: r.asset_id, view: r.view, is_primary: true })}>{t("actors.set_primary")}</Button>}
                      <Button size="sm" variant="ghost" icon={<Trash2 className="size-3.5" />} aria-label={t("common.delete")} onClick={() => rmRef.mutate(r.asset_id)} />
                    </div>
                  )}
                </li>
              ))}
            </ul>
          )}
        </Card>
      )}
      {tab === "generate" && (
        <Card title={t("actors.tab_generate")}>
          <div className="space-y-4">
            <p className="text-sm text-muted">{t("actors.generate_hint")}</p>
            <div className="grid gap-3 sm:grid-cols-3">
              <Field label={t("actors.view")}>{(fid) => <Select id={fid} value={view} onChange={(e) => setView(e.target.value)}>{VIEWS.map((v) => <option key={v} value={v}>{t(`actors.views.${v}`)}</option>)}</Select>}</Field>
              <Field label={t("actors.scene")} className="sm:col-span-2">{(fid) => <Input id={fid} value={scene} onChange={(e) => setScene(e.target.value)} placeholder={t("actors.scene_ph")} />}</Field>
              <Field label={t("actors.count")}>{(fid) => <Input id={fid} type="number" min={1} max={4} value={count} onChange={(e) => setCount(Number(e.target.value))} />}</Field>
            </div>
            <EngineSelect kind="actor_image" mode={engine.mode} modelId={engine.model} onChange={(mode, model) => setEngine({ mode, model })} />
            <Launcher disabled={revoked}
              preview={{ kind: "actor_image", input: { actor_id: id, reference_view: view, prompt: scene || undefined, extra: { count } }, mode: engine.mode, model_id: engine.model }}
              submit={() => post(`/actors/${id}/generate-reference`, { view, scene: scene || undefined, count, model_id: engine.model })} />
            <p className="text-xs text-muted">{t("actors.generated_note")}</p>
          </div>
        </Card>
      )}
      {tab === "identity" && (
        <Card title={t("actors.tab_identity")} actions={canWrite && <ConfirmButton label={t("common.delete")} icon={<Trash2 className="size-4" />} confirm={t("actors.confirm_delete")} onConfirm={() => crud.remove.mutate(id, { onSuccess: () => nav("/personnages") })} />}>
          {canWrite ? <EntityForm fields={fields} initial={actor} submitting={crud.update.isPending} onSubmit={(v) => Object.keys(v).length && crud.update.mutate({ id, ...v }, { onSuccess: () => a.refetch() })} /> : <p className="text-sm text-muted">{t("auth.read_only")}</p>}
        </Card>
      )}
    </>
  );
}

export default function Characters() {
  const { id } = useParams();
  return id ? <ActorDetail id={id} /> : <ActorList />;
}
