// Gestionnaire de campagnes : variantes A/B produites par la chaîne complète, rapport de
// performance (mesures organiques, payantes, intrinsèques séparées), publications validées.
import { useQuery } from "@tanstack/react-query";
import { CalendarClock, CheckCircle2, Copy, Download, Plus, Send, Trash2, XCircle } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate, useParams, useSearchParams } from "react-router";
import { get, post } from "../api/client";
import { ConfirmButton, EntityForm, FormModal, type FieldDef } from "../components/forms";
import { Launcher } from "../components/jobs";
import { AssetPicker, MediaPlayer } from "../components/media";
import { Badge, Button, Card, Check, Empty, ErrorBox, Field, Input, Modal, PageHeader, Select, Spinner, Table, Tabs, Textarea } from "../components/ui";
import { useAuth } from "../lib/auth";
import { PLATFORMS, TEMPLATES } from "../lib/domain";
import { date, money, pct } from "../lib/format";
import { useAction, useCrud, useList } from "../lib/hooks";
import { useToast } from "../lib/toast";

function useCampaignFields(): FieldDef[] {
  const { t } = useTranslation();
  const brands = useList<any>("brands", "/brands");
  const products = useList<any>("products", "/products");
  const projects = useList<any>("projects", "/projects");
  return [
    { name: "name", label: t("fields.name"), required: true },
    { name: "status", label: t("fields.status"), type: "select", required: true, options: ["draft", "active", "paused", "completed"].map((s) => ({ value: s, label: t(`campaigns.status.${s}`) })) },
    { name: "project_id", label: t("fields.project"), type: "select", hint: t("campaigns.project_hint"), options: projects.data?.map((p) => ({ value: p.id, label: p.name })) },
    { name: "brand_id", label: t("fields.brand"), type: "select", options: brands.data?.map((b) => ({ value: b.id, label: b.name })) },
    { name: "product_id", label: t("fields.product"), type: "select", options: products.data?.map((b) => ({ value: b.id, label: b.name })) },
    { name: "objective", label: t("campaigns.objective") },
    { name: "audience", label: t("fields.audience"), type: "textarea" },
    { name: "offer", label: t("brief.offer") },
    { name: "starts_on", label: t("campaigns.starts_on"), type: "date" },
    { name: "ends_on", label: t("campaigns.ends_on"), type: "date" },
    { name: "is_affiliate", label: t("brief.affiliate"), type: "bool" },
  ];
}

function GenerateVariants({ campaign }: { campaign: any }) {
  const { t } = useTranslation();
  const actors = useList<any>("actors", "/actors");
  const voices = useList<any>("voices", "/voices");
  const [s, setS] = useState({ templates: ["ugc", "tiktok"] as string[], angles: "", actor_id: "", avatar: null as string | null, product: null as string | null, voice: "", broll: false, duration: 30 });
  const toggle = (tp: string) => setS({ ...s, templates: s.templates.includes(tp) ? s.templates.filter((x) => x !== tp) : [...s.templates, tp].slice(0, 6) });
  const ok = !!campaign.project_id && s.templates.length > 0 && (!!s.actor_id || !!s.avatar);
  const body = { templates: s.templates, angles: s.angles.split("\n").map((x) => x.trim()), actor_id: s.actor_id || undefined, avatar_image_asset_id: s.avatar ?? undefined, product_image_asset_id: s.product ?? undefined, voice_ref: s.voice || undefined, broll: s.broll, duration_s: s.duration };
  return (
    <div className="space-y-4">
      {!campaign.project_id && <p role="alert" className="text-sm text-warn">{t("campaigns.need_project")}</p>}
      <fieldset><legend className="mb-2 text-xs font-medium uppercase tracking-wide text-muted">{t("campaigns.templates")}</legend>
        <div className="flex flex-wrap gap-2">{TEMPLATES.map((tp) => <Button key={tp} size="sm" variant={s.templates.includes(tp) ? "primary" : "secondary"} aria-pressed={s.templates.includes(tp)} onClick={() => toggle(tp)}>{t(`template.${tp}`)}</Button>)}</div>
      </fieldset>
      <Field label={t("campaigns.angles")} hint={t("campaigns.angles_hint")}>{(id) => <Textarea id={id} value={s.angles} onChange={(e) => setS({ ...s, angles: e.target.value })} />}</Field>
      <div className="grid gap-4 sm:grid-cols-2">
        <Field label={t("creation.actor")}>{(id) => <Select id={id} value={s.actor_id} onChange={(e) => setS({ ...s, actor_id: e.target.value })}><option value="">—</option>{actors.data?.filter((a) => a.consent_status !== "revoked").map((a) => <option key={a.id} value={a.id}>{a.name}</option>)}</Select>}</Field>
        <Field label={t("creation.voice")}>{(id) => <Select id={id} value={s.voice} onChange={(e) => setS({ ...s, voice: e.target.value })}><option value="">{t("creation.voice_default")}</option>{voices.data?.map((v) => <option key={v.id} value={v.id}>{v.name}</option>)}</Select>}</Field>
        <AssetPicker label={t("creation.avatar_photo")} kind="image" value={s.avatar} onChange={(v) => setS({ ...s, avatar: v })} />
        <AssetPicker label={t("creation.product_image")} kind="image" value={s.product} onChange={(v) => setS({ ...s, product: v })} />
        <Field label={t("brief.duration")}>{(id) => <Input id={id} type="number" min={5} max={180} value={s.duration} onChange={(e) => setS({ ...s, duration: Number(e.target.value) })} />}</Field>
      </div>
      <Check label={t("creation.broll")} checked={s.broll} onChange={(v) => setS({ ...s, broll: v })} />
      <p className="text-xs text-muted">{t("campaigns.variants_cost_hint", { n: s.templates.length })}</p>
      <Launcher disabled={!ok} preview={null} label={t("campaigns.generate", { count: s.templates.length })} submit={() => post(`/campaigns/${campaign.id}/variants/generate`, body)} />
    </div>
  );
}

