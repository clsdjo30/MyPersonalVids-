// Suivi temps réel : flux SSE /api/v1/events (reprise automatique avec Last-Event-ID par le
// navigateur). Chaque événement de job invalide les requêtes concernées et notifie la fin.
import { useQueryClient } from "@tanstack/react-query";
import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useToast } from "./toast";

type JobEvent = { id: number; job_id: string; kind: string; data: any; at: string };
const LiveCtx = createContext<{ connected: boolean }>({ connected: false });

const TERMINAL = ["succeeded", "failed", "canceled"];

export function EventsProvider({ enabled, children }: { enabled: boolean; children: ReactNode }) {
  const qc = useQueryClient();
  const toast = useToast();
  const { t } = useTranslation();
  const [connected, setConnected] = useState(false);
  useEffect(() => {
    if (!enabled || typeof EventSource === "undefined") return;
    const es = new EventSource("/api/v1/events");
    es.onopen = () => setConnected(true);
    es.onerror = () => setConnected(false);
    es.addEventListener("job", (m) => {
      let e: JobEvent;
      try { e = JSON.parse((m as MessageEvent).data); } catch { return; }
      qc.invalidateQueries({ queryKey: ["job", e.job_id] });
      qc.invalidateQueries({ queryKey: ["jobs"] });
      if (e.kind === "budget_alert") toast.push({ tone: "info", title: t("events.budget_alert") });
      if (TERMINAL.includes(e.kind)) {
        // Les sorties (médias, scripts, voix, rendus) apparaissent sans rechargement.
        for (const k of ["assets", "scripts", "voices", "renders", "finance", "actor-refs", "benchmarks", "variants", "report", "dashboard"]) qc.invalidateQueries({ queryKey: [k] });
        const tone = e.kind === "succeeded" ? "ok" : e.kind === "failed" ? "bad" : "info";
        const msg = e.data?.error?.message as string | undefined;
        toast.push({ tone, title: t(`events.${e.kind}`), body: msg, action: { label: t("events.open"), href: `/generations/${e.job_id}` } });
      }
    });
    return () => { es.close(); setConnected(false); };
  }, [enabled, qc, toast, t]);
  return <LiveCtx.Provider value={{ connected }}>{children}</LiveCtx.Provider>;
}

export const useLive = () => useContext(LiveCtx);
