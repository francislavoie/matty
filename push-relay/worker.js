// Matty's push relay, https://push.karyalabs.dev (docs/notifications.md).
//
// A Mattermost server with Matty's plugin hands it a notification for one
// phone, and it hands that on to Apple or Google, which deliver only for
// whoever holds the app's keys. The notification is encrypted between the
// server and the phone, so nothing here can read it. Nothing is stored and
// nothing is logged.

const APPLE = "https://api.push.apple.com";
const APPLE_SANDBOX = "https://api.sandbox.push.apple.com";
const GOOGLE = "https://fcm.googleapis.com";
// How long Apple and Google keep one for a phone that is off.
const KEPT_FOR = 3 * 24 * 60 * 60;
// Apple and Google take 4 KB, of which the rest is ours.
const MOST = 3800;

const APPLE_TOKEN = /^[0-9a-f]{64,200}$/i;
const GOOGLE_TOKEN = /^[A-Za-z0-9_:-]{32,512}$/;
const BASE64 = /^[A-Za-z0-9+/]+={0,2}$/;
const ID = /^[A-Za-z0-9]{1,64}$/;

// Passes for Apple and Google, kept while this instance lives.
const passes = { apple: null, google: null };

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname === "/v1/status" && request.method === "GET") {
      return json(200, { apple: hasApple(env), android: hasGoogle(env) });
    }
    if (url.pathname !== "/v1/send") return json(404, { reason: "not found" });
    if (request.method !== "POST") return json(405, { reason: "POST only" });
    const from = request.headers.get("cf-connecting-ip") ?? "";
    if (env.LIMIT && !(await env.LIMIT.limit({ key: from })).success) {
      return json(429, { reason: "too many" });
    }
    const asked = await read(request);
    if (!asked) return json(400, { reason: "not a notification" });
    try {
      if (asked.platform === "apple") {
        if (!hasApple(env)) return json(503, { reason: "no key for Apple here" });
        return await toApple(asked, env);
      }
      if (!hasGoogle(env)) return json(503, { reason: "no key for Google here" });
      return await toGoogle(asked, env);
    } catch {
      // What was thrown can name the phone.
      return json(502, { reason: "out of reach" });
    }
  },
};

const hasApple = (env) => Boolean(env.APNS_KEY && env.APNS_KEY_ID && env.APNS_TEAM_ID && env.APNS_TOPIC);
const hasGoogle = (env) => Boolean(env.FCM_SERVICE_ACCOUNT);

function json(status, body) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", "cache-control": "no-store" },
  });
}

// What a server asks: which phone, and the sealed notification for it.
async function read(request) {
  let text;
  try {
    text = await request.text();
  } catch {
    return null;
  }
  if (text.length > 8192) return null;
  let asked;
  try {
    asked = JSON.parse(text);
  } catch {
    return null;
  }
  if (asked === null || typeof asked !== "object") return null;
  const { platform, token, sandbox = false, kind, id = "", data } = asked;
  const tokens = { apple: APPLE_TOKEN, android: GOOGLE_TOKEN }[platform];
  if (
    !tokens ||
    typeof token !== "string" ||
    !tokens.test(token) ||
    typeof sandbox !== "boolean" ||
    (kind !== "alert" && kind !== "quiet") ||
    typeof id !== "string" ||
    (id !== "" && !ID.test(id)) ||
    typeof data !== "string" ||
    data.length > MOST ||
    data.length % 4 !== 0 ||
    !BASE64.test(data)
  ) {
    return null;
  }
  return { platform, token, sandbox, kind, id, data };
}

async function toApple(asked, env) {
  // The phone puts the real words in place of these (ios/Notify).
  const aps =
    asked.kind === "alert"
      ? { alert: { body: "New message" }, sound: "default", "mutable-content": 1 }
      : { "content-available": 1 };
  const body = JSON.stringify({ aps, m: asked.data });
  const service = env.APNS_URL ?? (asked.sandbox ? APPLE_SANDBOX : APPLE);
  let answer;
  for (const renew of [false, true]) {
    const headers = {
      authorization: `bearer ${await applePass(env, renew)}`,
      "apns-topic": env.APNS_TOPIC,
      "apns-push-type": asked.kind === "alert" ? "alert" : "background",
      "apns-priority": asked.kind === "alert" ? "10" : "5",
      "apns-expiration": String(Math.floor(Date.now() / 1000) + KEPT_FOR),
      "content-type": "application/json",
    };
    if (asked.id) headers["apns-collapse-id"] = asked.id;
    answer = await fetch(`${service}/3/device/${asked.token}`, { method: "POST", headers, body });
    if (answer.ok) return json(200, {});
    const { reason = "" } = await answer.json().catch(() => ({}));
    if (answer.status === 410 || reason === "BadDeviceToken" || reason === "DeviceTokenNotForTopic") {
      return json(410, { reason: "gone" });
    }
    if (reason !== "ExpiredProviderToken") return refused(answer.status, `Apple: ${reason}`);
  }
  return refused(answer.status, "Apple: ExpiredProviderToken");
}

