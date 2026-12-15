// The other participant for the calls-p0 spike: the official Mattermost webapp
// in headless Chromium, with Chromium's fake microphone. Signs in as the
// browser user, opens the DM with the spike user, starts (or joins) the call,
// unmutes, and reports WebRTC stats and what it hears as JSON lines.
//
//   node peer.mjs [--seconds 60] [--wav tone-440.wav] [--peer spike] [--login browser]
//
// Dev server only (http://localhost:8065). Run it under a memory cap; see README.md.

import { chromium } from 'playwright';
import { writeFileSync, mkdirSync } from 'node:fs';
import { resolve } from 'node:path';

const args = Object.fromEntries(
  process.argv.slice(2).reduce((acc, a, i, all) => (a.startsWith('--') ? [...acc, [a.slice(2), all[i + 1]]] : acc), []),
);
const base = args.server ?? 'http://localhost:8065';
if (!/^http:\/\/(localhost|127\.0\.0\.1)(:\d+)?$/.test(base)) throw new Error('dev server only');
const seconds = Number(args.seconds ?? 60);
const login = args.login ?? 'browser';
const peer = args.peer ?? 'spike';
const team = args.team ?? 'dev';
const out = resolve(args.out ?? 'out');
mkdirSync(out, { recursive: true });

const t0 = Date.now();
const log = (event, data = {}) => console.log(JSON.stringify({ t: +((Date.now() - t0) / 1000).toFixed(2), event, ...data }));

const chromiumArgs = [
  '--use-fake-device-for-media-stream',
  '--use-fake-ui-for-media-stream',
  '--autoplay-policy=no-user-gesture-required',
];
if (args.wav) chromiumArgs.push(`--use-file-for-fake-audio-capture=${resolve(args.wav)}`);

const browser = await chromium.launch({ args: chromiumArgs });
const context = await browser.newContext({ baseURL: base, permissions: ['microphone'], viewport: { width: 1280, height: 800 } });

// Keep every RTCPeerConnection and remote track the webapp creates, so stats
// and the remote audio can be read from outside.
await context.addInitScript(() => {
  const Original = window.RTCPeerConnection;
  window.__pcs = [];
  window.__remote = [];
  window.RTCPeerConnection = function (...a) {
    const pc = new Original(...a);
    window.__pcs.push(pc);
    pc.addEventListener('track', (e) => window.__remote.push(e.track));
    return pc;
  };
  window.RTCPeerConnection.prototype = Original.prototype;
  Object.assign(window.RTCPeerConnection, Original);
});

const page = await context.newPage();
page.on('console', (m) => {
  const text = m.text();
  if (/calls|rtc|peer/i.test(text) && m.type() !== 'debug') log('console', { type: m.type(), text: text.slice(0, 300) });
});

await page.goto('/login');
// The landing page ("View in Desktop App / View in Browser") may come first.
for (let i = 0; i < 60 && !(await page.locator('#input_loginId').isVisible()); i++) {
  const viewInBrowser = page.getByText('View in Browser');
  if (await viewInBrowser.isVisible()) await viewInBrowser.click();
  await page.waitForTimeout(500);
}
await page.fill('#input_loginId', login);
await page.fill('#input_password-input', 'Password1!');
await page.keyboard.press('Enter');
await page.waitForURL((u) => !u.pathname.startsWith('/login'), { timeout: 30000 });
await page.goto(`/${team}/messages/@${peer}`);
const callButton = page.locator('#calls-join-button');
await callButton.waitFor({ timeout: 30000 });
await page.waitForTimeout(1500);
// A fresh user gets the onboarding checklist, whose overlay takes the clicks.
await page.addStyleTag({ content: '[data-cy="onboarding-task-list-overlay"], #onboardingTaskList { display: none !important; }' });
log('channel', { button: (await callButton.innerText()).trim() });
await callButton.click();
log('clicked call button');