function Report({ id }: { id: string }) {
  const { t } = useTranslation();
  const q = useQuery({ queryKey: ["report", id], queryFn: () => get<{ items: any[]; note: string }>(`/campaigns/${id}/report`) });
  if (q.isLoading) return <Spinner />;
  if (q.error) return <ErrorBox error={q.error} />;
  if (!q.data?.items.length) return <Empty title={t("campaigns.no_variants")} />;
  const m = (r: any, type: string) => r.measures?.[type];
  return (
    <div className="space-y-4">
      <p className="text-sm text-muted">{q.data.note}</p>
      {(["organic", "paid", "intrinsic"] as const).map((type) => (
        <Card key={type} title={t(`measure.${type}`)}>
          <Table head={[t("campaigns.variant"), t("metrics.impressions"), t("metrics.views"), t("metrics.clicks"), t("metrics.conversions"), "CTR", "CVR", t("metrics.spend"), "CPA", t("campaigns.production_cost")]}>
            {q.data!.items.map((r) => {
              const x = m(r, type) ?? {};
              return (
                <tr key={r.variant_id}>
                  <td><strong>{r.label}</strong> <span className="text-xs text-muted">{t(`template.${r.template}`, { defaultValue: r.template })}{r.angle ? ` · ${r.angle}` : ""}</span></td>
                  <td>{x.impressions ?? "—"}</td><td>{x.views ?? "—"}</td><td>{x.clicks ?? "—"}</td><td>{x.conversions ?? "—"}</td>
                  <td>{pct(x.ctr)}</td><td>{pct(x.cvr)}</td><td>{x.spend_micros != null ? money(x.spend_micros) : "—"}</td><td>{x.cpa_micros != null ? money(x.cpa_micros) : "—"}</td>
                  <td>{money(r.production_cost_micros)}</td>
                </tr>
              );
            })}
          </Table>
        </Card>
      ))}
    </div>
  );
}

function MetricForm({ variants, onDone }: { variants: any[]; onDone: () => void }) {
  const { t } = useTranslation();
  const pubs = useList<any>("publications", "/publications");
  const crud = useCrud("report", "/metrics");
  const fields: FieldDef[] = [
    { name: "variant_id", label: t("campaigns.variant"), type: "select", options: variants.map((v) => ({ value: v.id, label: v.label })) },
    { name: "publication_id", label: t("campaigns.publication"), type: "select", options: pubs.data?.filter((p) => variants.some((v) => v.id === p.variant_id)).map((p) => ({ value: p.id, label: `${t(`platform.${p.platform}`, { defaultValue: p.platform })} · ${date(p.created_at, false)}` })) },
    { name: "measure_type", label: t("metrics.type"), type: "select", required: true, options: ["organic", "paid", "intrinsic"].map((m) => ({ value: m, label: t(`measure.${m}`) })) },
    { name: "source", label: t("metrics.source") },
    { name: "impressions", label: t("metrics.impressions"), type: "number" }, { name: "views", label: t("metrics.views"), type: "number" },
    { name: "clicks", label: t("metrics.clicks"), type: "number" }, { name: "conversions", label: t("metrics.conversions"), type: "number" },
    { name: "spend_micros", label: t("metrics.spend"), type: "money" }, { name: "captured_at", label: t("metrics.captured_at"), type: "datetime" },
  ];
  return <EntityForm fields={fields} defaults={{ measure_type: "organic" }} submitting={crud.create.isPending} onSubmit={(v) => crud.create.mutate({ ...v }, { onSuccess: onDone })} submitLabel={t("metrics.record")} />;
}