async function toGoogle(asked, env) {
  const account = JSON.parse(env.FCM_SERVICE_ACCOUNT);
  const android = { priority: asked.kind === "alert" ? "HIGH" : "NORMAL", ttl: `${KEPT_FOR}s` };
  if (asked.id) android.collapse_key = asked.id;
  // Data only: with anything else Android itself would show what it got.
  const body = JSON.stringify({ message: { token: asked.token, android, data: { m: asked.data } } });
  const url = `${env.FCM_URL ?? GOOGLE}/v1/projects/${account.project_id}/messages:send`;
  let answer;
  for (const renew of [false, true]) {
    const headers = {
      authorization: `Bearer ${await googlePass(account, renew)}`,
      "content-type": "application/json",
    };
    answer = await fetch(url, { method: "POST", headers, body });
    if (answer.ok) return json(200, {});
    if (answer.status !== 401) break;
  }
  const said = await answer.json().catch(() => ({}));
  const code = said?.error?.details?.find((detail) => detail.errorCode)?.errorCode ?? said?.error?.status ?? "";
  if (answer.status === 404 || code === "UNREGISTERED" || code === "SENDER_ID_MISMATCH") {
    return json(410, { reason: "gone" });
  }
  return refused(answer.status, `Google: ${code}`);
}

// Busy services are worth another try by the server, the rest is not.
function refused(status, reason) {
  return json(status === 429 || status >= 500 ? 503 : 502, { reason });
}

const encoder = new TextEncoder();
const base64url = (bytes) =>
  btoa(String.fromCharCode(...new Uint8Array(bytes))).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
const part = (value) => base64url(encoder.encode(JSON.stringify(value)));

// The bytes of a key as Apple and Google hand them out.
function pem(text) {
  const base64 = text.replace(/-----[A-Z ]+-----/g, "").replaceAll("\\n", "").replace(/\s+/g, "");
  return Uint8Array.from(atob(base64), (letter) => letter.charCodeAt(0));
}

// Apple wants a new pass within the hour, and not more than every 20 minutes.
async function applePass(env, renew) {
  const now = Math.floor(Date.now() / 1000);
  const kept = passes.apple;
  if (kept && !renew && kept.key === env.APNS_KEY && now - kept.made < 45 * 60) return kept.pass;
  const algorithm = { name: "ECDSA", namedCurve: "P-256" };
  const key = await crypto.subtle.importKey("pkcs8", pem(env.APNS_KEY), algorithm, false, ["sign"]);
  const text = `${part({ alg: "ES256", kid: env.APNS_KEY_ID })}.${part({ iss: env.APNS_TEAM_ID, iat: now })}`;
  const signature = await crypto.subtle.sign({ name: "ECDSA", hash: "SHA-256" }, key, encoder.encode(text));
  const pass = `${text}.${base64url(signature)}`;
  passes.apple = { key: env.APNS_KEY, made: now, pass };
  return pass;
}

// Google gives a pass for an hour to whoever signs with the service account.
async function googlePass(account, renew) {
  const now = Math.floor(Date.now() / 1000);
  const kept = passes.google;
  if (kept && !renew && kept.key === account.private_key_id && now < kept.until) return kept.pass;
  const algorithm = { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" };
  const key = await crypto.subtle.importKey("pkcs8", pem(account.private_key), algorithm, false, ["sign"]);
  const claims = {
    iss: account.client_email,
    scope: "https://www.googleapis.com/auth/firebase.messaging",
    aud: account.token_uri,
    iat: now,
    exp: now + 3600,
  };
  const text = `${part({ alg: "RS256", typ: "JWT" })}.${part(claims)}`;
  const signature = await crypto.subtle.sign(algorithm, key, encoder.encode(text));
  const answer = await fetch(account.token_uri, {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({
      grant_type: "urn:ietf:params:oauth:grant-type:jwt-bearer",
      assertion: `${text}.${base64url(signature)}`,
    }),
  });
  if (!answer.ok) throw new Error("Google gave no pass");
  const { access_token: pass, expires_in: lasts = 3600 } = await answer.json();
  passes.google = { key: account.private_key_id, until: now + lasts - 300, pass };
  return pass;
}
