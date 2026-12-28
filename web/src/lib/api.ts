// Tiny API helper: same-origin, cookie auth, JSON in/out.

const ME = '/api/v1/auth/me';
let profile: string | null = null;
let signedOut = () => {};

/** Whose pages this tab shows from now on. Another tab can choose another
 *  profile, and what this one asks must not be answered as theirs (D173). */
export function askAs(id: string | null) {
  profile = id;
}

/** What to do once a request finds that this sign-in has ended. */
export function onSignedOut(then: () => void) {
  signedOut = then;
}

/** Never rejects: when nothing answers, `status` is 0 and `error` says so. */
export async function api<T>(
  path: string,
  options: RequestInit = {},
): Promise<{ status: number; data: T | null; error: string | null }> {
  const away = { status: 0, data: null, error: "Parlour can't be reached." };
  const res = await fetch(path, {
    credentials: 'same-origin',
    ...options,
    headers: {
      'content-type': 'application/json',
      ...(profile ? { 'x-parlour-profile': profile } : {}),
      ...options.headers,
    },
  }).catch(() => null);
  if (!res) return away;
  // This browser is on another profile now, so on to its Home.
  if (res.status === 412) location.assign('/');
  // A wrong password or PIN is a 401 too.
  if (res.status === 401 && profile && path !== ME) {
    void api(ME).then((me) => me.status === 401 && signedOut());
  }
  let data: T | null = null;
  let error: string | null = null;
  try {
    const body = await res.json();
    if (res.ok) data = body as T;
    else error = body?.error?.message ?? `HTTP ${res.status}`;
  } catch (e) {
    // The answer broke off, or it is the proxy's: there is no server behind it.
    if (e instanceof TypeError || (res.status >= 502 && res.status <= 504)) return away;
    if (!res.ok) error = `HTTP ${res.status}`;
  }
  return { status: res.status, data, error };
}

/** As `api`, but a server that is away is asked again for a minute, for as
 *  long as `wanted`: every update starts it again. */
export async function apiOnceBack<T>(path: string, wanted: () => boolean) {
  const until = Date.now() + 60_000;
  let answer = await api<T>(path);
  while (answer.status === 0 && Date.now() < until) {
    await new Promise((done) => setTimeout(done, 2000));
    if (!wanted()) break;
    answer = await api<T>(path);
  }
  return answer;
}