export function Publications({ variantIds, presetRender }: { variantIds?: string[]; presetRender?: string | null }) {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const toast = useToast();
  const list = useList<any>("publications", "/publications");
  const renders = useList<any>("renders", "/renders", { limit: 200 });
  const crud = useCrud("publications", "/publications");
  const [creating, setCreating] = useState(!!presetRender);
  const [approve, setApprove] = useState<any | null>(null);
  const [rights, setRights] = useState(false);
  const [schedule, setSchedule] = useState<any | null>(null);
  const [at, setAt] = useState("");
  const [exported, setExported] = useState<any | null>(null);
  const items = (list.data ?? []).filter((p) => !variantIds || variantIds.includes(p.variant_id));
  const act = useAction(({ id, action, body }: { id: string; action: string; body?: any }) => post(`/publications/${id}/${action}`, body ?? {}), { invalidate: ["publications"], success: "common.saved" });
  const exp = useAction((id: string) => post<any>(`/publications/${id}/export`), { invalidate: ["publications"], onSuccess: setExported });
  const fields: FieldDef[] = [
    { name: "render_id", label: t("campaigns.render"), type: "select", required: true, options: renders.data?.filter((r) => r.output_asset_id).map((r) => ({ value: r.id, label: `${r.asset?.name ?? r.format} · ${date(r.created_at, false)}${r.approved_at ? "" : ` (${t("renders.to_review")})`}` })) },
    { name: "platform", label: t("brief.platform"), type: "select", required: true, options: PLATFORMS.map((p) => ({ value: p, label: t(`platform.${p}`) })) },
    { name: "caption", label: t("campaigns.caption"), type: "textarea" },
    { name: "ai_disclosure", label: t("campaigns.ai_disclosure"), type: "bool" },
    { name: "affiliate_disclosure", label: t("campaigns.affiliate_disclosure"), type: "bool" },
  ];
  return (
    <>
      <div className="mb-4 flex justify-between gap-2"><p className="text-sm text-muted">{t("campaigns.publish_policy")}</p>{canWrite && <Button variant="primary" icon={<Plus className="size-4" />} onClick={() => setCreating(true)}>{t("campaigns.new_publication")}</Button>}</div>
      {list.isLoading ? <Spinner /> : !items.length ? <Empty title={t("campaigns.no_publications")} /> : (
        <Table head={[t("brief.platform"), t("fields.status"), t("campaigns.caption"), t("campaigns.scheduled"), ""]}>
          {items.map((p) => (
            <tr key={p.id}>
              <td>{t(`platform.${p.platform}`, { defaultValue: p.platform })}</td>
              <td><Badge tone={p.status === "approved" || p.status === "exported" || p.status === "published" ? "ok" : p.status === "failed" ? "bad" : p.status === "scheduled" ? "info" : "muted"}>{t(`pub_status.${p.status}`)}</Badge></td>
              <td className="max-w-xs truncate">{p.caption || "—"}</td>
              <td>{p.scheduled_at ? date(p.scheduled_at) : "—"}</td>
              <td className="whitespace-nowrap text-right">
                {canWrite && p.status === "draft" && <Button size="sm" icon={<CheckCircle2 className="size-4" />} onClick={() => { setApprove(p); setRights(false); }}>{t("campaigns.approve")}</Button>}
                {canWrite && ["approved", "scheduled", "exported"].includes(p.status) && <Button size="sm" variant="ghost" icon={<Download className="size-4" />} loading={exp.isPending} onClick={() => exp.mutate(p.id)}>{t("campaigns.export")}</Button>}
                {canWrite && p.status === "approved" && <Button size="sm" variant="ghost" icon={<CalendarClock className="size-4" />} onClick={() => setSchedule(p)}>{t("campaigns.schedule")}</Button>}
                {canWrite && ["draft", "approved", "scheduled", "failed"].includes(p.status) && <Button size="sm" variant="ghost" icon={<XCircle className="size-4" />} onClick={() => act.mutate({ id: p.id, action: "cancel" })} aria-label={t("common.cancel")} />}
              </td>
            </tr>
          ))}
        </Table>
      )}
      <FormModal open={creating} onClose={() => setCreating(false)} title={t("campaigns.new_publication")} fields={fields} defaults={{ render_id: presetRender ?? "", ai_disclosure: true, platform: "tiktok" }} submitting={crud.create.isPending}
        onSubmit={(v) => crud.create.mutate({ ...v }, { onSuccess: () => setCreating(false) })} />
      <Modal open={!!approve} onClose={() => setApprove(null)} title={t("campaigns.approve")} footer={<><Button variant="ghost" onClick={() => setApprove(null)}>{t("common.cancel")}</Button><Button variant="primary" disabled={!rights} onClick={() => act.mutate({ id: approve.id, action: "approve", body: { rights_checked: rights } }, { onSuccess: () => setApprove(null) })}>{t("campaigns.approve")}</Button></>}>
        <div className="space-y-3 text-sm"><p>{t("campaigns.approve_hint")}</p><Check label={t("campaigns.rights_checked")} checked={rights} onChange={setRights} /></div>
      </Modal>
      <Modal open={!!schedule} onClose={() => setSchedule(null)} title={t("campaigns.schedule")} footer={<Button variant="primary" disabled={!at} onClick={() => act.mutate({ id: schedule.id, action: "schedule", body: { at: new Date(at).toISOString() } }, { onSuccess: () => setSchedule(null) })}>{t("campaigns.schedule")}</Button>}>
        <div className="space-y-3"><p className="text-sm text-muted">{t("campaigns.schedule_hint")}</p><Field label={t("campaigns.when")}>{(id) => <Input id={id} type="datetime-local" value={at} onChange={(e) => setAt(e.target.value)} />}</Field></div>
      </Modal>
      <Modal open={!!exported} onClose={() => setExported(null)} title={t("campaigns.export")} wide>
        {exported && (
          <div className="space-y-4 text-sm">
            {exported.simulated && <p className="text-warn">{t("media.simulated_hint")}</p>}
            <p className="text-muted">{exported.instructions}</p>
            <a className="inline-flex items-center gap-2 rounded-lg bg-accent px-4 py-2 font-medium text-accent-ink" href={exported.download_url} download={exported.file_name}><Download className="size-4" />{exported.file_name}</a>
            <Field label={t("campaigns.caption")}>{(id) => <Textarea id={id} readOnly value={exported.caption} className="min-h-32" />}</Field>
            <Button icon={<Copy className="size-4" />} onClick={() => { void navigator.clipboard?.writeText(exported.caption); toast.push({ tone: "ok", title: t("common.copied") }); }}>{t("common.copy")}</Button>
          </div>
        )}
      </Modal>
    </>
  );
}

