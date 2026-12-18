const API_BASE = ((import.meta.env.VITE_API_URL as string | undefined) ?? '').replace(/\/$/, '');

export class ApiError extends Error {
  status: number;
  code: string;

  constructor(status: number, code: string, message: string) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

interface RequestOptions {
  method?: string;
  body?: unknown;
  admin?: boolean;
}

async function request<T>(path: string, options: RequestOptions = {}): Promise<T> {
  const headers: Record<string, string> = {};
  if (options.body !== undefined) headers['Content-Type'] = 'application/json';
  if (options.admin) headers['X-CSRF'] = '1';
  let response: Response;
  try {
    response = await fetch(`${API_BASE}/api${path}`, {
      method: options.method ?? 'GET',
      headers,
      credentials: 'include',
      body: options.body !== undefined ? JSON.stringify(options.body) : undefined,
    });
  } catch {
    throw new ApiError(0, 'network', 'No se pudo conectar con el servidor.');
  }
  if (response.status === 204) return undefined as T;
  const text = await response.text();
  let data: unknown = null;
  try {
    data = text ? JSON.parse(text) : null;
  } catch {
    data = null;
  }
  if (!response.ok) {
    const err = (data as { error?: { code?: string; message?: string } } | null)?.error;
    throw new ApiError(response.status, err?.code ?? 'unknown', err?.message ?? `Error ${response.status}`);
  }
  return data as T;
}

export const api = {
  get: <T>(path: string, admin = false) => request<T>(path, { admin }),
  post: <T>(path: string, body: unknown, admin = false) => request<T>(path, { method: 'POST', body, admin }),
  put: <T>(path: string, body: unknown, admin = false) => request<T>(path, { method: 'PUT', body, admin }),
  patch: <T>(path: string, body: unknown, admin = false) => request<T>(path, { method: 'PATCH', body, admin }),
  del: <T>(path: string, admin = false) => request<T>(path, { method: 'DELETE', admin }),
};
