// Studio de montage : timeline (plans, transitions, pistes audio, textes, sous-titres),
// sauvegarde versionnée, rendu FFmpeg asynchrone, validation et recadrages.
import { useQuery } from "@tanstack/react-query";
import { ArrowLeft, ArrowRight, CheckCircle2, Plus, Save, Trash2, Wand2 } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate, useParams, useSearchParams } from "react-router";
import { get, patch, post } from "../api/client";
import { Launcher } from "../components/jobs";
import { AssetPicker, AssetThumb, MediaPlayer, type Asset } from "../components/media";
import { Badge, Button, Card, Check, Empty, ErrorBox, Field, Input, Modal, PageHeader, Select, Spinner, Tabs, Textarea, cx } from "../components/ui";
import { useAuth } from "../lib/auth";
import { ASPECTS } from "../lib/domain";
import { date, duration } from "../lib/format";
import { useAction, useCrud, useList } from "../lib/hooks";

type Clip = { asset_id: string; duration_ms: number; trim_start_ms?: number; fit?: string; transition_in?: { kind: string; duration_ms: number } | null; keep_audio?: boolean; volume?: number; motion?: string | null; speed?: number | null };
type AudioT = { asset_id: string; role: string; start_ms?: number; volume?: number; fade_in_ms?: number; fade_out_ms?: number; duck_under_voice?: boolean; loop_to_end?: boolean };
type Overlay = { content: any; start_ms: number; end_ms: number; anchor?: string; margin?: number; animation?: string };
type Timeline = { width: number; height: number; fps: number; background?: string; clips: Clip[]; audio: AudioT[]; overlays: Overlay[]; subtitles?: { cues: { start_ms: number; end_ms: number; text: string }[]; burn: boolean; style?: any } | null; loudnorm?: boolean };

const TRANSITIONS = ["fade", "dissolve", "wipe_left", "wipe_right", "slide_up", "slide_left", "circle_open", "zoom_in"];
const MOTIONS = ["none", "zoom_in", "zoom_out", "pan_left", "pan_right"];
const ANCHORS = ["top_left", "top", "top_right", "left", "center", "right", "bottom_left", "bottom", "bottom_right"];
const ANIMS = ["none", "fade", "slide_up", "pop", "typewriter"];
const aspectOf = (w: number, h: number) => Object.entries(ASPECTS).find(([, [aw, ah]]) => aw === w && ah === h)?.[0] ?? `${w}×${h}`;
const total = (tl: Timeline) => tl.clips.reduce((s, c, i) => s + c.duration_ms - (i > 0 && c.transition_in ? c.transition_in.duration_ms : 0), 0);
const sec = (ms: number) => Math.round(ms / 100) / 10;
const ms = (s: string | number) => Math.max(0, Math.round(Number(String(s).replace(",", ".")) * 1000));

/** Répartit un texte en sous-titres sur la durée (≈ 2,5 mots/s, au plus 7 mots par ligne). */
export function autoCues(text: string, totalMs: number) {
  const words = text.split(/\s+/).filter(Boolean);
  if (!words.length || totalMs <= 0) return [];
  const chunks: string[] = [];
  for (let i = 0; i < words.length; i += 7) chunks.push(words.slice(i, i + 7).join(" "));
  const per = totalMs / chunks.length;
  return chunks.map((c, i) => ({ start_ms: Math.round(i * per), end_ms: Math.round((i + 1) * per), text: c }));
}

