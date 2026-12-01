/* Browser QA for the static files served in production. */
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');
const { chromium } = require('playwright');

const base = new URL(process.env.ORIGIN_SITE_URL || 'http://127.0.0.1:4173/');
const screenshots = path.join(__dirname, '../../artifacts/website-qa');
const dimensions = [
  ['narrow', 320, 720],
  ['phone', 390, 844],
  ['tablet', 768, 1024],
  ['desktop', 1440, 1000],
];

async function checkLayout(page) {
  const overflow = await page.evaluate(() => {
    const visible = (element) => element.getClientRects().length > 0;
    return [...document.querySelectorAll('html, h1, h2, pre, .site-nav, .hero-actions')]
      .filter(visible)
      .filter((element) => element.scrollWidth > element.clientWidth + 1)
      .map((element) => `${element.localName}.${element.className}: ${element.scrollWidth}/${element.clientWidth}`);
  });
  assert.deepEqual(overflow, []);
}

async function checkViewport(browser, [name, width, height]) {
  const touch = width < 800;
  const context = await browser.newContext({ viewport: { width, height }, hasTouch: touch, reducedMotion: 'reduce' });
  await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: base.origin });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('response', (response) => {
    if (response.url().startsWith(base.origin) && response.status() >= 400) errors.push(`${response.status()} ${response.url()}`);
  });
  const response = await page.goto(base.href, { waitUntil: 'networkidle' });
  assert.equal(response.status(), 200);
  assert.match(await page.title(), /^ORIGIN/);
  assert.equal(await page.locator('h1').count(), 1);
  await page.locator('.vector-map').scrollIntoViewIfNeeded();
  await page.evaluate(() => Promise.all([...document.images].map((img) => img.decode())));
  await page.evaluate(() => window.scrollTo(0, 0));
  await checkLayout(page);
  await page.screenshot({ path: path.join(screenshots, `${name}.png`), fullPage: true });
  await page.screenshot({ path: path.join(screenshots, `${name}-top.png`) });

  if (width <= 700) {
    const menu = page.getByRole('button', { name: 'Menu' });
    const nav = page.getByRole('navigation', { name: 'Main navigation' });
    await menu.tap();
    assert.equal(await menu.getAttribute('aria-expanded'), 'true');
    await checkLayout(page);
    if (name === 'phone') await page.screenshot({ path: path.join(screenshots, 'phone-menu.png') });
    await page.keyboard.press('Escape');
    assert.equal(await menu.getAttribute('aria-expanded'), 'false');
    await menu.tap();
    await nav.getByRole('link', { name: 'Language' }).tap();
    assert.equal(new URL(page.url()).hash, '#language');
    assert.equal(await nav.isVisible(), false);
  }

  const records = page.getByRole('tab', { name: 'Records' });
  if (touch) await records.tap();
  else await records.click();
  assert.equal(await page.getByRole('tabpanel').locator('.example-output code').textContent(), '250');
  await records.focus();
  await page.keyboard.press('ArrowRight');
  assert.equal(await page.getByRole('tabpanel').locator('.example-output code').textContent(), '1000');
  const copy = page.getByRole('button', { name: 'Copy selected code' });
  if (touch) await copy.tap();
  else await copy.click();
  await page.getByRole('status').filter({ hasText: 'Copied to clipboard.' }).waitFor();
  const clipboard = await page.evaluate(() => navigator.clipboard.readText());
  assert.equal(clipboard.replace(/\r\n/g, '\n'), await page.locator('#code-modules').textContent());
  await checkLayout(page);

  await page.getByRole('link', { name: 'Try the rename commands' }).click();
  assert.equal(await page.locator('#rename-commands').evaluate((detail) => detail.open), true);
  await checkLayout(page);
  assert.equal(await page.locator('meta[property="og:image:width"]').getAttribute('content'), '1200');
  assert.equal(await page.locator('meta[property="og:image:height"]').getAttribute('content'), '630');
  assert.deepEqual(errors, []);
  await context.close();
  console.log(`${name}: ${width}×${height} layout, assets, navigation, tabs, clipboard and rename guide passed`);
}

async function main() {
  await fs.mkdir(screenshots, { recursive: true });
  const browser = await chromium.launch({ executablePath: process.env.ORIGIN_CHROMIUM_PATH || undefined });
  try {
    if (process.argv.includes('--render-card')) {
      const card = await browser.newPage({ viewport: { width: 1200, height: 630 }, deviceScaleFactor: 1 });
      const response = await card.goto(new URL('design/social-card.html', base).href, { waitUntil: 'networkidle' });
      assert.equal(response.status(), 200);
      await card.evaluate(() => Promise.all([...document.images].map((img) => img.decode())));
      await card.screenshot({ path: path.join(__dirname, '../assets/social-card.jpg'), type: 'jpeg', quality: 93 });
      await card.close();
      console.log('Rendered 1200×630 social card');
    }
    for (const size of dimensions) await checkViewport(browser, size);
    const noScript = await browser.newContext({ javaScriptEnabled: false, viewport: { width: 390, height: 844 } });
    const page = await noScript.newPage();
    await page.goto(base.href);
    assert.equal(await page.getByRole('link', { name: 'Quickstart', exact: true }).isVisible(), true);
    assert.equal(await page.locator('#code-hello').isVisible(), true);
    assert.equal(await page.locator('#install-command').isVisible(), true);
    await noScript.close();
    console.log('Core navigation, example and install instructions are visible without scripts');
  } finally {
    await browser.close();
  }
}

main().catch((error) => { console.error(error); process.exitCode = 1; });
