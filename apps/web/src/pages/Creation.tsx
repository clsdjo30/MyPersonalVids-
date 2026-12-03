// Studio de création : publicité complète (script → voix → avatar → montage), et générations
// unitaires (accroches, contenus, images, voix off, vidéo, lip-sync, outils).
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useSearchParams } from "react-router";
import { post } from "../api/client";
import { BriefForm, briefValid, cleanBrief, emptyBrief } from "../components/brief";
import { EngineSelect, Launcher } from "../components/jobs";
import { AssetPicker } from "../components/media";
import { Card, Check, Field, Input, PageHeader, Select, Tabs, Textarea } from "../components/ui";
import { ASPECTS, MODES } from "../lib/domain";
import { useList } from "../lib/hooks";

type Tab = "ad" | "copy" | "image" | "voice" | "video" | "lipsync" | "tools";

function ProjectSelect({ value, onChange, required }: { value: string; onChange: (v: string) => void; required?: boolean }) {
  const { t } = useTranslation();
  const list = useList<any>("projects", "/projects", { status: "active" });
  return (
    <Field label={t("fields.project") + (required ? " *" : "")} hint={required ? undefined : t("creation.project_optional")}>
      {(id) => <Select id={id} value={value} onChange={(e) => onChange(e.target.value)}><option value="">—</option>{list.data?.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}</Select>}
    </Field>
  );
}

