// Tableau de bord général : dépenses du mois, générations en cours, dernières sorties.
import { useQuery } from "@tanstack/react-query";
import { Clapperboard, FolderPlus, Megaphone, Sparkles } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { get } from "../api/client";
import { JobRow, type Job } from "../components/jobs";
import { AssetGrid, type Asset } from "../components/media";
import { Card, Empty, ErrorBox, PageHeader, Progress, Spinner, Stat } from "../components/ui";
import { money, pct } from "../lib/format";
import { useList } from "../lib/hooks";

export default function Dashboard() {
  const { t } = useTranslation();
  const fin = useQuery({ queryKey: ["finance", "dashboard"], queryFn: () => get<any>("/finance/dashboard") });
  const jobs = useList<Job>("jobs", "/jobs", { limit: 12 }, { refetchInterval: 15_000 });
  const assets = useList<Asset>("assets", "/assets", { limit: 12 });
  const projects = useList<any>("projects", "/projects", { limit: 6, status: "active" });
  const d = fin.data?.dashboard;
  return (
    <>
      <PageHeader title={t("dashboard.title")} subtitle={t("dashboard.subtitle")} actions={
        <>
          <Link to="/creation" className="inline-flex items-center gap-2 rounded-lg bg-accent px-4 py-2 text-sm font-medium text-accent-ink"><Sparkles className="size-4" />{t("dashboard.new_ad")}</Link>
          <Link to="/projets?nouveau=1" className="inline-flex items-center gap-2 rounded-lg border border-line bg-panel-2 px-4 py-2 text-sm"><FolderPlus className="size-4" />{t("projects.new")}</Link>
        </>
      } />
      {fin.error && <ErrorBox error={fin.error} onRetry={() => fin.refetch()} />}
      {d && (
        <div className="mb-6 grid grid-cols-2 gap-3 lg:grid-cols-4">
          <Stat label={t("finance.actual")} value={money(d.month_actual, d.currency)} hint={t("finance.actual_hint")} />
          <Stat label={t("finance.pending")} value={money(d.month_pending, d.currency)} hint={t("finance.pending_hint")} />
          <Stat label={t("finance.reserved")} value={money(d.month_reserved, d.currency)} hint={t("finance.reserved_hint")} />
          <Stat label={t("finance.budget")} value={d.monthly_limit != null ? money(d.monthly_limit, d.currency) : t("finance.no_budget")} tone={d.alert ? "warn" : undefined}
            hint={d.usage_ratio != null ? <span className="block space-y-1"><span>{t("finance.used", { p: pct(d.usage_ratio) })}</span><Progress value={d.usage_ratio * 100} /></span> : undefined} />
        </div>
      )}
      {(fin.data?.awaiting_confirmation ?? 0) > 0 && (
        <Link to="/generations?statut=awaiting_confirmation" className="mb-6 block rounded-xl border border-warn/40 bg-warn/10 p-4 text-sm text-warn">{t("dashboard.awaiting", { count: fin.data.awaiting_confirmation })}</Link>
      )}
      <div className="grid gap-6 lg:grid-cols-3">
        <Card title={t("dashboard.recent_jobs")} className="lg:col-span-2" actions={<Link to="/generations" className="text-sm text-accent">{t("common.see_all")}</Link>}>
          {jobs.isLoading ? <Spinner /> : jobs.error ? <ErrorBox error={jobs.error} /> : !jobs.data?.length ? <Empty title={t("jobs.empty")} hint={t("dashboard.jobs_hint")} /> : <div className="divide-y divide-line/60">{jobs.data.map((j) => <JobRow key={j.id} j={j} />)}</div>}
        </Card>
        <Card title={t("dashboard.projects")} actions={<Link to="/projets" className="text-sm text-accent">{t("common.see_all")}</Link>}>
          {projects.isLoading ? <Spinner /> : !projects.data?.length ? <Empty title={t("projects.empty")} /> : (
            <ul className="space-y-1">{projects.data.map((p) => <li key={p.id}><Link to={`/projets/${p.id}`} className="block rounded-lg px-2 py-2 text-sm hover:bg-panel-2">{p.name}</Link></li>)}</ul>
          )}
          <div className="mt-4 grid grid-cols-2 gap-2 text-sm">
            <Link to="/montage" className="flex items-center gap-2 rounded-lg border border-line p-2 hover:bg-panel-2"><Clapperboard className="size-4" />{t("nav.editing")}</Link>
            <Link to="/campagnes" className="flex items-center gap-2 rounded-lg border border-line p-2 hover:bg-panel-2"><Megaphone className="size-4" />{t("nav.campaigns")}</Link>
          </div>
        </Card>
      </div>
      <Card title={t("dashboard.recent_media")} className="mt-6" actions={<Link to="/medias" className="text-sm text-accent">{t("common.see_all")}</Link>}>
        {assets.isLoading ? <Spinner /> : !assets.data?.length ? <Empty title={t("media.empty")} /> : <AssetGrid assets={assets.data} onOpen={(a) => (window.location.href = `/medias?id=${a.id}`)} />}
      </Card>
    </>
  );
}
