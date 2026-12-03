// Écran de connexion : Keycloak (OIDC) ; connexion de développement si activée côté serveur.
import { Boxes, KeyRound, LogIn } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Navigate, useSearchParams } from "react-router";
import { post } from "../api/client";
import { useAuth } from "../lib/auth";
import { Button, Field, Select, Spinner } from "../components/ui";

export default function Login() {
  const { t } = useTranslation();
  const { me, loading, refresh } = useAuth();
  const [params] = useSearchParams();
  const [role, setRole] = useState("admin");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  if (loading) return <Spinner />;
  const back = params.get("retour") ?? "/";
  if (me?.authenticated) return <Navigate to={back} replace />;
  const error = params.get("erreur");
  const dev = async () => {
    setBusy(true); setErr(null);
    try { await post("/auth/dev-login", { role }); refresh(); } catch (e) { setErr((e as Error).message); } finally { setBusy(false); }
  };
  return (
    <div className="flex min-h-full items-center justify-center p-4">
      <div className="w-full max-w-sm space-y-6 rounded-2xl border border-line bg-panel p-6">
        <div className="flex items-center gap-2"><Boxes className="size-6 text-accent" aria-hidden /><h1 className="text-xl font-semibold">{t("app.name")}</h1></div>
        <p className="text-sm text-muted">{t("auth.intro")}</p>
        {error && <p role="alert" className="rounded-lg border border-bad/40 bg-bad/10 p-3 text-sm text-bad">{t(`auth.errors.${error}`, { defaultValue: t("auth.errors.generic") })}</p>}
        {me?.methods.oidc ? (
          <a href={`/api/v1/auth/login?return_to=${encodeURIComponent(back)}`} className="flex w-full items-center justify-center gap-2 rounded-lg bg-accent px-4 py-2.5 text-sm font-medium text-accent-ink hover:brightness-110">
            <LogIn className="size-4" />{t("auth.login_keycloak")}
          </a>
        ) : <p className="text-sm text-warn">{t("auth.oidc_disabled")}</p>}
        {me?.methods.dev_login && (
          <div className="space-y-3 border-t border-line pt-4">
            <p className="flex items-center gap-2 text-xs uppercase tracking-wide text-warn"><KeyRound className="size-3.5" />{t("auth.dev_title")}</p>
            <Field label={t("auth.role")}>{(id) => <Select id={id} value={role} onChange={(e) => setRole(e.target.value)}>{["admin", "operator", "viewer"].map((r) => <option key={r} value={r}>{t(`role.${r}`)}</option>)}</Select>}</Field>
            <Button className="w-full" onClick={dev} loading={busy} data-testid="dev-login">{t("auth.dev_login")}</Button>
            {err && <p role="alert" className="text-sm text-bad">{err}</p>}
          </div>
        )}
      </div>
    </div>
  );
}