function NewEdit({ onClose, projectId }: { onClose: () => void; projectId?: string }) {
  const { t } = useTranslation();
  const nav = useNavigate();
  const projects = useList<any>("projects", "/projects", { status: "active" });
  const [s, setS] = useState({ name: "", project: projectId ?? "", aspect: "9:16", asset: null as string | null, a: undefined as Asset | undefined });
  const crud = useCrud("edits", "/edits");
  const create = () => {
    const [w, h] = ASPECTS[s.aspect];
    const d = s.a?.duration_ms ?? 3000;
    const timeline: Timeline = { width: w, height: h, fps: 30, clips: [{ asset_id: s.asset!, duration_ms: d, keep_audio: s.a?.kind === "video", volume: 1 }], audio: [], overlays: [], subtitles: null, loudnorm: true };
    crud.create.mutate({ name: s.name, project_id: s.project, timeline }, { onSuccess: (r: any) => nav(`/montage/${r.id}`) });
  };
  return (
    <Modal open onClose={onClose} title={t("editing.new")}>
      <div className="space-y-4">
        <Field label={t("fields.name") + " *"}>{(id) => <Input id={id} value={s.name} onChange={(e) => setS({ ...s, name: e.target.value })} />}</Field>
        <Field label={t("fields.project") + " *"}>{(id) => <Select id={id} value={s.project} onChange={(e) => setS({ ...s, project: e.target.value })}><option value="">—</option>{projects.data?.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}</Select>}</Field>
        <Field label={t("creation.aspect")}>{(id) => <Select id={id} value={s.aspect} onChange={(e) => setS({ ...s, aspect: e.target.value })}>{Object.keys(ASPECTS).map((a) => <option key={a} value={a}>{t(`aspect.${a.replace(":", "_")}`)}</option>)}</Select>}</Field>
        <AssetPicker label={t("editing.first_clip") + " *"} value={s.asset} onChange={(id, a) => setS({ ...s, asset: id, a })} projectId={s.project || undefined} />
        <div className="flex justify-end gap-2"><Button variant="ghost" onClick={onClose}>{t("common.cancel")}</Button><Button variant="primary" disabled={!s.name.trim() || !s.project || !s.asset} loading={crud.create.isPending} onClick={create}>{t("common.create")}</Button></div>
      </div>
    </Modal>
  );
}

function RendersPanel({ editId, projectId, highlight }: { editId?: string; projectId?: string; highlight?: string | null }) {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const list = useList<any>("renders", "/renders", { project_id: projectId, limit: 100 });
  const items = (list.data ?? []).filter((r) => !editId || r.edit_id === editId || r.id === highlight);
  const approve = useAction((id: string) => post(`/renders/${id}/approve`), { success: "renders.approved_ok", invalidate: ["renders"] });
  const [reframe, setReframe] = useState<any | null>(null);
  const [aspect, setAspect] = useState("1:1");
  if (list.isLoading) return <Spinner />;
  if (!items.length) return <Empty title={t("renders.empty")} hint={t("renders.empty_hint")} />;
  return (
    <>
      <ul className="grid gap-4 sm:grid-cols-2">
        {items.map((r) => (
          <li key={r.id} className={cx("rounded-xl border bg-panel p-3", r.id === highlight ? "border-accent" : "border-line")}>
            {r.asset?.id ? <MediaPlayer asset={{ id: r.asset.id, kind: "video", name: r.asset.name }} /> : <p className="text-sm text-muted">{t("renders.no_output")}</p>}
            <div className="mt-2 flex flex-wrap items-center gap-2 text-sm">
              <span className="min-w-0 flex-1 truncate">{r.asset?.name ?? r.format}</span>
              {r.asset?.maturity === "simulated" && <Badge tone="warn">{t("maturity.simulated")}</Badge>}
              {r.approved_at ? <Badge tone="ok">{t("renders.approved")}</Badge> : <Badge>{t("renders.to_review")}</Badge>}
            </div>
            <p className="text-xs text-muted">{r.asset?.width}×{r.asset?.height} · {duration(r.asset?.duration_ms)} · {date(r.created_at)}</p>
            {canWrite && (
              <div className="mt-2 flex flex-wrap gap-2">
                {!r.approved_at && <Button size="sm" icon={<CheckCircle2 className="size-4" />} loading={approve.isPending} onClick={() => approve.mutate(r.id)}>{t("renders.approve")}</Button>}
                <Button size="sm" variant="ghost" onClick={() => setReframe(r)}>{t("renders.reframe")}</Button>
                {r.approved_at && <Link className="self-center text-sm text-accent" to={`/campagnes?publier=${r.id}`}>{t("renders.publish")}</Link>}
              </div>
            )}
          </li>
        ))}
      </ul>
      <Modal open={!!reframe} onClose={() => setReframe(null)} title={t("renders.reframe")}>
        {reframe && (
          <div className="space-y-4">
            <p className="text-sm text-muted">{t("renders.reframe_hint")}</p>
            <Field label={t("creation.aspect")}>{(id) => <Select id={id} value={aspect} onChange={(e) => setAspect(e.target.value)}>{Object.keys(ASPECTS).map((a) => <option key={a} value={a}>{t(`aspect.${a.replace(":", "_")}`)}</option>)}</Select>}</Field>
            <Launcher preview={null} label={t("renders.reframe")} submit={() => post(`/renders/${reframe.id}/reframe`, { aspect })} />
          </div>
        )}
      </Modal>
    </>
  );
}