function VoiceSelect({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const { t } = useTranslation();
  const list = useList<any>("voices", "/voices");
  return <Field label={t("creation.voice")} hint={t("creation.voice_hint")}>{(id) => <Select id={id} value={value} onChange={(e) => onChange(e.target.value)}><option value="">{t("creation.voice_default")}</option>{list.data?.filter((v) => v.consent_status !== "revoked").map((v) => <option key={v.id} value={v.id}>{v.name} · {v.provider_id}</option>)}</Select>}</Field>;
}

function ActorSelect({ value, onChange, label }: { value: string; onChange: (v: string) => void; label?: string }) {
  const { t } = useTranslation();
  const list = useList<any>("actors", "/actors");
  return <Field label={label ?? t("creation.actor")}>{(id) => <Select id={id} value={value} onChange={(e) => onChange(e.target.value)}><option value="">—</option>{list.data?.filter((a) => a.consent_status !== "revoked").map((a) => <option key={a.id} value={a.id}>{a.name} (v{a.version})</option>)}</Select>}</Field>;
}

function AspectSelect({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const { t } = useTranslation();
  return <Field label={t("creation.aspect")}>{(id) => <Select id={id} value={value} onChange={(e) => onChange(e.target.value)}>{Object.keys(ASPECTS).map((a) => <option key={a} value={a}>{t(`aspect.${a.replace(":", "_")}`)}</option>)}</Select>}</Field>;
}

function AdPipeline() {
  const { t } = useTranslation();
  const [params] = useSearchParams();
  const [project, setProject] = useState(params.get("projet") ?? "");
  const [brief, setBrief] = useState(emptyBrief());
  const [pick, setPick] = useState<{ brand?: string; product?: string }>({});
  const scripts = useList<any>("scripts", "/scripts", { project_id: project }, { enabled: !!project });
  const [s, setS] = useState({ script_id: params.get("script") ?? "", actor_id: "", avatar: null as string | null, voice: "", product_image: null as string | null, music: null as string | null, logo: null as string | null, broll: false, broll_prompt: "", aspect: "", subtitles: true, ai_label: true, name: "", commercial_use: false });
  const [modes, setModes] = useState({ text: "balanced", tts: "balanced", avatar: "balanced", video: "balanced" });
  const set = (k: keyof typeof s, v: any) => setS((o) => ({ ...o, [k]: v }));
  const body = {
    project_id: project, brief: cleanBrief(brief), script_id: s.script_id || undefined, actor_id: s.actor_id || undefined, avatar_image_asset_id: s.avatar ?? undefined,
    voice_ref: s.voice || undefined, product_image_asset_id: s.product_image ?? undefined, music_asset_id: s.music ?? undefined, logo_asset_id: s.logo ?? undefined,
    broll: s.broll, broll_prompt: s.broll_prompt || undefined, aspect: s.aspect || undefined, subtitles: s.subtitles, ai_label: s.ai_label, name: s.name || undefined, commercial_use: s.commercial_use,
    text: { mode: modes.text }, tts: { mode: modes.tts }, avatar: { mode: modes.avatar }, video: { mode: modes.video },
  };
  const ready = !!project && !!briefValid(brief) && (!!s.actor_id || !!s.avatar);
  return (
    <div className="grid gap-6 xl:grid-cols-3">
      <div className="space-y-6 xl:col-span-2">
        <Card title={t("creation.step_brief")}>
          <div className="mb-4 grid gap-4 sm:grid-cols-2">
            <ProjectSelect value={project} onChange={setProject} required />
            <Field label={t("creation.script")} hint={t("creation.script_hint")}>{(id) => <Select id={id} value={s.script_id} onChange={(e) => set("script_id", e.target.value)} disabled={!project}><option value="">{t("creation.script_generate")}</option>{scripts.data?.map((x) => <option key={x.id} value={x.id}>{x.title || t("scripts.untitled")} · v{x.version}</option>)}</Select>}</Field>
          </div>
          <BriefForm value={brief} onChange={setBrief} brandId={pick.brand} productId={pick.product} onPick={(b, p) => setPick({ brand: b, product: p })} />
        </Card>
        <Card title={t("creation.step_cast")}>
          <div className="grid gap-4 sm:grid-cols-2">
            <ActorSelect value={s.actor_id} onChange={(v) => set("actor_id", v)} />
            <AssetPicker label={t("creation.avatar_photo")} kind="image" value={s.avatar} onChange={(v) => set("avatar", v)} projectId={project || undefined} />
            <VoiceSelect value={s.voice} onChange={(v) => set("voice", v)} />
            <AspectSelect value={s.aspect || "9:16"} onChange={(v) => set("aspect", v)} />
            <AssetPicker label={t("creation.product_image")} kind="image" value={s.product_image} onChange={(v) => set("product_image", v)} projectId={project || undefined} />
            <AssetPicker label={t("creation.music")} kind="audio" value={s.music} onChange={(v) => set("music", v)} projectId={project || undefined} />
            <AssetPicker label={t("creation.logo")} kind="image" value={s.logo} onChange={(v) => set("logo", v)} projectId={project || undefined} />
            <Field label={t("creation.name")}>{(id) => <Input id={id} value={s.name} onChange={(e) => set("name", e.target.value)} />}</Field>
          </div>
          <div className="mt-4 space-y-3">
            <Check label={t("creation.broll")} hint={t("creation.broll_hint")} checked={s.broll} onChange={(v) => set("broll", v)} />
            {s.broll && <Field label={t("creation.broll_prompt")}>{(id) => <Input id={id} value={s.broll_prompt} onChange={(e) => set("broll_prompt", e.target.value)} />}</Field>}
            <Check label={t("creation.subtitles")} checked={s.subtitles} onChange={(v) => set("subtitles", v)} />
            <Check label={t("creation.ai_label")} hint={t("creation.ai_label_hint")} checked={s.ai_label} onChange={(v) => set("ai_label", v)} />
            <Check label={t("creation.commercial")} hint={t("creation.commercial_hint")} checked={s.commercial_use} onChange={(v) => set("commercial_use", v)} />
          </div>
        </Card>
      </div>
      <div className="space-y-6">
        <Card title={t("creation.engines")}>
          <div className="grid gap-3">
            {(["text", "tts", "avatar", "video"] as const).map((k) => (
              <Field key={k} label={t(`creation.engine.${k}`)}>{(id) => <Select id={id} value={modes[k]} onChange={(e) => setModes({ ...modes, [k]: e.target.value })}>{MODES.filter((m) => m !== "manual").map((m) => <option key={m} value={m}>{t(`mode.${m}`)}</option>)}</Select>}</Field>
            ))}
          </div>
        </Card>
        <Card title={t("creation.launch")}>
          {!ready && <p className="mb-3 text-sm text-muted">{t("creation.ad_requirements")}</p>}
          <Launcher disabled={!ready} preview={ready ? body : null} previewPath="/pipelines/estimate" label={t("creation.launch_ad")} submit={() => post("/pipelines", body)} />
        </Card>
      </div>
    </div>
  );
}

function CopyTools() {
  const { t } = useTranslation();
  const [brief, setBrief] = useState(emptyBrief());
  const [pick, setPick] = useState<{ brand?: string; product?: string }>({});
  const [project, setProject] = useState("");
  const [what, setWhat] = useState("hooks");
  const [count, setCount] = useState(5);
  const [ctype, setCtype] = useState("caption");
  const [instructions, setInstructions] = useState("");
  const [engine, setEngine] = useState({ mode: "economic", model: null as string | null });
  const kind = what === "hooks" ? "hooks_generate" : what === "script" ? "script_generate" : "content_generate";
  const body = { project_id: project || undefined, brief: cleanBrief(brief), count, content_type: what === "content" ? ctype : undefined, instructions: instructions || undefined, mode: engine.mode, model_id: engine.model };
  const path = what === "hooks" ? "/hooks/generate" : what === "script" ? "/scripts/generate" : "/content/generate";
  const ok = !!briefValid(brief) && (what !== "script" || !!project);
  return (
    <div className="grid gap-6 xl:grid-cols-3">
      <Card title={t("creation.step_brief")} className="xl:col-span-2"><BriefForm value={brief} onChange={setBrief} brandId={pick.brand} productId={pick.product} onPick={(b, p) => setPick({ brand: b, product: p })} /></Card>
      <Card title={t("creation.copy_title")}>
        <div className="space-y-4">
          <Field label={t("creation.what")}>{(id) => <Select id={id} value={what} onChange={(e) => setWhat(e.target.value)}>{["hooks", "script", "content"].map((w) => <option key={w} value={w}>{t(`creation.what_${w}`)}</option>)}</Select>}</Field>
          <ProjectSelect value={project} onChange={setProject} required={what === "script"} />
          {what === "hooks" && <Field label={t("creation.count")}>{(id) => <Input id={id} type="number" min={1} max={20} value={count} onChange={(e) => setCount(Number(e.target.value))} />}</Field>}
          {what === "content" && <Field label={t("creation.content_type")}>{(id) => <Select id={id} value={ctype} onChange={(e) => setCtype(e.target.value)}>{["caption", "description", "hashtags", "calendar", "ab_ideas", "email"].map((c) => <option key={c} value={c}>{t(`content_type.${c}`)}</option>)}</Select>}</Field>}
          <Field label={t("creation.instructions")}>{(id) => <Textarea id={id} className="min-h-16" value={instructions} onChange={(e) => setInstructions(e.target.value)} />}</Field>
          <EngineSelect kind={kind} mode={engine.mode} modelId={engine.model} onChange={(mode, model) => setEngine({ mode, model })} />
          <Launcher disabled={!ok} preview={ok ? { kind, input: { brief: cleanBrief(brief), hooks_count: count, content_type: ctype }, project_id: project || undefined, mode: engine.mode, model_id: engine.model } : null} submit={() => post(path, body)} />
        </div>
      </Card>
    </div>
  );
}

/** Formulaire générique d'un job unitaire (POST /jobs). */
function SimpleJob({ kind, children, input, valid, route, routeBody, project }: { kind: string; children: React.ReactNode; input: Record<string, unknown>; valid: boolean; route?: string; routeBody?: Record<string, unknown>; project?: string }) {
  const [engine, setEngine] = useState({ mode: "balanced", model: null as string | null });
  const req = { kind, input, mode: engine.mode, model_id: engine.model, project_id: project || undefined };
  return (
    <div className="space-y-4">
      {children}
      <EngineSelect kind={kind} mode={engine.mode} modelId={engine.model} onChange={(mode, model) => setEngine({ mode, model })} />
      <Launcher disabled={!valid} preview={valid ? req : null}
        submit={() => (route ? post(route, { ...routeBody, selection_mode: engine.mode, model_id: engine.model, project_id: project || undefined }) : post("/jobs", req))} />
    </div>
  );
}

function ImageTab() {
  const { t } = useTranslation();
  const [s, setS] = useState({ prompt: "", negative: "", aspect: "9:16", actor: "", project: "", count: 1, refs: null as string | null });
  const [w, h] = ASPECTS[s.aspect];
  return (
    <Card title={t("creation.tabs.image")}>
      <SimpleJob kind="image_generate" project={s.project} valid={!!s.prompt.trim()}
        input={{ prompt: s.prompt, negative_prompt: s.negative || undefined, width: w, height: h, aspect: s.aspect, actor_id: s.actor || undefined, reference_asset_ids: s.refs ? [s.refs] : [], extra: { count: s.count } }}>
        <Field label={t("creation.prompt")}>{(id) => <Textarea id={id} value={s.prompt} onChange={(e) => setS({ ...s, prompt: e.target.value })} />}</Field>
        <Field label={t("actors.negative_prompt")}>{(id) => <Input id={id} value={s.negative} onChange={(e) => setS({ ...s, negative: e.target.value })} />}</Field>
        <div className="grid gap-4 sm:grid-cols-3">
          <AspectSelect value={s.aspect} onChange={(v) => setS({ ...s, aspect: v })} />
          <ActorSelect value={s.actor} onChange={(v) => setS({ ...s, actor: v })} label={t("creation.actor_consistency")} />
          <Field label={t("actors.count")}>{(id) => <Input id={id} type="number" min={1} max={4} value={s.count} onChange={(e) => setS({ ...s, count: Number(e.target.value) })} />}</Field>
        </div>
        <AssetPicker label={t("creation.reference_image")} kind="image" value={s.refs} onChange={(v) => setS({ ...s, refs: v })} />
        <ProjectSelect value={s.project} onChange={(v) => setS({ ...s, project: v })} />
      </SimpleJob>
    </Card>
  );
}

function VoiceTab() {
  const { t } = useTranslation();
  const [s, setS] = useState({ text: "", voice: "", speed: 1, emotion: "", project: "", language: "fr" });
  return (
    <Card title={t("creation.tabs.voice")}>
      <SimpleJob kind="tts" project={s.project} valid={!!s.text.trim()} input={{ text: s.text, voice_ref: s.voice || undefined, speed: s.speed, emotion: s.emotion || undefined, language: s.language }}>
        <Field label={t("voices.text")} hint={t("creation.chars", { n: s.text.length })}>{(id) => <Textarea id={id} className="min-h-32" value={s.text} onChange={(e) => setS({ ...s, text: e.target.value })} />}</Field>
        <div className="grid gap-4 sm:grid-cols-3">
          <VoiceSelect value={s.voice} onChange={(v) => setS({ ...s, voice: v })} />
          <Field label={t("voices.speed", { v: s.speed.toFixed(2) })}>{(id) => <input id={id} type="range" min={0.7} max={1.3} step={0.05} value={s.speed} onChange={(e) => setS({ ...s, speed: Number(e.target.value) })} className="mt-3 w-full accent-[var(--color-accent)]" />}</Field>
          <Field label={t("creation.emotion")}>{(id) => <Select id={id} value={s.emotion} onChange={(e) => setS({ ...s, emotion: e.target.value })}><option value="">—</option>{["neutral", "enthusiastic", "calm", "serious", "friendly"].map((x) => <option key={x} value={x}>{t(`emotion.${x}`)}</option>)}</Select>}</Field>
        </div>
        <ProjectSelect value={s.project} onChange={(v) => setS({ ...s, project: v })} />
      </SimpleJob>
    </Card>
  );
}

function VideoTab() {
  const { t } = useTranslation();
  const [s, setS] = useState({ mode: "image_to_video", prompt: "", image: null as string | null, duration: 5, aspect: "9:16", project: "", actor: "" });
  const kind = s.mode;
  const valid = !!s.prompt.trim() && (s.mode === "text_to_video" || !!s.image);
  const input = { prompt: s.prompt, image_asset_id: s.image ?? undefined, duration_s: s.duration, aspect: s.aspect, actor_id: s.actor || undefined };
  return (
    <Card title={t("creation.tabs.video")}>
      <SimpleJob kind={kind} project={s.project} valid={valid} input={input} route="/video/jobs" routeBody={{ mode: s.mode, ...input }}>
        <Field label={t("creation.video_mode")}>{(id) => <Select id={id} value={s.mode} onChange={(e) => setS({ ...s, mode: e.target.value })}>{["image_to_video", "text_to_video", "product_video"].map((m) => <option key={m} value={m}>{t(`kind.${m}`)}</option>)}</Select>}</Field>
        <Field label={t("creation.prompt")} hint={t("creation.video_prompt_hint")}>{(id) => <Textarea id={id} value={s.prompt} onChange={(e) => setS({ ...s, prompt: e.target.value })} />}</Field>
        {s.mode !== "text_to_video" && <AssetPicker label={t("creation.source_image")} kind="image" value={s.image} onChange={(v) => setS({ ...s, image: v })} />}
        <div className="grid gap-4 sm:grid-cols-3">
          <Field label={t("creation.duration")}>{(id) => <Input id={id} type="number" min={2} max={20} value={s.duration} onChange={(e) => setS({ ...s, duration: Number(e.target.value) })} />}</Field>
          <AspectSelect value={s.aspect} onChange={(v) => setS({ ...s, aspect: v })} />
          <ActorSelect value={s.actor} onChange={(v) => setS({ ...s, actor: v })} label={t("creation.actor_consistency")} />
        </div>
        <ProjectSelect value={s.project} onChange={(v) => setS({ ...s, project: v })} />
      </SimpleJob>
    </Card>
  );
}

function LipsyncTab() {
  const { t } = useTranslation();
  const [s, setS] = useState({ audio: null as string | null, video: null as string | null, image: null as string | null, actor: "", project: "" });
  const kind = s.video ? "lip_sync" : "talking_avatar";
  const valid = !!s.audio && (!!s.video || !!s.image || !!s.actor);
  const input = { audio_asset_id: s.audio ?? undefined, video_asset_id: s.video ?? undefined, image_asset_id: s.image ?? undefined, actor_id: s.actor || undefined };
  return (
    <Card title={t("creation.tabs.lipsync")}>
      <SimpleJob kind={kind} project={s.project} valid={valid} input={input} route="/lipsync/jobs" routeBody={input}>
        <p className="text-sm text-muted">{t("creation.lipsync_hint")}</p>
        <AssetPicker label={t("creation.audio")} kind="audio" value={s.audio} onChange={(v) => setS({ ...s, audio: v })} />
        <AssetPicker label={t("creation.source_video")} kind="video" value={s.video} onChange={(v) => setS({ ...s, video: v })} />
        <div className="grid gap-4 sm:grid-cols-2">
          <AssetPicker label={t("creation.source_image")} kind="image" value={s.image} onChange={(v) => setS({ ...s, image: v })} />
          <ActorSelect value={s.actor} onChange={(v) => setS({ ...s, actor: v })} />
        </div>
        <ProjectSelect value={s.project} onChange={(v) => setS({ ...s, project: v })} />
      </SimpleJob>
    </Card>
  );
}

function ToolsTab() {
  const { t } = useTranslation();
  const [tool, setTool] = useState("transcribe");
  const [s, setS] = useState({ asset: null as string | null, akind: "", text: "", target: "en", prompt: "", duration: 15, scale: 2, project: "" });
  const conf: Record<string, { input: Record<string, unknown>; valid: boolean; assetKind?: string }> = {
    transcribe: { input: { [s.akind === "audio" ? "audio_asset_id" : "video_asset_id"]: s.asset ?? undefined, language: "fr" }, valid: !!s.asset },
    translate: { input: { text: s.text, target_language: s.target }, valid: !!s.text.trim() },
    upscale: { input: { image_asset_id: s.asset ?? undefined, scale: s.scale }, valid: !!s.asset, assetKind: "image" },
    remove_background: { input: { image_asset_id: s.asset ?? undefined }, valid: !!s.asset, assetKind: "image" },
    music: { input: { prompt: s.prompt, duration_s: s.duration }, valid: !!s.prompt.trim() },
    sound_effect: { input: { prompt: s.prompt, duration_s: s.duration }, valid: !!s.prompt.trim() },
  };
  const c = conf[tool];
  return (
    <Card title={t("creation.tabs.tools")}>
      <Field label={t("creation.tool")} className="mb-4">{(id) => <Select id={id} value={tool} onChange={(e) => { setTool(e.target.value); setS({ ...s, asset: null }); }}>{Object.keys(conf).map((k) => <option key={k} value={k}>{t(`kind.${k}`)}</option>)}</Select>}</Field>
      <SimpleJob key={tool} kind={tool} project={s.project} valid={c.valid} input={c.input}>
        {["transcribe", "upscale", "remove_background"].includes(tool) && <AssetPicker label={t("creation.source_media")} kind={c.assetKind} value={s.asset} onChange={(v, a) => setS({ ...s, asset: v, akind: a?.kind ?? "" })} />}
        {tool === "translate" && <><Field label={t("voices.text")}>{(id) => <Textarea id={id} value={s.text} onChange={(e) => setS({ ...s, text: e.target.value })} />}</Field><Field label={t("creation.target_language")}>{(id) => <Select id={id} value={s.target} onChange={(e) => setS({ ...s, target: e.target.value })}>{["en", "es", "de", "it", "pt", "nl", "ar"].map((l) => <option key={l} value={l}>{t(`lang.${l}`)}</option>)}</Select>}</Field></>}
        {tool === "upscale" && <Field label={t("creation.scale")}>{(id) => <Select id={id} value={s.scale} onChange={(e) => setS({ ...s, scale: Number(e.target.value) })}><option value={2}>×2</option><option value={4}>×4</option></Select>}</Field>}
        {(tool === "music" || tool === "sound_effect") && <><Field label={t("creation.prompt")}>{(id) => <Input id={id} value={s.prompt} onChange={(e) => setS({ ...s, prompt: e.target.value })} />}</Field><Field label={t("creation.duration")}>{(id) => <Input id={id} type="number" min={1} max={120} value={s.duration} onChange={(e) => setS({ ...s, duration: Number(e.target.value) })} />}</Field></>}
        <ProjectSelect value={s.project} onChange={(v) => setS({ ...s, project: v })} />
      </SimpleJob>
    </Card>
  );
}

export default function Creation() {
  const { t } = useTranslation();
  const [tab, setTab] = useState<Tab>("ad");
  return (
    <>
      <PageHeader title={t("creation.title")} subtitle={t("creation.subtitle")} />
      <Tabs value={tab} onChange={setTab} items={(["ad", "copy", "image", "voice", "video", "lipsync", "tools"] as Tab[]).map((id) => ({ id, label: t(`creation.tabs.${id}`) }))} />
      {tab === "ad" && <AdPipeline />}
      {tab === "copy" && <CopyTools />}
      {tab === "image" && <ImageTab />}
      {tab === "voice" && <VoiceTab />}
      {tab === "video" && <VideoTab />}
      {tab === "lipsync" && <LipsyncTab />}
      {tab === "tools" && <ToolsTab />}
    </>
  );
}
