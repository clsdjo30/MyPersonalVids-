// Gestion des projets, marques et produits.
import { Plus, Pencil, Trash2 } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useSearchParams } from "react-router";
import { FormModal, ConfirmButton, type FieldDef } from "../components/forms";
import { Badge, Button, Card, Empty, ErrorBox, Input, PageHeader, Spinner, Table, Tabs } from "../components/ui";
import { useAuth } from "../lib/auth";
import { date, money } from "../lib/format";
import { useCrud, useList } from "../lib/hooks";

export function useProjectFields(): FieldDef[] {
  const { t } = useTranslation();
  const brands = useList<any>("brands", "/brands");
  return [
    { name: "name", label: t("fields.name"), required: true },
    { name: "brand_id", label: t("fields.brand"), type: "select", options: brands.data?.map((b) => ({ value: b.id, label: b.name })) },
    { name: "description", label: t("fields.description"), type: "textarea" },
    { name: "budget_limit_micros", label: t("fields.budget_limit"), type: "money", hint: t("projects.budget_hint") },
    { name: "status", label: t("fields.status"), type: "select", required: true, options: ["active", "archived"].map((s) => ({ value: s, label: t(`projects.status.${s}`) })) },
  ];
}

function ProjectsTab() {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const [params, setParams] = useSearchParams();
  const [q, setQ] = useState("");
  const [status, setStatus] = useState("active");
  const list = useList<any>("projects", "/projects", { q, status });
  const brands = useList<any>("brands", "/brands");
  const crud = useCrud("projects", "/projects");
  const fields = useProjectFields();
  const creating = params.get("nouveau") === "1";
  return (
    <>
      <div className="mb-4 flex flex-wrap gap-2">
        <Input className="max-w-xs" placeholder={t("common.search")} aria-label={t("common.search")} value={q} onChange={(e) => setQ(e.target.value)} />
        <Tabs value={status} onChange={setStatus} items={[{ id: "active", label: t("projects.status.active") }, { id: "archived", label: t("projects.status.archived") }]} />
        <div className="flex-1" />
        {canWrite && <Button variant="primary" icon={<Plus className="size-4" />} onClick={() => setParams({ nouveau: "1" })}>{t("projects.new")}</Button>}
      </div>
      {list.isLoading ? <Spinner /> : list.error ? <ErrorBox error={list.error} onRetry={() => list.refetch()} /> : !list.data?.length ? <Empty title={t("projects.empty")} hint={t("projects.empty_hint")} /> : (
        <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
          {list.data.map((p) => (
            <li key={p.id}>
              <Link to={`/projets/${p.id}`} className="block h-full rounded-xl border border-line bg-panel p-4 hover:border-accent/60">
                <p className="font-medium">{p.name}</p>
                <p className="mt-1 line-clamp-2 text-sm text-muted">{p.description || "—"}</p>
                <div className="mt-3 flex flex-wrap gap-2 text-xs text-muted">
                  {p.brand_id && <Badge>{brands.data?.find((b) => b.id === p.brand_id)?.name ?? t("fields.brand")}</Badge>}
                  {p.budget_limit_micros != null && <Badge tone="info">{t("projects.budget", { v: money(p.budget_limit_micros) })}</Badge>}
                  <span>{t("common.updated", { d: date(p.updated_at) })}</span>
                </div>
              </Link>
            </li>
          ))}
        </ul>
      )}
      <FormModal open={creating} onClose={() => setParams({})} title={t("projects.new")} fields={fields} defaults={{ status: "active" }} submitting={crud.create.isPending}
        onSubmit={(v) => crud.create.mutate({ status: "active", ...v }, { onSuccess: () => setParams({}) })} />
    </>
  );
}