// The call widget: wait for the mute toggle, then unmute.
const muteButton = page.locator('#voice-mute-unmute');
try {
  await muteButton.waitFor({ timeout: 30000 });
} catch (e) {
  await page.screenshot({ path: `${out}/peer-no-widget.png` });
  const buttons = await page.$$eval('button', (bs) => bs.map((b) => `${b.id} ${b.getAttribute('aria-label')} ${b.className}`));
  log('no mute button', { buttons: buttons.filter((b) => /mute|call|widget/i.test(b)) });
  throw e;
}
await page.locator('[data-testid="calls-widget-loading-overlay"]').waitFor({ state: 'hidden', timeout: 30000 });
await page.waitForTimeout(500);
// The button is labelled with what it does: "Unmute" while muted.
log('in call', { button: await muteButton.getAttribute('aria-label') });
if ((await muteButton.getAttribute('aria-label')) === 'Unmute') {
  await muteButton.click();
  await page.waitForTimeout(500);
  log('unmuted', { button: await muteButton.getAttribute('aria-label') });
}
await page.screenshot({ path: `${out}/peer-in-call.png` });

// Every 2 s: RTP stats from getStats, and the remote audio's level and
// strongest frequency from an AnalyserNode.
const samples = [];
const deadline = Date.now() + seconds * 1000;
while (Date.now() < deadline) {
  await page.waitForTimeout(2000);
  const s = await page.evaluate(async () => {
    const result = { pcs: window.__pcs.length, inbound: [], outbound: [], pair: null, remote: [] };
    for (const pc of window.__pcs) {
      result.state = pc.connectionState;
      const stats = await pc.getStats();
      stats.forEach((r) => {
        if (r.type === 'inbound-rtp' && r.kind === 'audio')
          result.inbound.push({ mid: r.mid, packets: r.packetsReceived, bytes: r.bytesReceived, level: r.audioLevel, energy: r.totalAudioEnergy, lost: r.packetsLost, jitter: r.jitter });
        if (r.type === 'outbound-rtp' && r.kind === 'audio')
          result.outbound.push({ mid: r.mid, packets: r.packetsSent, bytes: r.bytesSent });
        if (r.type === 'candidate-pair' && r.nominated && r.state === 'succeeded')
          result.pair = { rtt: r.currentRoundTripTime };
      });
    }
    if (!window.__ctx) window.__ctx = new AudioContext();
    window.__analysers = window.__analysers || new Map();
    for (const track of window.__remote) {
      if (track.kind !== 'audio') continue;
      if (!window.__analysers.has(track.id)) {
        const node = window.__ctx.createAnalyser();
        node.fftSize = 8192;
        window.__ctx.createMediaStreamSource(new MediaStream([track])).connect(node);
        window.__analysers.set(track.id, node);
      }
      const node = window.__analysers.get(track.id);
      const bins = new Float32Array(node.frequencyBinCount);
      node.getFloatFrequencyData(bins);
      const hzPerBin = window.__ctx.sampleRate / node.fftSize;
      let best = { hz: 0, db: -Infinity };
      for (let i = Math.floor(100 / hzPerBin); i < 2000 / hzPerBin; i++)
        if (bins[i] > best.db) best = { hz: i * hzPerBin, db: bins[i] };
      result.remote.push({ track: track.id, state: track.readyState, peakHz: Math.round(best.hz), peakDb: Math.round(best.db) });
    }
    return result;
  });
  samples.push(s);
  log('stats', s);
  const widget = await page.locator('#calls-widget').count();
  if (!widget && samples.length > 2) {
    log('call widget gone');
    break;
  }
}

const leave = page.locator('#calls-widget-leave-button');
if (await leave.count()) {
  await leave.click();
  log('left');
  await page.waitForTimeout(1000);
}
writeFileSync(`${out}/peer-summary.json`, JSON.stringify(samples, null, 2));
await browser.close();
log('done');
