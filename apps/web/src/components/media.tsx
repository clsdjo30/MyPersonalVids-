// Médias : vignettes, lecteurs, sélection dans la bibliothèque et téléversement avec progression.
import { FileAudio, FileText, FileVideo, ImageIcon, Upload, Check as CheckIcon } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { mediaUrl, upload } from "../api/client";
import { useList } from "../lib/hooks";
import { useToast } from "../lib/toast";
import { bytes, duration } from "../lib/format";
import { Badge, Button, Empty, ErrorBox, Input, Modal, Progress, Spinner, cx } from "./ui";

export type Asset = { id: string; kind: string; name: string; mime: string; size_bytes: number; duration_ms?: number | null; width?: number | null; height?: number | null; maturity: string; source: string; retention: string; tags: string[]; created_at: string; project_id?: string | null; job_id?: string | null; expires_at?: string | null };

export function AssetThumb({ asset, className }: { asset: Pick<Asset, "id" | "kind" | "name">; className?: string }) {
  const cls = cx("aspect-square w-full rounded-lg bg-panel-2 object-cover", className);
  if (asset.kind === "image") return <img src={mediaUrl(asset.id)} alt={asset.name} loading="lazy" className={cls} />;
  if (asset.kind === "video") return <video src={mediaUrl(asset.id) + "#t=0.5"} preload="metadata" muted playsInline className={cls} aria-label={asset.name} />;
  const Icon = asset.kind === "audio" ? FileAudio : asset.kind === "subtitle" || asset.kind === "document" ? FileText : FileVideo;
  return <div className={cx(cls, "flex items-center justify-center")}><Icon className="size-8 text-muted" aria-label={asset.name} /></div>;
}

export function MediaPlayer({ asset, className }: { asset: Pick<Asset, "id" | "kind" | "name">; className?: string }) {
  const src = mediaUrl(asset.id);
  if (asset.kind === "video") return <video src={src} controls playsInline className={cx("max-h-[70vh] w-full rounded-lg bg-black", className)} />;
  if (asset.kind === "audio") return <audio src={src} controls className={cx("w-full", className)} />;
  if (asset.kind === "image") return <img src={src} alt={asset.name} className={cx("max-h-[70vh] w-full rounded-lg object-contain", className)} />;
  return <a href={src} className="text-accent underline" download>{asset.name}</a>;
}

export function MaturityBadge({ m }: { m: string }) {
  const { t } = useTranslation();
  return m === "simulated" ? <Badge tone="warn" title={t("media.simulated_hint")}>{t("maturity.simulated")}</Badge> : null;
}

export function AssetMeta({ a }: { a: Asset }) {
  return (
    <p className="text-xs text-muted">
      {[a.width && a.height ? `${a.width}×${a.height}` : null, a.duration_ms ? duration(a.duration_ms) : null, bytes(a.size_bytes)].filter(Boolean).join(" · ")}
    </p>
  );
}

/** Zone de dépôt + bouton, téléversement multiple avec progression. */
export function Uploader({ projectId, accept, onUploaded, compact, retention, tags }: { projectId?: string; accept?: string; onUploaded?: (a: Asset[]) => void; compact?: boolean; retention?: string; tags?: string }) {
  const { t } = useTranslation();
  const ref = useRef<HTMLInputElement>(null);
  const [progress, setProgress] = useState<number | null>(null);
  const [over, setOver] = useState(false);
  const qc = useQueryClient();
  const toast = useToast();
  const send = async (files: File[]) => {
    if (!files.length) return;
    setProgress(0);
    try {
      const r = await upload(files, { project_id: projectId ?? "", retention: retention ?? "", tags: tags ?? "" }, setProgress);
      qc.invalidateQueries({ queryKey: ["assets"] });
      toast.push({ tone: "ok", title: t("media.uploaded", { count: r.items.length }) });
      onUploaded?.(r.items);
    } catch (e) {
      toast.push({ tone: "bad", title: t("media.upload_failed"), body: (e as Error).message });
    } finally {
      setProgress(null);
      if (ref.current) ref.current.value = "";
    }
  };
  return (
    <div
      onDragOver={(e) => { e.preventDefault(); setOver(true); }}
      onDragLeave={() => setOver(false)}
      onDrop={(e) => { e.preventDefault(); setOver(false); void send(Array.from(e.dataTransfer.files)); }}
      className={cx("rounded-xl border border-dashed text-center transition", over ? "border-accent bg-accent/10" : "border-line", compact ? "p-3" : "p-6")}
    >
      <input ref={ref} type="file" multiple accept={accept} className="sr-only" aria-label={t("media.choose_files")} onChange={(e) => void send(Array.from(e.target.files ?? []))} />
      {progress !== null ? (
        <div className="space-y-2"><p className="text-sm">{t("media.uploading", { p: progress })}</p><Progress value={progress} /></div>
      ) : (
        <div className="flex flex-col items-center gap-2">
          {!compact && <Upload className="size-6 text-muted" aria-hidden />}
          {!compact && <p className="text-sm text-muted">{t("media.drop_here")}</p>}
          <Button size="sm" icon={<Upload className="size-4" />} onClick={() => ref.current?.click()}>{t("media.choose_files")}</Button>
        </div>
      )}
    </div>
  );
}

