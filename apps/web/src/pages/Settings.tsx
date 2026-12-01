// Paramètres et intégrations : préférences par défaut, état des fournisseurs (clés côté
// serveur uniquement), endpoints RunPod (workers min 0), compte et portabilité des données.
import { useQuery } from "@tanstack/react-query";
import { Activity, Download, Plus } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { get, post, put } from "../api/client";
import { Badge, Button, Card, Check, ErrorBox, Field, Input, Modal, PageHeader, Select, Spinner, Table, Tabs } from "../components/ui";
import { useAuth } from "../lib/auth";
import { MODES, PLATFORMS, maturityTone } from "../lib/domain";
import { useAction, useList } from "../lib/hooks";
import { useToast } from "../lib/toast";

function Preferences() {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const q = useQuery({ queryKey: ["settings"], queryFn: () => get<{ values: Record<string, any> }>("/settings") });
  const [s, setS] = useState({ default_selection_mode: "balanced", default_language: "fr", default_platform: "tiktok", commercial_use: false });
  useEffect(() => { if (q.data) setS((o) => ({ ...o, ...q.data.values })); }, [q.data]);
  const save = useAction(async () => { for (const [k, v] of Object.entries(s)) await put(`/settings/${k}`, v); }, { success: "common.saved", invalidate: ["settings"] });
  if (q.isLoading) return <Spinner />;
  return (
    <Card title={t("settings.preferences")}>
      <div className="grid gap-4 sm:grid-cols-3">
        <Field label={t("settings.default_mode")}>{(id) => <Select id={id} value={s.default_selection_mode} onChange={(e) => setS({ ...s, default_selection_mode: e.target.value })}>{MODES.map((m) => <option key={m} value={m}>{t(`mode.${m}`)}</option>)}</Select>}</Field>
        <Field label={t("settings.default_language")}>{(id) => <Select id={id} value={s.default_language} onChange={(e) => setS({ ...s, default_language: e.target.value })}>{["fr", "en", "es", "de", "it"].map((l) => <option key={l} value={l}>{t(`lang.${l}`)}</option>)}</Select>}</Field>
        <Field label={t("settings.default_platform")}>{(id) => <Select id={id} value={s.default_platform} onChange={(e) => setS({ ...s, default_platform: e.target.value })}>{PLATFORMS.map((p) => <option key={p} value={p}>{t(`platform.${p}`)}</option>)}</Select>}</Field>
      </div>
      <div className="mt-4"><Check label={t("creation.commercial")} hint={t("creation.commercial_hint")} checked={!!s.commercial_use} onChange={(v) => setS({ ...s, commercial_use: v })} /></div>
      {canWrite && <Button className="mt-4" variant="primary" loading={save.isPending} onClick={() => save.mutate(undefined)}>{t("common.save")}</Button>}
    </Card>
  );
}

function Integrations() {
  const { t } = useTranslation();
  const list = useList<any>("providers", "/providers");
  if (list.isLoading) return <Spinner />;
  if (list.error) return <ErrorBox error={list.error} />;
  return (
    <Card title={t("settings.integrations")}>
      <p className="mb-4 text-sm text-muted">{t("settings.keys_hint")}</p>
      <Table head={[t("models.provider"), t("settings.maturity"), t("settings.env_var"), t("settings.key"), t("fields.status")]}>
        {list.data!.map((p) => (
          <tr key={p.id}>
            <td>{p.name}</td><td><Badge tone={maturityTone(p.maturity)}>{t(`maturity.${p.maturity}`)}</Badge></td>
            <td><code className="text-xs">{p.secret_env ?? "—"}</code></td>
            <td>{p.secret_env ? (p.key_present ? <Badge tone="ok">{t("models.key_present")}</Badge> : <Badge tone="warn">{t("settings.missing")}</Badge>) : "—"}</td>
            <td>{p.enabled ? <Badge tone="ok">{t("models.enabled")}</Badge> : <Badge>{t("models.disabled")}</Badge>}</td>
          </tr>
        ))}
      </Table>
      <p className="mt-4 text-xs text-muted">{t("settings.social_hint")}</p>
    </Card>
  );
}

