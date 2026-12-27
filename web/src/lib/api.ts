// Tiny API helper: same-origin, cookie auth, JSON in/out.

let profile: string | null = null;

/** Whose pages this tab shows from now on. Another tab can choose another
 *  profile, and what this one asks must not be answered as theirs (D173). */
export function askAs(id: string | null) {
  profile = id;
}

export async function api<T>(
  path: string,
  options: RequestInit = {},
): Promise<{ status: number; data: T | null; error: string | null }> {
  const res = await fetch(path, {
    credentials: 'same-origin',
    ...options,
    headers: {
      'content-type': 'application/json',
      ...(profile ? { 'x-parlour-profile': profile } : {}),
      ...options.headers,
    },
  });
  // This browser is on another profile now, so on to its Home.
  if (res.status === 412) location.assign('/');
  let data: T | null = null;
  let error: string | null = null;
  try {
    const body = await res.json();
    if (res.ok) data = body as T;
    else error = body?.error?.message ?? `HTTP ${res.status}`;
  } catch {
    if (!res.ok) error = `HTTP ${res.status}`;
  }
  return { status: res.status, data, error };
}
