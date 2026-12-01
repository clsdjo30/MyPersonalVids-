import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { StrictMode, Suspense, lazy } from "react";
import { useTranslation } from "react-i18next";
import { createRoot } from "react-dom/client";
import { BrowserRouter, Navigate, Route, Routes, useLocation } from "react-router";
import "./i18n";
import "./index.css";
import Layout from "./components/Layout";
import { ErrorBox, Spinner } from "./components/ui";
import { AuthProvider, useAuth } from "./lib/auth";
import { EventsProvider } from "./lib/events";
import { ToastProvider } from "./lib/toast";
import { ApiError } from "./api/client";
import Login from "./pages/Login";
import Dashboard from "./pages/Dashboard";

// Écrans chargés à la demande (bundle initial réduit, utile sur mobile).
const Projects = lazy(() => import("./pages/Projects"));
const ProjectDetail = lazy(() => import("./pages/ProjectDetail"));
const Characters = lazy(() => import("./pages/Characters"));
const Voices = lazy(() => import("./pages/Voices"));
const Creation = lazy(() => import("./pages/Creation"));
const Editing = lazy(() => import("./pages/Editing"));
const Media = lazy(() => import("./pages/Media"));
const Campaigns = lazy(() => import("./pages/Campaigns"));
const Calendar = lazy(() => import("./pages/Calendar"));
const Generations = lazy(() => import("./pages/Generations"));
const Models = lazy(() => import("./pages/Models"));
const Comparator = lazy(() => import("./pages/Comparator"));
const Finance = lazy(() => import("./pages/Finance"));
const Settings = lazy(() => import("./pages/Settings"));
const Admin = lazy(() => import("./pages/Admin"));

const qc = new QueryClient({
  defaultOptions: {
    queries: { staleTime: 15_000, refetchOnWindowFocus: true, retry: (n, e) => !(e instanceof ApiError && e.status >= 400 && e.status < 500) && n < 2 },
  },
});

function Protected() {
  const { me, loading, error } = useAuth();
  const loc = useLocation();
  if (loading) return <Spinner />;
  if (error && !me) return <div className="p-6"><ErrorBox error={error} onRetry={() => window.location.reload()} /></div>;
  if (!me?.authenticated) return <Navigate to={`/connexion?retour=${encodeURIComponent(loc.pathname + loc.search)}`} replace />;
  return (
    <EventsProvider enabled>
      <Layout />
    </EventsProvider>
  );
}

const page = (el: React.ReactNode) => <Suspense fallback={<Spinner />}>{el}</Suspense>;

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <QueryClientProvider client={qc}>
      <ToastProvider>
        <AuthProvider>
          <BrowserRouter>
            <Routes>
              <Route path="/connexion" element={<Login />} />
              <Route element={<Protected />}>
                <Route index element={<Dashboard />} />
                <Route path="projets" element={page(<Projects />)} />
                <Route path="projets/:id" element={page(<ProjectDetail />)} />
                <Route path="personnages" element={page(<Characters />)} />
                <Route path="personnages/:id" element={page(<Characters />)} />
                <Route path="voix" element={page(<Voices />)} />
                <Route path="creation" element={page(<Creation />)} />
                <Route path="montage" element={page(<Editing />)} />
                <Route path="montage/:id" element={page(<Editing />)} />
                <Route path="medias" element={page(<Media />)} />
                <Route path="campagnes" element={page(<Campaigns />)} />
                <Route path="campagnes/:id" element={page(<Campaigns />)} />
                <Route path="calendrier" element={page(<Calendar />)} />
                <Route path="generations" element={page(<Generations />)} />
                <Route path="generations/:id" element={page(<Generations />)} />
                <Route path="modeles" element={page(<Models />)} />
                <Route path="comparateur" element={page(<Comparator />)} />
                <Route path="comparateur/:id" element={page(<Comparator />)} />
                <Route path="finances" element={page(<Finance />)} />
                <Route path="parametres" element={page(<Settings />)} />
                <Route path="administration" element={page(<Admin />)} />
                <Route path="*" element={<NotFound />} />
              </Route>
            </Routes>
          </BrowserRouter>
        </AuthProvider>
      </ToastProvider>
    </QueryClientProvider>
  </StrictMode>,
);

function NotFound() {
  const { t } = useTranslation();
  return <ErrorBox error={new Error(t("common.not_found"))} />;
}
