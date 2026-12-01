// Session : l'état d'authentification vient de /auth/me (cookie HttpOnly côté serveur) ;
// le jeton CSRF renvoyé est gardé en mémoire uniquement.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { createContext, useContext, useEffect, type ReactNode } from "react";
import { get, post, setCsrf } from "../api/client";

export type Me = {
  authenticated: boolean;
  env: string;
  methods: { oidc: boolean; dev_login: boolean };
  csrf_token?: string;
  user?: { user_id: string; owner: string; roles: string[]; email?: string; display_name?: string; via: string };
};

type Ctx = { me: Me | undefined; loading: boolean; error: unknown; isAdmin: boolean; canWrite: boolean; logout: () => Promise<void>; refresh: () => void };
const AuthCtx = createContext<Ctx | null>(null);

export function AuthProvider({ children }: { children: ReactNode }) {
  const qc = useQueryClient();
  const q = useQuery({ queryKey: ["me"], queryFn: () => get<Me>("/auth/me"), staleTime: 60_000, retry: 1 });
  useEffect(() => { setCsrf(q.data?.csrf_token ?? null); }, [q.data]);
  useEffect(() => {
    const on = () => qc.invalidateQueries({ queryKey: ["me"] });
    window.addEventListener("studio:unauthorized", on);
    return () => window.removeEventListener("studio:unauthorized", on);
  }, [qc]);
  const roles = q.data?.user?.roles ?? [];
  const value: Ctx = {
    me: q.data,
    loading: q.isLoading,
    error: q.error,
    isAdmin: roles.includes("admin"),
    canWrite: roles.includes("admin") || roles.includes("operator"),
    refresh: () => void qc.invalidateQueries({ queryKey: ["me"] }),
    logout: async () => {
      const r = await post<{ logout_url?: string | null }>("/auth/logout");
      setCsrf(null);
      qc.clear();
      if (r?.logout_url) window.location.href = r.logout_url;
      else window.location.href = "/connexion";
    },
  };
  return <AuthCtx.Provider value={value}>{children}</AuthCtx.Provider>;
}

export function useAuth() {
  const c = useContext(AuthCtx);
  if (!c) throw new Error("AuthProvider manquant");
  return c;
}
