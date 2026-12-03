// Structure de l'application : navigation latérale (tiroir sur mobile), barre supérieure.
import { Activity, Boxes, CalendarDays, Clapperboard, Cpu, FolderKanban, Gauge, Image, LogOut, Menu, Megaphone, Mic, Scale, Settings, Shield, Sparkles, Users, Wallet, X } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { NavLink, Outlet, useLocation } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { get } from "../api/client";
import { useAuth } from "../lib/auth";
import { useLive } from "../lib/events";
import { Badge, cx } from "./ui";

export const NAV = [
  { to: "/", key: "dashboard", icon: Gauge },
  { to: "/projets", key: "projects", icon: FolderKanban },
  { to: "/personnages", key: "characters", icon: Users },
  { to: "/voix", key: "voices", icon: Mic },
  { to: "/creation", key: "creation", icon: Sparkles },
  { to: "/montage", key: "editing", icon: Clapperboard },
  { to: "/medias", key: "media", icon: Image },
  { to: "/campagnes", key: "campaigns", icon: Megaphone },
  { to: "/calendrier", key: "calendar", icon: CalendarDays },
  { to: "/generations", key: "generations", icon: Activity },
  { to: "/modeles", key: "models", icon: Cpu },
  { to: "/comparateur", key: "comparator", icon: Scale },
  { to: "/finances", key: "finance", icon: Wallet },
  { to: "/parametres", key: "settings", icon: Settings },
  { to: "/administration", key: "admin", icon: Shield, admin: true },
] as const;

function Nav({ onNavigate }: { onNavigate?: () => void }) {
  const { t } = useTranslation();
  const { isAdmin } = useAuth();
  const active = useQuery({ queryKey: ["jobs", "active-count"], queryFn: () => get<{ items: unknown[] }>("/jobs?status=running&limit=200"), refetchInterval: 30_000 });
  const awaiting = useQuery({ queryKey: ["jobs", "awaiting-count"], queryFn: () => get<{ items: unknown[] }>("/jobs?status=awaiting_confirmation&limit=200"), refetchInterval: 30_000 });
  return (
    <nav aria-label={t("nav.main")} className="flex flex-col gap-0.5 p-3">
      {NAV.filter((n) => !("admin" in n) || isAdmin).map((n) => (
        <NavLink key={n.to} to={n.to} end={n.to === "/"} onClick={onNavigate}
          className={({ isActive }) => cx("flex items-center gap-3 rounded-lg px-3 py-2 text-sm transition", isActive ? "bg-accent/15 text-ink" : "text-muted hover:bg-panel-2 hover:text-ink")}>
          <n.icon className="size-4 shrink-0" aria-hidden />
          <span className="flex-1">{t(`nav.${n.key}`)}</span>
          {n.key === "generations" && (active.data?.items.length ?? 0) > 0 && <Badge tone="info">{active.data!.items.length}</Badge>}
          {n.key === "generations" && (awaiting.data?.items.length ?? 0) > 0 && <Badge tone="warn" title={t("status.awaiting_confirmation")}>{awaiting.data!.items.length}</Badge>}
        </NavLink>
      ))}
    </nav>
  );
}

export default function Layout() {
  const { t } = useTranslation();
  const { me, logout } = useAuth();
  const { connected } = useLive();
  const [open, setOpen] = useState(false);
  const loc = useLocation();
  useEffect(() => setOpen(false), [loc.pathname]);
  const brand = (
    <div className="flex items-center gap-2 px-5 py-4">
      <Boxes className="size-5 text-accent" aria-hidden />
      <span className="font-semibold">{t("app.name")}</span>
      {me?.env && me.env !== "semi-prod" && <Badge tone="warn">{me.env}</Badge>}
    </div>
  );
  return (
    <div className="flex h-full">
      <a href="#contenu" className="sr-only focus:not-sr-only focus:absolute focus:left-2 focus:top-2 focus:z-50 focus:rounded focus:bg-accent focus:px-3 focus:py-2">{t("nav.skip")}</a>
      <aside className="scroll-thin hidden w-60 shrink-0 overflow-y-auto border-r border-line bg-panel lg:block">{brand}<Nav /></aside>
      {open && (
        <div className="fixed inset-0 z-40 lg:hidden" role="dialog" aria-modal="true" aria-label={t("nav.main")}>
          <div className="absolute inset-0 bg-black/60" onClick={() => setOpen(false)} />
          <aside className="scroll-thin absolute inset-y-0 left-0 w-72 overflow-y-auto bg-panel">
            <div className="flex items-center justify-between pr-3">{brand}<button className="p-2 text-muted" onClick={() => setOpen(false)} aria-label={t("common.close")}><X className="size-5" /></button></div>
            <Nav onNavigate={() => setOpen(false)} />
          </aside>
        </div>
      )}
      <div className="flex min-w-0 flex-1 flex-col">
        <header className="flex items-center gap-3 border-b border-line bg-panel/80 px-4 py-2 backdrop-blur">
          <button className="rounded p-2 text-muted hover:text-ink lg:hidden" onClick={() => setOpen(true)} aria-label={t("nav.open_menu")}><Menu className="size-5" /></button>
          <div className="flex-1" />
          <span className="flex items-center gap-1.5 text-xs text-muted" title={connected ? t("live.on") : t("live.off")}>
            <span className={cx("size-2 rounded-full", connected ? "bg-ok" : "bg-muted")} aria-hidden />
            <span className="hidden sm:inline">{connected ? t("live.on") : t("live.off")}</span>
          </span>
          <span className="hidden text-sm sm:inline">{me?.user?.display_name ?? me?.user?.email}</span>
          <Badge tone="accent">{me?.user?.roles.map((r) => t(`role.${r}`)).join(", ")}</Badge>
          <button onClick={() => void logout()} className="rounded p-2 text-muted hover:text-ink" aria-label={t("auth.logout")} title={t("auth.logout")}><LogOut className="size-4" /></button>
        </header>
        <main id="contenu" className="scroll-thin flex-1 overflow-y-auto px-4 py-6 sm:px-6 lg:px-8"><div className="mx-auto max-w-7xl"><Outlet /></div></main>
      </div>
    </div>
  );
}
