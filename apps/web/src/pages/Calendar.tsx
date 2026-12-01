// Calendrier éditorial : vue mensuelle des contenus planifiés et des publications programmées.
import { ChevronLeft, ChevronRight, Plus } from "lucide-react";
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { FormModal, type FieldDef } from "../components/forms";
import { Badge, Button, Card, ErrorBox, PageHeader, Spinner, cx } from "../components/ui";
import { useAuth } from "../lib/auth";
import { PLATFORMS } from "../lib/domain";
import { useCrud, useList } from "../lib/hooks";

const STATUSES = ["idea", "in_production", "ready", "published", "canceled"];
const tone = (s: string) => ({ idea: "muted", in_production: "info", ready: "accent", published: "ok", canceled: "bad" } as Record<string, string>)[s];
const dayKey = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;

/** Jours affichés (semaines complètes, lundi en premier). */
export function monthGrid(year: number, month: number): Date[] {
  const first = new Date(year, month, 1);
  const start = new Date(first);
  start.setDate(1 - ((first.getDay() + 6) % 7));
  const days: Date[] = [];
  for (let i = 0; i < 42; i++) { const d = new Date(start); d.setDate(start.getDate() + i); days.push(d); }
  return days.slice(0, days[35].getMonth() === month ? 42 : 35);
}

export default function Calendar() {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const now = new Date();
  const [ym, setYm] = useState({ y: now.getFullYear(), m: now.getMonth() });
  const entries = useList<any>("calendar", "/calendar", { limit: 500 });
  const pubs = useList<any>("publications", "/publications", { status: "scheduled" });
  const campaigns = useList<any>("campaigns", "/campaigns");
  const brands = useList<any>("brands", "/brands");
  const crud = useCrud("calendar", "/calendar");
  const [edit, setEdit] = useState<any | null>(null);
  const days = useMemo(() => monthGrid(ym.y, ym.m), [ym]);
  const byDay = useMemo(() => {
    const m = new Map<string, any[]>();
    for (const e of entries.data ?? []) { const k = dayKey(new Date(e.planned_for)); m.set(k, [...(m.get(k) ?? []), { ...e, _type: "entry" }]); }
    for (const p of pubs.data ?? []) if (p.scheduled_at) { const k = dayKey(new Date(p.scheduled_at)); m.set(k, [...(m.get(k) ?? []), { ...p, _type: "pub" }]); }
    return m;
  }, [entries.data, pubs.data]);
  const fields: FieldDef[] = [
    { name: "title", label: t("calendar.title_field"), required: true },
    { name: "planned_for", label: t("calendar.planned_for"), type: "datetime", required: true },
    { name: "platform", label: t("brief.platform"), type: "select", options: PLATFORMS.map((p) => ({ value: p, label: t(`platform.${p}`) })) },
    { name: "status", label: t("fields.status"), type: "select", required: true, options: STATUSES.map((s) => ({ value: s, label: t(`calendar.status.${s}`) })) },
    { name: "campaign_id", label: t("calendar.campaign"), type: "select", options: campaigns.data?.map((c) => ({ value: c.id, label: c.name })) },
    { name: "brand_id", label: t("fields.brand"), type: "select", options: brands.data?.map((c) => ({ value: c.id, label: c.name })) },
    { name: "notes", label: t("calendar.notes"), type: "textarea" },
  ];
  const monthLabel = new Intl.DateTimeFormat("fr-FR", { month: "long", year: "numeric" }).format(new Date(ym.y, ym.m, 1));
  const shift = (d: number) => setYm(({ y, m }) => { const x = new Date(y, m + d, 1); return { y: x.getFullYear(), m: x.getMonth() }; });
  const weekdays = Array.from({ length: 7 }, (_, i) => new Intl.DateTimeFormat("fr-FR", { weekday: "short" }).format(new Date(2024, 0, 1 + i)));
  const today = dayKey(now);
  return (
    <>
      <PageHeader title={t("calendar.title")} subtitle={t("calendar.subtitle")} actions={canWrite && <Button variant="primary" icon={<Plus className="size-4" />} onClick={() => setEdit({ planned_for: new Date(ym.y, ym.m, Math.max(1, now.getMonth() === ym.m ? now.getDate() : 1), 10).toISOString() })}>{t("calendar.new")}</Button>} />
      {entries.error && <ErrorBox error={entries.error} />}
      <Card title={<span className="capitalize">{monthLabel}</span>} actions={<><Button size="sm" variant="ghost" icon={<ChevronLeft className="size-4" />} onClick={() => shift(-1)} aria-label={t("calendar.prev")} /><Button size="sm" variant="ghost" onClick={() => setYm({ y: now.getFullYear(), m: now.getMonth() })}>{t("calendar.today")}</Button><Button size="sm" variant="ghost" icon={<ChevronRight className="size-4" />} onClick={() => shift(1)} aria-label={t("calendar.next")} /></>}>
        {entries.isLoading ? <Spinner /> : (
          <div className="scroll-thin overflow-x-auto">
            <div className="grid min-w-[720px] grid-cols-7 gap-px overflow-hidden rounded-lg border border-line bg-line">
              {weekdays.map((w) => <div key={w} className="bg-panel-2 px-2 py-1 text-xs uppercase text-muted">{w}</div>)}
              {days.map((d) => {
                const k = dayKey(d);
                const items = byDay.get(k) ?? [];
                return (
                  <div key={k} className={cx("min-h-28 bg-panel p-1.5", d.getMonth() !== ym.m && "opacity-50")}>
                    <div className="mb-1 flex items-center justify-between">
                      <span className={cx("text-xs", k === today ? "rounded-full bg-accent px-1.5 text-accent-ink" : "text-muted")}>{d.getDate()}</span>
                      {canWrite && <button className="text-muted opacity-60 hover:opacity-100" aria-label={t("calendar.new_on", { d: d.toLocaleDateString("fr-FR") })} onClick={() => setEdit({ planned_for: new Date(d.getFullYear(), d.getMonth(), d.getDate(), 10).toISOString() })}><Plus className="size-3.5" /></button>}
                    </div>
                    <ul className="space-y-1">
                      {items.map((e) => (
                        <li key={e.id}>
                          {e._type === "entry" ? (
                            <button onClick={() => setEdit(e)} className="w-full truncate rounded bg-panel-2 px-1.5 py-1 text-left text-xs hover:bg-accent/20" title={e.title}>
                              <Badge tone={tone(e.status)}>{t(`calendar.status.${e.status}`)}</Badge> {e.title}
                            </button>
                          ) : (
                            <span className="block truncate rounded border border-info/40 px-1.5 py-1 text-xs text-info" title={e.caption}>{t("calendar.scheduled_pub", { platform: t(`platform.${e.platform}`, { defaultValue: e.platform }) })}</span>
                          )}
                        </li>
                      ))}
                    </ul>
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </Card>
      <FormModal open={!!edit} onClose={() => setEdit(null)} title={edit?.id ? t("common.edit") : t("calendar.new")} fields={fields} initial={edit?.id ? edit : undefined} defaults={{ status: "idea", ...edit }}
        submitting={crud.create.isPending || crud.update.isPending}
        onSubmit={(v) => (edit?.id ? crud.update.mutate({ id: edit.id, ...v }, { onSuccess: () => setEdit(null) }) : crud.create.mutate(v, { onSuccess: () => setEdit(null) }))} />
    </>
  );
}