/** Sélecteur d'un média de la bibliothèque (avec téléversement direct). */
export function AssetPicker({ value, onChange, kind, label, projectId, allowClear = true }: { value?: string | null; onChange: (id: string | null, a?: Asset) => void; kind?: string; label: string; projectId?: string; allowClear?: boolean }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState("");
  const list = useList<Asset>("assets", "/assets", { kind, q, limit: 120 }, { enabled: open });
  const current = useList<Asset>("assets", "/assets", { limit: 200, kind }, { enabled: !!value && !open });
  const selected = current.data?.find((a) => a.id === value) ?? list.data?.find((a) => a.id === value);
  const accept = kind === "image" ? "image/*" : kind === "audio" ? "audio/*" : kind === "video" ? "video/*" : undefined;
  return (
    <div className="flex flex-col gap-1.5">
      <span className="text-xs font-medium uppercase tracking-wide text-muted">{label}</span>
      <div className="flex items-center gap-2 rounded-lg border border-line bg-bg p-2">
        {value && selected ? <div className="size-12 shrink-0"><AssetThumb asset={selected} /></div> : <ImageIcon className="size-5 text-muted" aria-hidden />}
        <span className="min-w-0 flex-1 truncate text-sm">{value ? selected?.name ?? t("media.selected") : t("media.none_selected")}</span>
        <Button size="sm" onClick={() => setOpen(true)}>{t("media.pick")}</Button>
        {value && allowClear && <Button size="sm" variant="ghost" onClick={() => onChange(null)}>{t("common.clear")}</Button>}
      </div>
      <Modal open={open} onClose={() => setOpen(false)} title={label} wide>
        <div className="mb-3 flex flex-col gap-3 sm:flex-row">
          <Input placeholder={t("common.search")} value={q} onChange={(e) => setQ(e.target.value)} aria-label={t("common.search")} />
        </div>
        <div className="mb-4"><Uploader compact accept={accept} projectId={projectId} onUploaded={(a) => { if (a[0]) { onChange(a[0].id, a[0]); setOpen(false); } }} /></div>
        {list.isLoading ? <Spinner /> : list.error ? <ErrorBox error={list.error} /> : !list.data?.length ? <Empty title={t("media.empty")} /> : (
          <ul className="grid grid-cols-3 gap-3 sm:grid-cols-5">
            {list.data.map((a) => (
              <li key={a.id}>
                <button onClick={() => { onChange(a.id, a); setOpen(false); }} className={cx("group relative w-full rounded-lg border p-1 text-left", a.id === value ? "border-accent" : "border-transparent hover:border-line")}>
                  <AssetThumb asset={a} />
                  {a.id === value && <CheckIcon className="absolute right-2 top-2 size-4 text-accent" />}
                  <p className="mt-1 truncate text-xs">{a.name}</p>
                </button>
              </li>
            ))}
          </ul>
        )}
      </Modal>
    </div>
  );
}

export function AssetGrid({ assets, onOpen, render }: { assets: Asset[]; onOpen?: (a: Asset) => void; render?: (a: Asset) => ReactNode }) {
  return (
    <ul className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-4 xl:grid-cols-6">
      {assets.map((a) => (
        <li key={a.id} className="rounded-xl border border-line bg-panel p-2">
          <button className="w-full text-left" onClick={() => onOpen?.(a)}>
            <AssetThumb asset={a} />
            <p className="mt-2 truncate text-sm" title={a.name}>{a.name}</p>
          </button>
          <div className="mt-1 flex flex-wrap items-center gap-1"><AssetMeta a={a} /><MaturityBadge m={a.maturity} /></div>
          {render?.(a)}
        </li>
      ))}
    </ul>
  );
}