function EditList() {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const [params] = useSearchParams();
  const [project, setProject] = useState(params.get("projet") ?? "");
  const projects = useList<any>("projects", "/projects");
  const list = useList<any>("edits", "/edits", { project_id: project || undefined });
  const [creating, setCreating] = useState(false);
  const [tab, setTab] = useState<"edits" | "renders">(params.get("rendu") ? "renders" : "edits");
  return (
    <>
      <PageHeader title={t("editing.title")} subtitle={t("editing.subtitle")} actions={canWrite && <Button variant="primary" icon={<Plus className="size-4" />} onClick={() => setCreating(true)}>{t("editing.new")}</Button>} />
      <div className="mb-4 flex flex-wrap items-end gap-3">
        <Field label={t("fields.project")}>{(id) => <Select id={id} value={project} onChange={(e) => setProject(e.target.value)}><option value="">{t("common.all")}</option>{projects.data?.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}</Select>}</Field>
      </div>
      <Tabs value={tab} onChange={setTab} items={[{ id: "edits", label: t("editing.tab_edits") }, { id: "renders", label: t("editing.tab_renders") }]} />
      {tab === "edits" && (list.isLoading ? <Spinner /> : list.error ? <ErrorBox error={list.error} /> : !list.data?.length ? <Empty title={t("editing.empty")} hint={t("editing.empty_hint")} /> : (
        <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
          {list.data.map((e) => (
            <li key={e.id}>
              <Link to={`/montage/${e.id}`} className="flex gap-3 rounded-xl border border-line bg-panel p-3 hover:border-accent/60">
                <div className="w-16 shrink-0">{e.timeline?.clips?.[0] && <AssetThumb asset={{ id: e.timeline.clips[0].asset_id, kind: "image", name: e.name }} />}</div>
                <div className="min-w-0">
                  <p className="truncate font-medium">{e.name}</p>
                  <p className="text-xs text-muted">{aspectOf(e.timeline.width, e.timeline.height)} · {t("editing.clips", { count: e.timeline.clips.length })} · {duration(total(e.timeline))}</p>
                  <p className="text-xs text-muted">{projects.data?.find((p) => p.id === e.project_id)?.name} · {date(e.updated_at)}</p>
                </div>
              </Link>
            </li>
          ))}
        </ul>
      ))}
      {tab === "renders" && <RendersPanel projectId={project || undefined} highlight={params.get("rendu")} />}
      {creating && <NewEdit projectId={project || undefined} onClose={() => setCreating(false)} />}
    </>
  );
}

function Num({ label, value, onChange, step = 0.1, min = 0, max }: { label: string; value: number; onChange: (v: number) => void; step?: number; min?: number; max?: number }) {
  return <Field label={label}>{(id) => <Input id={id} type="number" step={step} min={min} max={max} value={value} onChange={(e) => onChange(Number(e.target.value))} />}</Field>;
}

