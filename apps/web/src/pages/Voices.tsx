// Bibliothèque de voix : voix des fournisseurs, clonage avec consentement, écoute d'essai.
import { Mic, Plus, Trash2, Volume2 } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { post } from "../api/client";
import { ConfirmButton, FormModal, type FieldDef } from "../components/forms";
import { Launcher } from "../components/jobs";
import { AssetPicker, MediaPlayer } from "../components/media";
import { Badge, Button, Card, Check, Empty, ErrorBox, Field, Input, Modal, PageHeader, Spinner, Textarea } from "../components/ui";
import { useAuth } from "../lib/auth";
import { useCrud, useList } from "../lib/hooks";
import { ConsentBadge } from "./Characters";

function PreviewModal({ voice, onClose }: { voice: any; onClose: () => void }) {
  const { t } = useTranslation();
  const [text, setText] = useState(t("voices.sample_text"));
  const [speed, setSpeed] = useState(1);
  return (
    <Modal open onClose={onClose} title={t("voices.preview_title", { name: voice.name })} wide>
      <div className="space-y-4">
        <Field label={t("voices.text")} hint={t("voices.text_hint")}>{(id) => <Textarea id={id} maxLength={500} value={text} onChange={(e) => setText(e.target.value)} />}</Field>
        <Field label={t("voices.speed", { v: speed.toFixed(2) })}>{(id) => <input id={id} type="range" min={0.7} max={1.3} step={0.05} value={speed} onChange={(e) => setSpeed(Number(e.target.value))} className="w-full accent-[var(--color-accent)]" />}</Field>
        <Launcher disabled={!text.trim()} label={t("voices.listen")}
          preview={{ kind: "tts", input: { text, voice_ref: voice.id, speed } }}
          submit={() => post(`/voices/${voice.id}/preview`, { text, speed })} />
      </div>
    </Modal>
  );
}

function CloneModal({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation();
  const [s, setS] = useState({ name: "", sample: null as string | null, consent: null as string | null, confirmed: false, language: "fr" });
  const ok = s.name.trim() && s.sample && s.consent && s.confirmed;
  return (
    <Modal open onClose={onClose} title={t("voices.clone")} wide>
      <div className="space-y-4">
        <p className="rounded-lg border border-warn/40 bg-warn/10 p-3 text-sm text-warn">{t("voices.clone_warning")}</p>
        <Field label={t("fields.name")}>{(id) => <Input id={id} value={s.name} onChange={(e) => setS({ ...s, name: e.target.value })} />}</Field>
        <AssetPicker label={t("voices.sample")} kind="audio" value={s.sample} onChange={(v) => setS({ ...s, sample: v })} />
        <AssetPicker label={t("consent.proof")} value={s.consent} onChange={(v) => setS({ ...s, consent: v })} />
        <Check label={t("voices.consent_confirm")} checked={s.confirmed} onChange={(v) => setS({ ...s, confirmed: v })} />
        <Launcher disabled={!ok}
          preview={ok ? { kind: "voice_clone", input: { audio_asset_id: s.sample, consent_asset_id: s.consent, voice_name: s.name, language: s.language } } : null}
          submit={() => post("/voices/clone", { name: s.name, sample_asset_id: s.sample, consent_asset_id: s.consent, consent_confirmed: s.confirmed, language: s.language })} />
      </div>
    </Modal>
  );
}

export default function Voices() {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const [q, setQ] = useState("");
  const list = useList<any>("voices", "/voices", { q });
  const providers = useList<any>("providers", "/providers");
  const crud = useCrud("voices", "/voices");
  const [edit, setEdit] = useState<any | null>(null);
  const [preview, setPreview] = useState<any | null>(null);
  const [clone, setClone] = useState(false);
  const fields: FieldDef[] = [
    { name: "name", label: t("fields.name"), required: true },
    { name: "provider_id", label: t("voices.provider"), type: "select", required: true, options: providers.data?.map((p) => ({ value: p.id, label: p.name })) },
    { name: "provider_voice_id", label: t("voices.provider_voice_id"), required: true, hint: t("voices.provider_voice_hint") },
    { name: "language", label: t("fields.language") },
    { name: "gender", label: t("voices.gender") },
    { name: "description", label: t("fields.description"), type: "textarea" },
    { name: "consent_status", label: t("consent.status"), type: "select", options: ["not_required", "pending", "granted", "revoked"].map((k) => ({ value: k, label: t(`consent.${k}`) })) },
  ];
  return (
    <>
      <PageHeader title={t("voices.title")} subtitle={t("voices.subtitle")} actions={canWrite && <>
        <Button icon={<Mic className="size-4" />} onClick={() => setClone(true)}>{t("voices.clone")}</Button>
        <Button variant="primary" icon={<Plus className="size-4" />} onClick={() => setEdit({})}>{t("voices.add")}</Button>
      </>} />
      <Input className="mb-4 max-w-xs" placeholder={t("common.search")} aria-label={t("common.search")} value={q} onChange={(e) => setQ(e.target.value)} />
      {list.isLoading ? <Spinner /> : list.error ? <ErrorBox error={list.error} /> : !list.data?.length ? <Empty title={t("voices.empty")} hint={t("voices.empty_hint")} /> : (
        <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
          {list.data.map((v) => (
            <li key={v.id}>
              <Card>
                <div className="flex items-start gap-3">
                  <Volume2 className="mt-1 size-5 text-accent" aria-hidden />
                  <div className="min-w-0 flex-1">
                    <p className="font-medium">{v.name}</p>
                    <p className="text-xs text-muted">{providers.data?.find((p) => p.id === v.provider_id)?.name ?? v.provider_id} · {v.language}{v.gender ? ` · ${v.gender}` : ""}</p>
                    <div className="mt-2 flex flex-wrap gap-1">{v.is_cloned && <Badge tone="accent">{t("voices.cloned")}</Badge>}{v.consent_status !== "not_required" && <ConsentBadge s={v.consent_status} />}</div>
                  </div>
                </div>
                {v.sample_asset_id && <div className="mt-3"><MediaPlayer asset={{ id: v.sample_asset_id, kind: "audio", name: v.name }} /></div>}
                <div className="mt-3 flex flex-wrap gap-2">
                  {canWrite && v.consent_status !== "revoked" && <Button size="sm" onClick={() => setPreview(v)}>{t("voices.try")}</Button>}
                  {canWrite && <Button size="sm" variant="ghost" onClick={() => setEdit(v)}>{t("common.edit")}</Button>}
                  {canWrite && <ConfirmButton label={t("common.delete")} icon={<Trash2 className="size-4" />} confirm={t("common.confirm_delete", { name: v.name })} onConfirm={() => crud.remove.mutate(v.id)} />}
                </div>
              </Card>
            </li>
          ))}
        </ul>
      )}
      <FormModal open={!!edit} onClose={() => setEdit(null)} title={edit?.id ? t("common.edit") : t("voices.add")} fields={edit?.id ? fields.filter((f) => f.name !== "provider_id") : fields} initial={edit?.id ? edit : undefined}
        submitting={crud.create.isPending || crud.update.isPending}
        onSubmit={(v) => (edit?.id ? crud.update.mutate({ id: edit.id, ...v }, { onSuccess: () => setEdit(null) }) : crud.create.mutate({ language: "fr", ...v }, { onSuccess: () => setEdit(null) }))} />
      {preview && <PreviewModal voice={preview} onClose={() => setPreview(null)} />}
      {clone && <CloneModal onClose={() => setClone(false)} />}
    </>
  );
}
