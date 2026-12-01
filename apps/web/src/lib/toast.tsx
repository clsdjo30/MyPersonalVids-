// Notifications éphémères (succès, erreurs, fin de génération), annoncées aux lecteurs d'écran.
import { CheckCircle2, Info, XCircle, X } from "lucide-react";
import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from "react";
import { cx } from "../components/ui";

type Tone = "ok" | "bad" | "info";
type Toast = { id: number; tone: Tone; title: string; body?: string; action?: { label: string; href: string } };
type Ctx = { push: (t: Omit<Toast, "id">) => void };
const ToastCtx = createContext<Ctx>({ push: () => {} });

let seq = 0;
export function ToastProvider({ children }: { children: ReactNode }) {
  const [items, setItems] = useState<Toast[]>([]);
  const close = useCallback((id: number) => setItems((l) => l.filter((x) => x.id !== id)), []);
  const push = useCallback((t: Omit<Toast, "id">) => {
    const id = ++seq;
    setItems((l) => [...l.slice(-4), { ...t, id }]);
    window.setTimeout(() => close(id), t.tone === "bad" ? 9000 : 5000);
  }, [close]);
  const value = useMemo(() => ({ push }), [push]);
  return (
    <ToastCtx.Provider value={value}>
      {children}
      <div aria-live="polite" className="pointer-events-none fixed bottom-4 right-4 z-[60] flex w-[min(92vw,380px)] flex-col gap-2">
        {items.map((t) => {
          const Icon = t.tone === "ok" ? CheckCircle2 : t.tone === "bad" ? XCircle : Info;
          return (
            <div key={t.id} role={t.tone === "bad" ? "alert" : "status"} className="pointer-events-auto flex items-start gap-3 rounded-xl border border-line bg-panel-2 p-3 shadow-xl">
              <Icon className={cx("mt-0.5 size-4 shrink-0", t.tone === "ok" && "text-ok", t.tone === "bad" && "text-bad", t.tone === "info" && "text-info")} aria-hidden />
              <div className="min-w-0 flex-1 text-sm">
                <p className="font-medium">{t.title}</p>
                {t.body && <p className="mt-0.5 break-words text-muted">{t.body}</p>}
                {t.action && <a href={t.action.href} className="mt-1 inline-block text-accent hover:underline">{t.action.label}</a>}
              </div>
              <button onClick={() => close(t.id)} className="text-muted hover:text-ink" aria-label="×"><X className="size-4" /></button>
            </div>
          );
        })}
      </div>
    </ToastCtx.Provider>
  );
}

export const useToast = () => useContext(ToastCtx);