function ClipInspector({ c, i, onChange }: { c: Clip; i: number; onChange: (c: Clip) => void }) {
  const { t } = useTranslation();
  return (
    <div className="grid gap-3 sm:grid-cols-2">
      <Num label={t("editing.duration_s")} value={sec(c.duration_ms)} onChange={(v) => onChange({ ...c, duration_ms: ms(v) })} min={0.2} />
      <Num label={t("editing.trim_s")} value={sec(c.trim_start_ms ?? 0)} onChange={(v) => onChange({ ...c, trim_start_ms: ms(v) })} />
      <Field label={t("editing.fit")}>{(id) => <Select id={id} value={c.fit ?? "cover"} onChange={(e) => onChange({ ...c, fit: e.target.value })}><option value="cover">{t("editing.fit_cover")}</option><option value="contain">{t("editing.fit_contain")}</option></Select>}</Field>
      <Field label={t("editing.motion")}>{(id) => <Select id={id} value={c.motion ?? "none"} onChange={(e) => onChange({ ...c, motion: e.target.value === "none" ? null : e.target.value })}>{MOTIONS.map((m) => <option key={m} value={m}>{t(`editing.motions.${m}`)}</option>)}</Select>}</Field>
      {i > 0 && (
        <>
          <Field label={t("editing.transition")}>{(id) => <Select id={id} value={c.transition_in?.kind ?? ""} onChange={(e) => onChange({ ...c, transition_in: e.target.value ? { kind: e.target.value, duration_ms: c.transition_in?.duration_ms ?? 400 } : null })}><option value="">{t("editing.cut")}</option>{TRANSITIONS.map((x) => <option key={x} value={x}>{t(`editing.transitions.${x}`)}</option>)}</Select>}</Field>
          {c.transition_in && <Num label={t("editing.transition_s")} value={sec(c.transition_in.duration_ms)} onChange={(v) => onChange({ ...c, transition_in: { ...c.transition_in!, duration_ms: ms(v) } })} />}
        </>
      )}
      <Num label={t("editing.speed")} value={c.speed ?? 1} onChange={(v) => onChange({ ...c, speed: v === 1 ? null : v })} step={0.25} min={0.25} max={4} />
      <Num label={t("editing.volume")} value={c.volume ?? 1} onChange={(v) => onChange({ ...c, volume: v })} step={0.1} max={4} />
      <div className="sm:col-span-2"><Check label={t("editing.keep_audio")} checked={!!c.keep_audio} onChange={(v) => onChange({ ...c, keep_audio: v })} /></div>
    </div>
  );
}

