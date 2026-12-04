import { chromium } from '@playwright/test';
const base = process.env.E2E_BASE_URL || 'http://127.0.0.1:3001';
const browser = await chromium.launch();
const context = await browser.newContext({ viewport: { width: 1366, height: 768 } });
await context.addInitScript(() => {
  window.__lcp = 0; window.__cls = 0; window.__sources = [];
  new PerformanceObserver((l) => { for (const e of l.getEntries()) window.__lcp = Math.max(window.__lcp, e.startTime); }).observe({ type: 'largest-contentful-paint', buffered: true });
  new PerformanceObserver((l) => { for (const e of l.getEntries()) if (!e.hadRecentInput) { window.__cls += e.value; window.__sources.push({ v: e.value, src: e.sources.map(s => (s.node && s.node.className) || '?') }); } }).observe({ type: 'layout-shift', buffered: true });
});
const page = await context.newPage();
for (const path of ['/', '/blocks']) {
  await page.goto(base + path, { waitUntil: 'networkidle' });
  await page.waitForTimeout(2500);
  const m = await page.evaluate(() => ({ lcp: window.__lcp, cls: window.__cls, sources: window.__sources }));
  console.log(JSON.stringify({ path, ...m }));
}
await browser.close();