function Runpod() {
  const { t } = useTranslation();
  const toast = useToast();
  const q = useQuery({ queryKey: ["runpod"], queryFn: () => get<any>("/runpod/endpoints"), retry: false });
  const health = useAction((id: string) => get<any>(`/runpod/endpoints/${id}/health`), { onSuccess: (r) => toast.push({ tone: "info", title: t("settings.runpod_health"), body: JSON.stringify(r.workers ?? r) }) });
  const [open, setOpen] = useState(false);
  const [f, setF] = useState({ name: "", template_id: "", gpu: "AMPERE_16", workers_max: 1, idle_timeout: 5, execution_timeout_ms: 600000, flashboot: true, confirm: false });
  const create = useAction(() => post("/runpod/endpoints", { name: f.name, template_id: f.template_id, gpu_type_ids: f.gpu.split(",").map((s) => s.trim()).filter(Boolean), workers_min: 0, workers_max: f.workers_max, idle_timeout: f.idle_timeout, execution_timeout_ms: f.execution_timeout_ms, flashboot: f.flashboot, confirm: f.confirm }), { success: "settings.runpod_created", invalidate: ["runpod"], onSuccess: () => setOpen(false) });
  const items: any[] = Array.isArray(q.data) ? q.data : q.data?.items ?? q.data?.endpoints ?? [];
  return (
    <Card title={t("settings.runpod")} actions={<Button size="sm" icon={<Plus className="size-4" />} onClick={() => setOpen(true)}>{t("settings.runpod_new")}</Button>}>
      <p className="mb-4 text-sm text-muted">{t("settings.runpod_hint")}</p>
      {q.isLoading ? <Spinner /> : q.error ? <ErrorBox error={q.error} /> : !items.length ? <p className="text-sm text-muted">{t("settings.runpod_empty")}</p> : (
        <Table head={["ID", t("fields.name"), t("settings.workers"), ""]}>
          {items.map((e) => <tr key={e.id}><td><code className="text-xs">{e.id}</code></td><td>{e.name}</td><td>{e.workersMin ?? e.workers_min ?? 0} – {e.workersMax ?? e.workers_max ?? "?"}</td><td><Button size="sm" variant="ghost" icon={<Activity className="size-4" />} onClick={() => health.mutate(e.id)}>{t("models.health")}</Button></td></tr>)}
        </Table>
      )}
      <Modal open={open} onClose={() => setOpen(false)} title={t("settings.runpod_new")} footer={<Button variant="primary" disabled={!f.confirm || !f.name || !f.template_id} loading={create.isPending} onClick={() => create.mutate(undefined)}>{t("common.create")}</Button>}>
        <div className="space-y-3">
          <p className="rounded-lg border border-warn/40 bg-warn/10 p-3 text-sm text-warn">{t("settings.runpod_warning")}</p>
          <Field label={t("fields.name")}>{(id) => <Input id={id} value={f.name} onChange={(e) => setF({ ...f, name: e.target.value })} />}</Field>
          <Field label={t("settings.template_id")}>{(id) => <Input id={id} value={f.template_id} onChange={(e) => setF({ ...f, template_id: e.target.value })} />}</Field>
          <Field label={t("settings.gpu_types")}>{(id) => <Input id={id} value={f.gpu} onChange={(e) => setF({ ...f, gpu: e.target.value })} />}</Field>
          <div className="grid grid-cols-2 gap-3">
            <Field label={t("settings.workers_max")}>{(id) => <Input id={id} type="number" min={1} max={5} value={f.workers_max} onChange={(e) => setF({ ...f, workers_max: Number(e.target.value) })} />}</Field>
            <Field label={t("settings.idle_timeout")}>{(id) => <Input id={id} type="number" min={1} value={f.idle_timeout} onChange={(e) => setF({ ...f, idle_timeout: Number(e.target.value) })} />}</Field>
          </div>
          <p className="text-xs text-muted">{t("settings.workers_min_zero")}</p>
          <Check label={t("settings.flashboot")} checked={f.flashboot} onChange={(v) => setF({ ...f, flashboot: v })} />
          <Check label={t("settings.runpod_confirm")} checked={f.confirm} onChange={(v) => setF({ ...f, confirm: v })} />
        </div>
      </Modal>
    </Card>
  );
}

function Account() {
  const { t } = useTranslation();
  const { me, isAdmin, logout } = useAuth();
  const u = me?.user;
  return (
    <Card title={t("settings.account")}>
      <dl className="grid gap-2 text-sm sm:grid-cols-2">
        <dt className="text-muted">{t("settings.name")}</dt><dd>{u?.display_name ?? "—"}</dd>
        <dt className="text-muted">{t("settings.email")}</dt><dd>{u?.email ?? "—"}</dd>
        <dt className="text-muted">{t("settings.roles")}</dt><dd>{u?.roles.map((r) => t(`role.${r}`)).join(", ")}</dd>
        <dt className="text-muted">{t("settings.auth_via")}</dt><dd>{t(`via.${u?.via}`, { defaultValue: u?.via })}</dd>
        <dt className="text-muted">{t("settings.env")}</dt><dd>{me?.env}</dd>
      </dl>
      <p className="mt-4 text-xs text-muted">{t("settings.mfa_hint")}</p>
      <div className="mt-4 flex flex-wrap gap-2">
        {isAdmin && <a href="/api/v1/export" className="inline-flex items-center gap-2 rounded-lg border border-line bg-panel-2 px-4 py-2 text-sm"><Download className="size-4" />{t("settings.export")}</a>}
        <Button variant="ghost" onClick={() => void logout()}>{t("auth.logout")}</Button>
      </div>
    </Card>
  );
}

export default function Settings() {
  const { t } = useTranslation();
  const { isAdmin } = useAuth();
  const [tab, setTab] = useState<"prefs" | "integrations" | "runpod" | "account">("prefs");
  const items = [{ id: "prefs" as const, label: t("settings.preferences") }, { id: "integrations" as const, label: t("settings.integrations") }, ...(isAdmin ? [{ id: "runpod" as const, label: t("settings.runpod") }] : []), { id: "account" as const, label: t("settings.account") }];
  return (
    <>
      <PageHeader title={t("settings.title")} subtitle={t("settings.subtitle")} />
      <Tabs value={tab} onChange={setTab} items={items} />
      {tab === "prefs" && <Preferences />}
      {tab === "integrations" && <Integrations />}
      {tab === "runpod" && isAdmin && <Runpod />}
      {tab === "account" && <Account />}
    </>
  );
}
