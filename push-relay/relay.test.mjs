import test from "node:test";
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { generateKeyPairSync, createVerify } from "node:crypto";
import worker from "./worker.js";

// Stands in for Apple and Google, and keeps what it was sent.
async function standIn(t, answer) {
  const got = [];
  const server = createServer(async (request, response) => {
    let body = "";
    for await (const chunk of request) body += chunk;
    got.push({ method: request.method, path: request.url, headers: request.headers, body });
    const [status, said] = answer(got.at(-1), got.length);
    response.writeHead(status, { "content-type": "application/json" });
    response.end(JSON.stringify(said));
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  t.after(() => server.close());
  return { got, url: `http://127.0.0.1:${server.address().port}` };
}

const send = (env, asked, headers = {}) =>
  worker.fetch(
    new Request("https://push.karyalabs.dev/v1/send", {
      method: "POST",
      headers,
      body: typeof asked === "string" ? asked : JSON.stringify(asked),
    }),
    env,
  );

const verified = (jwt, algorithm, key, dsaEncoding) => {
  const [header, claims, signature] = jwt.split(".");
  const verify = createVerify(algorithm).update(`${header}.${claims}`);
  return verify.verify({ key, dsaEncoding }, Buffer.from(signature, "base64url"))
    ? JSON.parse(Buffer.from(claims, "base64url"))
    : null;
};

const apple = generateKeyPairSync("ec", { namedCurve: "P-256" });
const google = generateKeyPairSync("rsa", { modulusLength: 2048 });
const appleEnv = (url) => ({
  APNS_KEY: apple.privateKey.export({ type: "pkcs8", format: "pem" }),
  APNS_KEY_ID: "KEY1234567",
  APNS_TEAM_ID: "TEAM123456",
  APNS_TOPIC: "dev.karyalabs.matty",
  APNS_URL: url,
});
const iphone = { platform: "apple", token: "ab".repeat(32), kind: "alert", id: "abc123", data: "c2VhbGVk" };
const android = { platform: "android", token: "f".repeat(140) + ":APA91b-_x", kind: "alert", data: "c2VhbGVk" };

test("an iPhone's goes to Apple signed, with only a stand-in text beside the sealed one", async (t) => {
  const { got, url } = await standIn(t, () => [200, {}]);
  const answer = await send(appleEnv(url), iphone);
  assert.equal(answer.status, 200);
  const [{ path, headers, body }] = got;
  assert.equal(path, `/3/device/${iphone.token}`);
  assert.equal(headers["apns-topic"], "dev.karyalabs.matty");
  assert.equal(headers["apns-push-type"], "alert");
  assert.equal(headers["apns-priority"], "10");
  assert.equal(headers["apns-collapse-id"], "abc123");
  assert.deepEqual(JSON.parse(body), {
    aps: { alert: { body: "New message" }, sound: "default", "mutable-content": 1 },
    m: "c2VhbGVk",
  });
  const claims = verified(headers.authorization.replace("bearer ", ""), "SHA256", apple.publicKey, "ieee-p1363");
  assert.equal(claims.iss, "TEAM123456");

  await send(appleEnv(url), { ...iphone, kind: "quiet", id: "" });
  assert.equal(got[1].headers["apns-push-type"], "background");
  assert.equal(got[1].headers["apns-collapse-id"], undefined);
  assert.deepEqual(JSON.parse(got[1].body), { aps: { "content-available": 1 }, m: "c2VhbGVk" });
  assert.equal(got[1].headers.authorization, headers.authorization, "the pass is used again");
});

test("Apple's answers become gone, try again or refused", async (t) => {
  const answers = [
    [410, { reason: "Unregistered" }],
    [400, { reason: "BadDeviceToken" }],
    [400, { reason: "DeviceTokenNotForTopic" }],
    [429, { reason: "TooManyRequests" }],
    [500, {}],
    [403, { reason: "InvalidProviderToken" }],
  ];
  const { url } = await standIn(t, (_, count) => answers[count - 1]);
  const statuses = [];
  for (const _ of answers) statuses.push((await send(appleEnv(url), iphone)).status);
  assert.deepEqual(statuses, [410, 410, 410, 503, 503, 502]);
});

test("a pass Apple calls expired is made again, once", async (t) => {
  const { got, url } = await standIn(t, (_, count) => (count === 1 ? [403, { reason: "ExpiredProviderToken" }] : [200, {}]));
  assert.equal((await send(appleEnv(url), iphone)).status, 200);
  assert.equal(got.length, 2);
});

test("an Android phone's goes to Google as data only, with a pass from Google", async (t) => {
  const { got, url } = await standIn(t, ({ path }) =>
    path === "/token" ? [200, { access_token: "pass-1", expires_in: 3600 }] : [200, { name: "sent" }],
  );
  const env = {
    FCM_URL: url,
    FCM_SERVICE_ACCOUNT: JSON.stringify({
      project_id: "matty-test",
      private_key_id: "one",
      private_key: google.privateKey.export({ type: "pkcs8", format: "pem" }).replaceAll("\n", "\\n"),
      client_email: "push@matty-test.iam.gserviceaccount.com",
      token_uri: `${url}/token`,
    }),
  };
  assert.equal((await send(env, android)).status, 200);
  assert.equal((await send(env, { ...android, kind: "quiet", id: "x1" })).status, 200);
  assert.deepEqual(got.map((one) => one.path), [
    "/token",
    "/v1/projects/matty-test/messages:send",
    "/v1/projects/matty-test/messages:send",
  ]);
  const assertion = new URLSearchParams(got[0].body).get("assertion");
  const claims = verified(assertion, "RSA-SHA256", google.publicKey);
  assert.equal(claims.iss, "push@matty-test.iam.gserviceaccount.com");
  assert.equal(claims.scope, "https://www.googleapis.com/auth/firebase.messaging");
  assert.equal(got[1].headers.authorization, "Bearer pass-1");
  assert.deepEqual(JSON.parse(got[1].body), {
    message: { token: android.token, android: { priority: "HIGH", ttl: "259200s" }, data: { m: "c2VhbGVk" } },
  });
  assert.deepEqual(JSON.parse(got[2].body).message.android, { priority: "NORMAL", ttl: "259200s", collapse_key: "x1" });
});

test("Google's answers become gone, try again or refused", async (t) => {
  const fault = (status, errorCode) => [status, { error: { status: "X", details: [{ errorCode }] } }];
  const answers = [fault(404, "UNREGISTERED"), fault(403, "SENDER_ID_MISMATCH"), fault(503, "UNAVAILABLE"), fault(429, "QUOTA_EXCEEDED"), fault(400, "INVALID_ARGUMENT")];
  let count = 0;
  const { url } = await standIn(t, ({ path }) => (path === "/token" ? [200, { access_token: "p", expires_in: 3600 }] : answers[count++]));
  const env = {
    FCM_URL: url,
    FCM_SERVICE_ACCOUNT: JSON.stringify({
      project_id: "matty-test",
      private_key_id: "two",
      private_key: google.privateKey.export({ type: "pkcs8", format: "pem" }),
      client_email: "push@matty-test.iam.gserviceaccount.com",
      token_uri: `${url}/token`,
    }),
  };
  const statuses = [];
  for (const _ of answers) statuses.push((await send(env, android)).status);
  assert.deepEqual(statuses, [410, 410, 503, 503, 502]);
});

test("what is not a notification for one phone is refused before anything is sent", async (t) => {
  const { got, url } = await standIn(t, () => [200, {}]);
  const env = appleEnv(url);
  const bad = [
    "{",
    "null",
    { ...iphone, platform: "windows" },
    { ...iphone, token: "../../3/device/x" },
    { ...iphone, token: iphone.token + "/x" },
    { ...iphone, kind: "loud" },
    { ...iphone, sandbox: "yes" },
    { ...iphone, id: "a b" },
    { ...iphone, data: "not base64!" },
    { ...iphone, data: "A".repeat(3804) },
    { ...iphone, data: { alert: "Hello" } },
    { ...android, token: "short" },
  ];
  for (const asked of bad) assert.equal((await send(env, asked)).status, 400, JSON.stringify(asked));
  assert.equal(got.length, 0);
  assert.equal((await send(env, android)).status, 503, "no key for Google");
  assert.equal((await send({}, iphone)).status, 503, "no key for Apple");
  const get = await worker.fetch(new Request("https://push.karyalabs.dev/v1/send"), env);
  assert.equal(get.status, 405);
});

test("the status says which phones it can reach, and a busy server is slowed", async () => {
  const status = (env) => worker.fetch(new Request("https://push.karyalabs.dev/v1/status"), env).then((r) => r.json());
  assert.deepEqual(await status({}), { apple: false, android: false });
  assert.deepEqual(await status({ ...appleEnv(), FCM_SERVICE_ACCOUNT: "{}" }), { apple: true, android: true });
  const asked = [];
  const env = { ...appleEnv("http://127.0.0.1:9"), LIMIT: { limit: async ({ key }) => (asked.push(key), { success: false }) } };
  assert.equal((await send(env, iphone, { "cf-connecting-ip": "203.0.113.7" })).status, 429);
  assert.deepEqual(asked, ["203.0.113.7"]);
  delete env.LIMIT;
  assert.equal((await send(env, iphone)).status, 502, "Apple out of reach");
});