function CampaignDetail({ id }: { id: string }) {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const nav = useNavigate();
  const c = useQuery({ queryKey: ["campaigns", id], queryFn: () => get<any>(`/campaigns/${id}`) });
  const variants = useList<any>("variants", "/ad-variants", { campaign_id: id }, { refetchInterval: 20_000 });
  const renders = useList<any>("renders", "/renders", { limit: 200 });
  const crud = useCrud("campaigns", "/campaigns");
  const fields = useCampaignFields();
  const [tab, setTab] = useState<"variants" | "generate" | "report" | "publications" | "metrics" | "settings">("variants");
  if (c.isLoading) return <Spinner />;
  if (c.error) return <ErrorBox error={c.error} />;
  const camp = c.data;
  return (
    <>
      <PageHeader title={camp.name} subtitle={[camp.objective, camp.audience].filter(Boolean).join(" · ")} actions={<><Badge tone={camp.status === "active" ? "ok" : "muted"}>{t(`campaigns.status.${camp.status}`)}</Badge>{camp.is_affiliate && <Badge tone="warn">{t("brief.affiliate")}</Badge>}</>} />
      <Tabs value={tab} onChange={setTab} items={(["variants", "generate", "report", "publications", "metrics", "settings"] as const).map((x) => ({ id: x, label: t(`campaigns.tabs.${x}`) }))} />
      {tab === "variants" && (variants.isLoading ? <Spinner /> : !variants.data?.length ? <Empty title={t("campaigns.no_variants")} hint={t("campaigns.no_variants_hint")} action={canWrite && <Button onClick={() => setTab("generate")}>{t("campaigns.tabs.generate")}</Button>} /> : (
        <ul className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
          {variants.data.map((v) => {
            const r = renders.data?.find((x) => x.id === v.render_id);
            return (
              <li key={v.id} className="rounded-xl border border-line bg-panel p-3">
                <div className="mb-2 flex items-center gap-2"><span className="flex size-8 items-center justify-center rounded-full bg-accent/20 font-semibold text-accent">{v.label}</span><span className="flex-1 text-sm">{t(`template.${v.template}`, { defaultValue: v.template })}</span><Badge>{t(`variant_status.${v.status}`, { defaultValue: v.status })}</Badge></div>
                {v.angle && <p className="mb-2 text-xs text-muted">{v.angle}</p>}
                {r?.asset?.id ? <MediaPlayer asset={{ id: r.asset.id, kind: "video", name: r.asset.name }} /> : v.job_id ? <Link to={`/generations/${v.job_id}`} className="text-sm text-accent">{t("campaigns.follow_job")}</Link> : null}
              </li>
            );
          })}
        </ul>
      ))}
      {tab === "generate" && <Card><GenerateVariants campaign={camp} /></Card>}
      {tab === "report" && <Report id={id} />}
      {tab === "publications" && <Card><Publications variantIds={(variants.data ?? []).map((v) => v.id)} /></Card>}
      {tab === "metrics" && <Card title={t("metrics.title")}><p className="mb-4 text-sm text-muted">{t("metrics.hint")}</p><MetricForm variants={variants.data ?? []} onDone={() => setTab("report")} /></Card>}
      {tab === "settings" && (
        <Card actions={canWrite && <ConfirmButton label={t("common.delete")} icon={<Trash2 className="size-4" />} confirm={t("campaigns.confirm_delete")} onConfirm={() => crud.remove.mutate(id, { onSuccess: () => nav("/campagnes") })} />}>
          {canWrite ? <EntityForm fields={fields} initial={camp} submitting={crud.update.isPending} onSubmit={(v) => Object.keys(v).length && crud.update.mutate({ id, ...v }, { onSuccess: () => c.refetch() })} /> : <p className="text-sm text-muted">{t("auth.read_only")}</p>}
        </Card>
      )}
    </>
  );
}