function SimpleResource({ resKey, path, fields, columns }: { resKey: string; path: string; fields: FieldDef[]; columns: { key: string; label: string; render?: (r: any) => React.ReactNode }[] }) {
  const { t } = useTranslation();
  const { canWrite } = useAuth();
  const list = useList<any>(resKey, path);
  const crud = useCrud(resKey, path);
  const [edit, setEdit] = useState<any | null>(null);
  return (
    <>
      <div className="mb-4 flex justify-end">{canWrite && <Button variant="primary" icon={<Plus className="size-4" />} onClick={() => setEdit({})}>{t("common.add")}</Button>}</div>
      {list.isLoading ? <Spinner /> : list.error ? <ErrorBox error={list.error} /> : !list.data?.length ? <Empty title={t("common.nothing")} /> : (
        <Table head={[...columns.map((c) => c.label), ""]}>
          {list.data.map((r) => (
            <tr key={r.id}>
              {columns.map((c) => <td key={c.key}>{c.render ? c.render(r) : String(r[c.key] ?? "—")}</td>)}
              <td className="text-right whitespace-nowrap">
                {canWrite && <Button size="sm" variant="ghost" icon={<Pencil className="size-4" />} onClick={() => setEdit(r)} aria-label={t("common.edit")} />}
                {canWrite && <ConfirmButton label={t("common.delete")} icon={<Trash2 className="size-4" />} confirm={t("common.confirm_delete", { name: r.name })} onConfirm={() => crud.remove.mutate(r.id)} />}
              </td>
            </tr>
          ))}
        </Table>
      )}
      <FormModal open={!!edit} onClose={() => setEdit(null)} title={edit?.id ? t("common.edit") : t("common.add")} fields={fields} initial={edit?.id ? edit : undefined}
        submitting={crud.create.isPending || crud.update.isPending}
        onSubmit={(v) => (edit?.id ? crud.update.mutate({ id: edit.id, ...v }, { onSuccess: () => setEdit(null) }) : crud.create.mutate(v, { onSuccess: () => setEdit(null) }))} />
    </>
  );
}

export default function Projects() {
  const { t } = useTranslation();
  const [tab, setTab] = useState<"projects" | "brands" | "products">("projects");
  const brands = useList<any>("brands", "/brands");
  const brandName = (id?: string) => brands.data?.find((b) => b.id === id)?.name ?? "—";
  return (
    <>
      <PageHeader title={t("projects.title")} subtitle={t("projects.subtitle")} />
      <Tabs value={tab} onChange={setTab} items={[{ id: "projects", label: t("projects.tab_projects") }, { id: "brands", label: t("projects.tab_brands") }, { id: "products", label: t("projects.tab_products") }]} />
      {tab === "projects" && <ProjectsTab />}
      {tab === "brands" && (
        <Card>
          <SimpleResource resKey="brands" path="/brands"
            columns={[{ key: "name", label: t("fields.name") }, { key: "tone", label: t("fields.tone") }, { key: "audience", label: t("fields.audience") }]}
            fields={[
              { name: "name", label: t("fields.name"), required: true }, { name: "website", label: t("fields.website"), type: "url" },
              { name: "tone", label: t("fields.tone") }, { name: "audience", label: t("fields.audience") },
              { name: "description", label: t("fields.description"), type: "textarea" }, { name: "guidelines", label: t("fields.guidelines"), type: "textarea" },
              { name: "logo_asset_id", label: t("fields.logo"), type: "asset", assetKind: "image" },
            ]} />
        </Card>
      )}
      {tab === "products" && (
        <Card>
          <SimpleResource resKey="products" path="/products"
            columns={[{ key: "name", label: t("fields.name") }, { key: "brand_id", label: t("fields.brand"), render: (r) => brandName(r.brand_id) }, { key: "price_text", label: t("fields.price") }]}
            fields={[
              { name: "name", label: t("fields.name"), required: true },
              { name: "brand_id", label: t("fields.brand"), type: "select", options: brands.data?.map((b) => ({ value: b.id, label: b.name })) },
              { name: "price_text", label: t("fields.price") }, { name: "url", label: t("fields.url"), type: "url" },
              { name: "affiliate_url", label: t("fields.affiliate_url"), type: "url" },
              { name: "description", label: t("fields.description"), type: "textarea" },
              { name: "benefits", label: t("fields.benefits"), type: "list" },
            ]} />
        </Card>
      )}
    </>
  );
}
