// Client HTTP : même origine que l'API (cookies de session HttpOnly), jeton CSRF en en-tête
// pour toute écriture. Aucun jeton d'authentification n'est stocké côté navigateur.

export class ApiError extends Error {
  constructor(public status: number, public code: string, message: string, public details?: unknown) {
    super(message);
  }
}

let csrf: string | null = null;
export const setCsrf = (t: string | null) => { csrf = t; };

type Opts = { method?: string; body?: unknown; headers?: Record<string, string>; raw?: boolean; signal?: AbortSignal };

export async function api<T = any>(path: string, o: Opts = {}): Promise<T> {
  const method = o.method ?? (o.body !== undefined ? "POST" : "GET");
  const headers: Record<string, string> = { Accept: "application/json", ...(o.headers ?? {}) };
  let body: BodyInit | undefined;
  if (o.body instanceof FormData) body = o.body;
  else if (o.body !== undefined) { headers["Content-Type"] = "application/json"; body = JSON.stringify(o.body); }
  if (method !== "GET" && csrf) headers["X-CSRF-Token"] = csrf;
  const res = await fetch(`/api/v1${path}`, { method, headers, body, credentials: "same-origin", signal: o.signal });
  if (res.status === 204) return undefined as T;
  if (o.raw) return res as unknown as T;
  const text = await res.text();
  const data = text ? safeJson(text) : null;
  if (!res.ok) {
    const e = (data as any)?.error;
    if (res.status === 401 && !path.startsWith("/auth/")) window.dispatchEvent(new CustomEvent("studio:unauthorized"));
    throw new ApiError(res.status, e?.code ?? "http_" + res.status, e?.message ?? res.statusText, e?.details);
  }
  return data as T;
}

function safeJson(t: string) { try { return JSON.parse(t); } catch { return { text: t }; } }

export const get = <T = any>(p: string) => api<T>(p);
export const post = <T = any>(p: string, body?: unknown) => api<T>(p, { method: "POST", body: body ?? {} });
export const patch = <T = any>(p: string, body: unknown) => api<T>(p, { method: "PATCH", body });
export const put = <T = any>(p: string, body: unknown) => api<T>(p, { method: "PUT", body });
export const del = (p: string) => api(p, { method: "DELETE" });

export const mediaUrl = (assetId: string) => `/api/v1/assets/${assetId}/content`;

/** Téléversement avec progression (XMLHttpRequest pour l'événement `progress`). */
export function upload(files: File[], extra: Record<string, string>, onProgress?: (p: number) => void): Promise<any> {
  return new Promise((resolve, reject) => {
    const fd = new FormData();
    Object.entries(extra).forEach(([k, v]) => v && fd.append(k, v));
    files.forEach((f) => fd.append("file", f, f.name));
    const x = new XMLHttpRequest();
    x.open("POST", "/api/v1/assets");
    if (csrf) x.setRequestHeader("X-CSRF-Token", csrf);
    x.upload.onprogress = (e) => e.lengthComputable && onProgress?.(Math.round((e.loaded / e.total) * 100));
    x.onload = () => {
      const d = safeJson(x.responseText || "{}");
      if (x.status >= 200 && x.status < 300) resolve(d);
      else reject(new ApiError(x.status, d?.error?.code ?? "upload", d?.error?.message ?? "échec du téléversement"));
    };
    x.onerror = () => reject(new ApiError(0, "network", "réseau indisponible"));
    x.send(fd);
  });
}