function CampaignList() {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const [params] = useSearchParams();
  const [tab, setTab] = useState<"campaigns" | "publications">(params.get("publier") ? "publications" : "campaigns");
  const list = useList<any>("campaigns", "/campaigns");
  const crud = useCrud("campaigns", "/campaigns");
  const fields = useCampaignFields();
  const [creating, setCreating] = useState(false);
  const nav = useNavigate();
  return (
    <>
      <PageHeader title={t("campaigns.title")} subtitle={t("campaigns.subtitle")} actions={canWrite && tab === "campaigns" && <Button variant="primary" icon={<Plus className="size-4" />} onClick={() => setCreating(true)}>{t("campaigns.new")}</Button>} />
      <Tabs value={tab} onChange={setTab} items={[{ id: "campaigns", label: t("campaigns.title") }, { id: "publications", label: t("campaigns.tabs.publications") }]} />
      {tab === "campaigns" && (list.isLoading ? <Spinner /> : list.error ? <ErrorBox error={list.error} /> : !list.data?.length ? <Empty title={t("campaigns.empty")} hint={t("campaigns.empty_hint")} /> : (
        <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
          {list.data.map((c) => (
            <li key={c.id}><Link to={`/campagnes/${c.id}`} className="block rounded-xl border border-line bg-panel p-4 hover:border-accent/60">
              <div className="flex items-center gap-2"><Send className="size-4 text-accent" /><span className="flex-1 font-medium">{c.name}</span><Badge tone={c.status === "active" ? "ok" : "muted"}>{t(`campaigns.status.${c.status}`)}</Badge></div>
              <p className="mt-2 line-clamp-2 text-sm text-muted">{c.objective || c.audience || "—"}</p>
              <p className="mt-2 text-xs text-muted">{c.starts_on ? `${date(c.starts_on, false)} → ${c.ends_on ? date(c.ends_on, false) : "…"}` : ""}</p>
            </Link></li>
          ))}
        </ul>
      ))}
      {tab === "publications" && <Card><Publications presetRender={params.get("publier")} /></Card>}
      <FormModal open={creating} onClose={() => setCreating(false)} title={t("campaigns.new")} fields={fields} defaults={{ status: "draft" }} submitting={crud.create.isPending}
        onSubmit={(v) => crud.create.mutate({ status: "draft", ...v }, { onSuccess: (r: any) => { setCreating(false); nav(`/campagnes/${r.id}`); } })} />
    </>
  );
}

export default function Campaigns() {
  const { id } = useParams();
  return id ? <CampaignDetail id={id} /> : <CampaignList />;
}

