// Accès aux ressources de l'API avec TanStack Query.
import { useMutation, useQuery, useQueryClient, type QueryKey } from "@tanstack/react-query";
import { del, get, patch, post } from "../api/client";
import { useToast } from "./toast";
import { useTranslation } from "react-i18next";

export const qs = (p: Record<string, unknown> = {}) => {
  const s = new URLSearchParams();
  Object.entries(p).forEach(([k, v]) => v !== undefined && v !== null && v !== "" && s.set(k, String(v)));
  const r = s.toString();
  return r ? `?${r}` : "";
};

/** Liste `{items}` d'une ressource. */
export function useList<T = any>(key: string, path: string, params: Record<string, unknown> = {}, opts: { enabled?: boolean; refetchInterval?: number | false } = {}) {
  return useQuery({ queryKey: [key, path, params], queryFn: async () => (await get<{ items: T[] }>(path + qs(params))).items, ...opts });
}

export function useOne<T = any>(key: QueryKey, path: string | null, opts: { refetchInterval?: number | false | ((q: any) => number | false) } = {}) {
  return useQuery({ queryKey: key, queryFn: () => get<T>(path!), enabled: !!path, ...(opts as object) });
}

/** Mutations CRUD avec invalidation et notifications. */
export function useCrud(key: string, base: string) {
  const qc = useQueryClient();
  const toast = useToast();
  const { t } = useTranslation();
  const done = (msg: string) => () => { qc.invalidateQueries({ queryKey: [key] }); toast.push({ tone: "ok", title: t(msg) }); };
  const fail = (e: Error) => toast.push({ tone: "bad", title: t("common.error"), body: e.message });
  return {
    create: useMutation({ mutationFn: (b: any) => post(base, b), onSuccess: done("common.created"), onError: fail }),
    update: useMutation({ mutationFn: ({ id, ...b }: any) => patch(`${base}/${id}`, b), onSuccess: done("common.saved"), onError: fail }),
    remove: useMutation({ mutationFn: (id: string) => del(`${base}/${id}`), onSuccess: done("common.deleted"), onError: fail }),
  };
}

/** Action ponctuelle (POST) avec notifications. */
export function useAction<TBody = any, TRes = any>(fn: (b: TBody) => Promise<TRes>, opts: { success?: string; invalidate?: string[]; onSuccess?: (r: TRes) => void } = {}) {
  const qc = useQueryClient();
  const toast = useToast();
  const { t } = useTranslation();
  return useMutation({
    mutationFn: fn,
    onSuccess: (r) => {
      opts.invalidate?.forEach((k) => qc.invalidateQueries({ queryKey: [k] }));
      if (opts.success) toast.push({ tone: "ok", title: t(opts.success) });
      opts.onSuccess?.(r);
    },
    onError: (e: Error) => toast.push({ tone: "bad", title: t("common.error"), body: e.message }),
  });
}