function EditorView({ id }: { id: string }) {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const e = useQuery({ queryKey: ["edits", id], queryFn: () => get<any>(`/edits/${id}`) });
  const [tl, setTl] = useState<Timeline | null>(null);
  const [name, setName] = useState("");
  const [dirty, setDirty] = useState(false);
  const [sel, setSel] = useState(0);
  const [tab, setTab] = useState<"clips" | "audio" | "text" | "subs" | "format" | "renders">("clips");
  const [adding, setAdding] = useState<string | null>(null);
  const [subText, setSubText] = useState("");
  const assets = useList<Asset>("assets", "/assets", { limit: 200 });
  useEffect(() => { if (e.data && !dirty) { setTl({ audio: [], overlays: [], ...e.data.timeline }); setName(e.data.name); } }, [e.data]); // eslint-disable-line react-hooks/exhaustive-deps
  const up = (f: (x: Timeline) => Timeline) => { setTl((x) => (x ? f(structuredClone(x)) : x)); setDirty(true); };
  const save = useAction(() => patch(`/edits/${id}`, { name, timeline: tl }), { success: "common.saved", invalidate: ["edits"], onSuccess: () => setDirty(false) });
  const assetById = useMemo(() => new Map((assets.data ?? []).map((a) => [a.id, a])), [assets.data]);
  if (e.isLoading || !tl) return <Spinner />;
  if (e.error) return <ErrorBox error={e.error} />;
  const totalMs = total(tl);
  const clip = tl.clips[sel];
  const addClip = (aid: string | null, a?: Asset) => { if (!aid) return; up((x) => { x.clips.push({ asset_id: aid, duration_ms: a?.duration_ms ?? 3000, keep_audio: a?.kind === "video", volume: 1 }); return x; }); setSel(tl.clips.length); setAdding(null); };
  return (
    <>
      <PageHeader title={name} subtitle={`${aspectOf(tl.width, tl.height)} · ${duration(totalMs)} · v${e.data.version ?? 1}`} actions={
        <>
          <Link to="/montage" className="text-sm text-muted hover:text-ink">{t("common.back")}</Link>
          {canWrite && <Button icon={<Save className="size-4" />} variant={dirty ? "primary" : "secondary"} loading={save.isPending} disabled={!dirty} onClick={() => save.mutate(undefined)}>{dirty ? t("editing.save") : t("common.saved")}</Button>}
        </>
      } />
      <div className="grid gap-6 xl:grid-cols-[minmax(0,1fr)_380px]">
        <div className="space-y-4">
          <Card>
            <div className="mx-auto max-w-sm">{clip ? <MediaPlayer asset={{ id: clip.asset_id, kind: assetById.get(clip.asset_id)?.kind ?? "video", name: "" }} /> : <Empty title={t("editing.no_clip")} />}</div>
          </Card>
          <Card title={t("editing.timeline")} actions={canWrite && <Button size="sm" icon={<Plus className="size-4" />} onClick={() => setAdding("clip")}>{t("editing.add_clip")}</Button>}>
            <div className="scroll-thin flex gap-1 overflow-x-auto pb-2" role="listbox" aria-label={t("editing.timeline")}>
              {tl.clips.map((c, i) => (
                <button key={i} role="option" aria-selected={i === sel} onClick={() => setSel(i)} style={{ minWidth: Math.max(72, (c.duration_ms / Math.max(totalMs, 1)) * 900) }}
                  className={cx("relative shrink-0 rounded-lg border p-1 text-left", i === sel ? "border-accent bg-accent/10" : "border-line bg-panel-2")}>
                  <div className="h-12 w-16"><AssetThumb asset={{ id: c.asset_id, kind: assetById.get(c.asset_id)?.kind ?? "image", name: "" }} className="h-12 aspect-auto" /></div>
                  <span className="mt-1 block text-xs">{i + 1} · {sec(c.duration_ms)} s</span>
                  {c.transition_in && <span className="absolute left-0 top-0 -translate-x-1/2 rounded bg-accent px-1 text-[10px] text-accent-ink">⨯</span>}
                </button>
              ))}
            </div>
            {tl.audio.length > 0 && <p className="mt-2 text-xs text-muted">{t("editing.audio_tracks", { count: tl.audio.length })} · {t("editing.overlays", { count: tl.overlays.length })} · {t("editing.cues", { count: tl.subtitles?.cues.length ?? 0 })}</p>}
          </Card>
        </div>
        <Card>
          <Tabs value={tab} onChange={setTab} items={[{ id: "clips", label: t("editing.tabs.clip") }, { id: "audio", label: t("editing.tabs.audio") }, { id: "text", label: t("editing.tabs.text") }, { id: "subs", label: t("editing.tabs.subs") }, { id: "format", label: t("editing.tabs.format") }, { id: "renders", label: t("editing.tabs.render") }]} />
          {tab === "clips" && (clip ? (
            <div className="space-y-4">
              <ClipInspector c={clip} i={sel} onChange={(c) => up((x) => { x.clips[sel] = c; return x; })} />
              {canWrite && (
                <div className="flex flex-wrap gap-2">
                  <Button size="sm" icon={<ArrowLeft className="size-4" />} disabled={sel === 0} onClick={() => { up((x) => { [x.clips[sel - 1], x.clips[sel]] = [x.clips[sel], x.clips[sel - 1]]; if (sel - 1 === 0) x.clips[0].transition_in = null; return x; }); setSel(sel - 1); }} aria-label={t("editing.move_left")} />
                  <Button size="sm" icon={<ArrowRight className="size-4" />} disabled={sel >= tl.clips.length - 1} onClick={() => { up((x) => { [x.clips[sel + 1], x.clips[sel]] = [x.clips[sel], x.clips[sel + 1]]; x.clips[0].transition_in = null; return x; }); setSel(sel + 1); }} aria-label={t("editing.move_right")} />
                  <Button size="sm" variant="danger" icon={<Trash2 className="size-4" />} disabled={tl.clips.length <= 1} onClick={() => { up((x) => { x.clips.splice(sel, 1); if (x.clips[0]) x.clips[0].transition_in = null; return x; }); setSel(Math.max(0, sel - 1)); }}>{t("common.delete")}</Button>
                </div>
              )}
            </div>
          ) : <Empty title={t("editing.no_clip")} />)}
          {tab === "audio" && (
            <div className="space-y-4">
              {tl.audio.map((a, i) => (
                <div key={i} className="space-y-3 rounded-lg border border-line p-3">
                  <div className="flex items-center gap-2 text-sm"><Badge>{t(`editing.roles.${a.role}`)}</Badge><span className="flex-1 truncate">{assetById.get(a.asset_id)?.name ?? a.asset_id.slice(0, 8)}</span><Button size="sm" variant="ghost" icon={<Trash2 className="size-4" />} aria-label={t("common.delete")} onClick={() => up((x) => { x.audio.splice(i, 1); return x; })} /></div>
                  <div className="grid grid-cols-2 gap-3">
                    <Field label={t("editing.role")}>{(fid) => <Select id={fid} value={a.role} onChange={(e) => up((x) => { x.audio[i].role = e.target.value; return x; })}>{["voice", "music", "sfx"].map((r) => <option key={r} value={r}>{t(`editing.roles.${r}`)}</option>)}</Select>}</Field>
                    <Num label={t("editing.start_s")} value={sec(a.start_ms ?? 0)} onChange={(v) => up((x) => { x.audio[i].start_ms = ms(v); return x; })} />
                    <Num label={t("editing.volume")} value={a.volume ?? 1} onChange={(v) => up((x) => { x.audio[i].volume = v; return x; })} max={4} />
                    <Num label={t("editing.fade_out_s")} value={sec(a.fade_out_ms ?? 0)} onChange={(v) => up((x) => { x.audio[i].fade_out_ms = ms(v); return x; })} />
                  </div>
                  <Check label={t("editing.duck")} checked={!!a.duck_under_voice} onChange={(v) => up((x) => { x.audio[i].duck_under_voice = v; return x; })} />
                  <Check label={t("editing.loop")} checked={!!a.loop_to_end} onChange={(v) => up((x) => { x.audio[i].loop_to_end = v; return x; })} />
                </div>
              ))}
              {canWrite && <AssetPicker label={t("editing.add_audio")} kind="audio" value={null} allowClear={false} onChange={(aid) => aid && up((x) => { x.audio.push({ asset_id: aid, role: x.audio.some((y) => y.role === "voice") ? "music" : "voice", start_ms: 0, volume: 1 }); return x; })} />}
            </div>
          )}
          {tab === "text" && (
            <div className="space-y-4">
              {tl.overlays.map((o, i) => (
                <div key={i} className="space-y-3 rounded-lg border border-line p-3">
                  {o.content.type === "text"
                    ? <Field label={t("editing.text")}>{(fid) => <Input id={fid} value={o.content.text} onChange={(e) => up((x) => { x.overlays[i].content.text = e.target.value; return x; })} />}</Field>
                    : <p className="text-sm">{t("editing.image_overlay")} · {assetById.get(o.content.asset_id)?.name}</p>}
                  <div className="grid grid-cols-2 gap-3">
                    <Num label={t("editing.start_s")} value={sec(o.start_ms)} onChange={(v) => up((x) => { x.overlays[i].start_ms = ms(v); return x; })} />
                    <Num label={t("editing.end_s")} value={sec(o.end_ms)} onChange={(v) => up((x) => { x.overlays[i].end_ms = ms(v); return x; })} />
                    <Field label={t("editing.anchor")}>{(fid) => <Select id={fid} value={o.anchor ?? "center"} onChange={(e) => up((x) => { x.overlays[i].anchor = e.target.value; return x; })}>{ANCHORS.map((a) => <option key={a} value={a}>{t(`editing.anchors.${a}`)}</option>)}</Select>}</Field>
                    <Field label={t("editing.animation")}>{(fid) => <Select id={fid} value={o.animation ?? "none"} onChange={(e) => up((x) => { x.overlays[i].animation = e.target.value; return x; })}>{ANIMS.map((a) => <option key={a} value={a}>{t(`editing.anims.${a}`)}</option>)}</Select>}</Field>
                    {o.content.type === "text" && <Num label={t("editing.font_size")} value={o.content.font_size ?? 64} step={2} onChange={(v) => up((x) => { x.overlays[i].content.font_size = v; return x; })} />}
                    {o.content.type === "text" && <Field label={t("editing.color")}>{(fid) => <Input id={fid} type="color" value={o.content.color?.startsWith("#") ? o.content.color : "#ffffff"} onChange={(e) => up((x) => { x.overlays[i].content.color = e.target.value; return x; })} />}</Field>}
                  </div>
                  {o.content.type === "text" && <Check label={t("editing.box")} checked={!!o.content.box_color} onChange={(v) => up((x) => { x.overlays[i].content.box_color = v ? "black@0.5" : null; return x; })} />}
                  <Button size="sm" variant="ghost" icon={<Trash2 className="size-4" />} onClick={() => up((x) => { x.overlays.splice(i, 1); return x; })}>{t("common.delete")}</Button>
                </div>
              ))}
              {canWrite && (
                <div className="flex flex-wrap gap-2">
                  <Button size="sm" icon={<Plus className="size-4" />} onClick={() => up((x) => { x.overlays.push({ content: { type: "text", text: t("editing.default_text"), font_size: 64, color: "#ffffff", bold: true }, start_ms: 0, end_ms: Math.min(3000, totalMs), anchor: "top", animation: "fade" }); return x; })}>{t("editing.add_text")}</Button>
                  <Button size="sm" icon={<Plus className="size-4" />} onClick={() => setAdding("logo")}>{t("editing.add_logo")}</Button>
                </div>
              )}
            </div>
          )}
          {tab === "subs" && (
            <div className="space-y-4">
              <Check label={t("editing.burn")} hint={t("editing.burn_hint")} checked={tl.subtitles?.burn ?? true} onChange={(v) => up((x) => { x.subtitles = { cues: x.subtitles?.cues ?? [], burn: v, style: x.subtitles?.style }; return x; })} />
              <Check label={t("editing.uppercase")} checked={!!tl.subtitles?.style?.uppercase} onChange={(v) => up((x) => { x.subtitles = { cues: x.subtitles?.cues ?? [], burn: x.subtitles?.burn ?? true, style: { ...(x.subtitles?.style ?? {}), uppercase: v } }; return x; })} />
              <div className="space-y-2">
                {(tl.subtitles?.cues ?? []).map((c, i) => (
                  <div key={i} className="grid grid-cols-[70px_70px_1fr_auto] items-center gap-2">
                    <Input aria-label={t("editing.start_s")} type="number" step={0.1} value={sec(c.start_ms)} onChange={(e) => up((x) => { x.subtitles!.cues[i].start_ms = ms(e.target.value); return x; })} />
                    <Input aria-label={t("editing.end_s")} type="number" step={0.1} value={sec(c.end_ms)} onChange={(e) => up((x) => { x.subtitles!.cues[i].end_ms = ms(e.target.value); return x; })} />
                    <Input aria-label={t("editing.text")} value={c.text} onChange={(e) => up((x) => { x.subtitles!.cues[i].text = e.target.value; return x; })} />
                    <Button size="sm" variant="ghost" icon={<Trash2 className="size-4" />} aria-label={t("common.delete")} onClick={() => up((x) => { x.subtitles!.cues.splice(i, 1); return x; })} />
                  </div>
                ))}
              </div>
              {canWrite && <Button size="sm" icon={<Plus className="size-4" />} onClick={() => up((x) => { const cues = x.subtitles?.cues ?? []; const last = cues[cues.length - 1]?.end_ms ?? 0; x.subtitles = { burn: x.subtitles?.burn ?? true, style: x.subtitles?.style, cues: [...cues, { start_ms: last, end_ms: Math.min(last + 2000, Math.max(totalMs, last + 2000)), text: "" }] }; return x; })}>{t("editing.add_cue")}</Button>}
              <Field label={t("editing.auto_text")} hint={t("editing.auto_hint")}>{(fid) => <Textarea id={fid} value={subText} onChange={(e) => setSubText(e.target.value)} />}</Field>
              <Button size="sm" icon={<Wand2 className="size-4" />} disabled={!subText.trim()} onClick={() => up((x) => { x.subtitles = { burn: x.subtitles?.burn ?? true, style: x.subtitles?.style, cues: autoCues(subText, totalMs) }; return x; })}>{t("editing.auto_split")}</Button>
            </div>
          )}
          {tab === "format" && (
            <div className="space-y-4">
              <Field label={t("fields.name")}>{(fid) => <Input id={fid} value={name} onChange={(e) => { setName(e.target.value); setDirty(true); }} />}</Field>
              <Field label={t("creation.aspect")}>{(fid) => <Select id={fid} value={aspectOf(tl.width, tl.height)} onChange={(e) => up((x) => { const [w, h] = ASPECTS[e.target.value]; x.width = w; x.height = h; return x; })}>{Object.keys(ASPECTS).map((a) => <option key={a} value={a}>{t(`aspect.${a.replace(":", "_")}`)}</option>)}</Select>}</Field>
              <Field label={t("editing.fps")}>{(fid) => <Select id={fid} value={tl.fps} onChange={(e) => up((x) => { x.fps = Number(e.target.value); return x; })}>{[24, 25, 30, 50, 60].map((f) => <option key={f} value={f}>{f}</option>)}</Select>}</Field>
              <Check label={t("editing.loudnorm")} hint={t("editing.loudnorm_hint")} checked={tl.loudnorm ?? true} onChange={(v) => up((x) => { x.loudnorm = v; return x; })} />
            </div>
          )}
          {tab === "renders" && (
            <div className="space-y-4">
              {dirty && <p className="text-sm text-warn">{t("editing.save_before_render")}</p>}
              <Launcher disabled={dirty} preview={null} label={t("editing.render")} submit={() => post(`/edits/${id}/render`, { quality: "high" })} />
              <RendersPanel editId={id} projectId={e.data.project_id} />
            </div>
          )}
        </Card>
      </div>
      <Modal open={!!adding} onClose={() => setAdding(null)} title={adding === "logo" ? t("editing.add_logo") : t("editing.add_clip")}>
        <AssetPicker label={t("media.pick")} kind={adding === "logo" ? "image" : undefined} value={null} projectId={e.data.project_id}
          onChange={(aid, a) => {
            if (adding === "logo" && aid) { up((x) => { x.overlays.push({ content: { type: "image", asset_id: aid, width_ratio: 0.22, opacity: 1 }, start_ms: 0, end_ms: totalMs, anchor: "top_right" }); return x; }); setAdding(null); }
            else addClip(aid, a);
          }} />
      </Modal>
    </>
  );
}

export default function Editing() {
  const { id } = useParams();
  return id ? <EditorView id={id} /> : <EditList />;
}
