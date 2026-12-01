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
  ['phone-landscape', 667, 375],
  ['tablet', 768, 1024],
  ['compact-desktop', 1024, 768],
  ['desktop', 1440, 1000],
  ['wide', 1920, 1080],
];

async function checkLayout(page) {
  const overflow = await page.evaluate(() => {
    const visible = (element) => element.getClientRects().length > 0;
    return [...document.querySelectorAll('html, h1, h2, pre, .header-inner, .site-nav, .hero-actions, .hero-facts, .hero-stage, .dial-station, .code-window, .command-box, .copyright')]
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
  assert.equal(await page.title(), 'ORIGIN · Clarity, by design');
  assert.equal(await page.locator('h1').count(), 1);
  const headlineLines = await page.locator('#hero-title span').evaluate((heading) => {
    const firstLine = document.createRange();
    firstLine.selectNodeContents(heading.firstChild);
    return [...firstLine.getClientRects()].filter((line) => line.width > 0).length;
  });
  assert.equal(headlineLines, 1, 'The opening phrase should stay together above the emphasis');
  await page.locator('.vector-map').scrollIntoViewIfNeeded();
  await page.evaluate(() => Promise.all([document.fonts.ready, ...[...document.images].map((img) => img.decode())]));
  assert.equal(await page.getByRole('tabpanel').locator('.example-output code').textContent(), '42');
  const footer = page.locator('.copyright');
  assert.equal(await footer.textContent(), '© 2026 Md. Rakib • made with love and passion.');
  const [viewport, copyrightBounds] = [page.viewportSize(), await footer.boundingBox()];
  assert.ok(Math.abs(copyrightBounds.x + copyrightBounds.width / 2 - viewport.width / 2) < 1);
  assert.equal(await footer.evaluate((node) => getComputedStyle(node).textAlign), 'center');
  await page.evaluate(() => window.scrollTo(0, 0));
  const header = page.locator('.site-header');
  await page.waitForFunction(() => !document.querySelector('.site-header').hasAttribute('data-docked'));
  await checkLayout(page);
  await page.screenshot({ path: path.join(screenshots, `${name}.png`), fullPage: true });
  await page.screenshot({ path: path.join(screenshots, `${name}-top.png`) });
  assert.ok(await page.locator('.hero-actions use').first().evaluate((icon) => icon.getBBox().width > 0));

  const heroTop = await page.locator('.hero').evaluate((hero) => hero.getBoundingClientRect().top);
  await page.evaluate(() => window.scrollTo(0, 240));
  await header.locator('xpath=self::*[@data-docked]').waitFor();
  assert.ok(Math.abs((await header.boundingBox()).y) < 1);
  assert.ok(await page.locator('.hero').evaluate((hero) => hero.getBoundingClientRect().top) < heroTop - 200);
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.waitForFunction(() => !document.querySelector('.site-header').hasAttribute('data-docked'));

  const menu = page.locator('.menu-toggle');
  const nav = page.getByRole('navigation', { name: 'Main navigation' });
  if (width <= 700) {
    assert.equal(await menu.isVisible(), true);
    assert.ok((await menu.boundingBox()).height >= 44);
    assert.equal(await nav.isVisible(), false);
    await menu.tap();
    assert.equal(await menu.getAttribute('aria-expanded'), 'true');
    assert.equal(await menu.textContent().then((value) => value.trim()), 'Close menu');
    assert.equal(await nav.getByRole('link', { name: 'GitHub' }).isVisible(), true);
    await menu.focus();
    await page.keyboard.press('Tab');
    assert.equal(await nav.getByRole('link', { name: 'Language' }).evaluate((link) => link === document.activeElement), true);
    await checkLayout(page);
    await page.keyboard.press('Escape');
    assert.equal(await menu.getAttribute('aria-expanded'), 'false');
    assert.equal(await menu.evaluate((node) => node === document.activeElement), true);
    await menu.tap();
    await page.getByRole('link', { name: 'ORIGIN home' }).tap();
    assert.equal(await menu.getAttribute('aria-expanded'), 'false');
    await menu.tap();
    await nav.getByRole('link', { name: 'Language' }).tap();
    assert.equal(new URL(page.url()).hash, '#language');
    assert.equal(await nav.isVisible(), false);
  } else {
    assert.equal(await menu.isVisible(), false);
    assert.equal(await nav.isVisible(), true);
    await nav.getByRole('link', { name: 'Checked edits' }).click();
    assert.equal(new URL(page.url()).hash, '#workflow');
  }
  const activeSection = width <= 700 ? '#language' : '#workflow';
  await page.waitForFunction((section) =>
    document.querySelector('.site-nav [aria-current="location"]')?.hash === section, activeSection);
  const anchorTop = await page.locator(activeSection).evaluate((target) => target.getBoundingClientRect().top);
  assert.ok(anchorTop >= (await header.boundingBox()).height);
  await page.screenshot({ path: path.join(screenshots, `${name}-docked.png`) });
  if (width <= 700) {
    const scrollBeforeMenu = await page.evaluate(() => window.scrollY);
    const bounds = await menu.boundingBox();
    await page.touchscreen.tap(bounds.x + bounds.width / 2, bounds.y + bounds.height / 2);
    assert.equal(await nav.isVisible(), true);
    assert.ok(Math.abs(await page.evaluate(() => window.scrollY) - scrollBeforeMenu) < 2);
    assert.equal(await nav.getByRole('link', { name: 'Language' }).getAttribute('aria-current'), 'location');
    if (name === 'phone' || name === 'phone-landscape') {
      await page.screenshot({ path: path.join(screenshots, `${name}-menu.png`) });
    }
    await page.keyboard.press('Escape');
  }

  await page.getByRole('link', { name: 'See the code' }).click();
  assert.equal(new URL(page.url()).hash, '#examples');
  const examples = page.getByRole('tablist', { name: 'ORIGIN code examples' });
  assert.equal(await examples.getAttribute('aria-orientation'), 'vertical');
  const nextExample = page.getByRole('button', { name: 'Next code example' });
  const dial = page.locator('[data-dial]');
  const position = page.locator('.dial-position');
  if (touch) await nextExample.tap();
  else await nextExample.click();
  assert.equal(await dial.getAttribute('data-position'), '1');
  assert.equal(await position.textContent(), 'Records');
  assert.equal(await page.getByRole('tabpanel').locator('.example-output code').textContent(), '250');
  await nextExample.focus();
  await page.keyboard.press('Enter');
  assert.equal(await dial.getAttribute('data-position'), '2');
  assert.equal(await position.textContent(), 'Modules');
  assert.equal(await page.getByRole('tabpanel').locator('.example-output code').textContent(), '1000');
  await page.keyboard.press('Space');
  assert.equal(await dial.getAttribute('data-position'), '0');
  assert.equal(await position.textContent(), 'Function');
  assert.equal(await page.getByRole('tabpanel').locator('.example-output code').textContent(), '42');
  const records = page.getByRole('tab', { name: 'Records' });
  if (touch) await records.tap();
  else await records.click();
  assert.equal(await page.getByRole('tabpanel').locator('.example-output code').textContent(), '250');
  await records.focus();
  await page.keyboard.press('ArrowDown');
  assert.equal(await dial.getAttribute('data-position'), '2');
  assert.equal(await page.getByRole('tab', { name: 'Modules' }).getAttribute('aria-selected'), 'true');
  await page.keyboard.press('ArrowUp');
  assert.equal(await page.getByRole('tab', { name: 'Records' }).getAttribute('aria-selected'), 'true');
  await page.keyboard.press('End');
  assert.equal(await page.getByRole('tabpanel').locator('.example-output code').textContent(), '1000');
  const copy = page.getByRole('button', { name: 'Copy selected code' });
  if (touch) await copy.tap();
  else await copy.click();
  await page.getByRole('status').filter({ hasText: 'Copied to clipboard.' }).waitFor();
  assert.equal(await copy.locator('.copy-confirmation').isVisible(), true);
  const clipboard = await page.evaluate(() => navigator.clipboard.readText());
  assert.equal(clipboard.replace(/\r\n/g, '\n'), await page.locator('#code-modules').textContent());
  await checkLayout(page);

  await page.getByRole('link', { name: 'Try the rename commands' }).click();
  assert.equal(await page.locator('#rename-commands').evaluate((detail) => detail.open), true);
  for (const [label, id] of [
    ['Copy install commands', '#install-command'],
    ['Copy project commands', '#init-command'],
    ['Copy check, run and test commands', '#run-command'],
    ['Copy rename planning command', '#plan-command'],
    ['Copy reviewed apply commands', '#apply-command'],
  ]) {
    const button = page.getByRole('button', { name: label });
    if (touch) await button.tap();
    else await button.click();
    const expected = await page.locator(id).textContent();
    await page.waitForFunction(async (text) => (await navigator.clipboard.readText()).replace(/\r\n/g, '\n') === text, expected);
  }
  const renameToggle = page.getByText('Try the two-file rename', { exact: true });
  if (touch) await renameToggle.tap();
  else await renameToggle.click();
  assert.equal(await page.locator('#rename-commands').evaluate((detail) => detail.open), false);
  await page.getByRole('link', { name: 'ORIGIN, back to top' }).click();
  await page.waitForFunction(() => window.scrollY === 0 && !document.querySelector('.site-header').hasAttribute('data-docked'));
  await checkLayout(page);
  assert.equal(await page.locator('meta[property="og:image:width"]').getAttribute('content'), '1200');
  assert.equal(await page.locator('meta[property="og:image:height"]').getAttribute('content'), '630');
  assert.deepEqual(errors, []);
  await context.close();
  console.log(`${name}: ${width}×${height} layout, sticky navigation, dial, tabs, clipboard and rename guide passed`);
}

async function checkBrand(browser) {
  const page = await browser.newPage();
  await page.goto(base.href);
  const logo = await page.locator('.site-header .brand img').getAttribute('src');
  assert.equal(await page.locator('.site-footer .brand img').getAttribute('src'), logo);
  assert.equal(await page.locator('link[rel=icon][type="image/svg+xml"]').getAttribute('href'), logo);
  const rasterIcon = await page.locator('link[rel=icon][type="image/png"]').getAttribute('href');
  const icon = await page.evaluate(async (src) => {
    const image = new Image();
    image.src = src;
    await image.decode();
    const canvas = document.createElement('canvas');
    canvas.width = image.width;
    canvas.height = image.height;
    const ctx = canvas.getContext('2d');
    ctx.drawImage(image, 0, 0);
    const alpha = (x, y) => ctx.getImageData(x, y, 1, 1).data[3];
    return [image.width, image.height, alpha(0, 0), alpha(63, 0), alpha(0, 63), alpha(63, 63)];
  }, rasterIcon);
  assert.deepEqual(icon, [64, 64, 0, 0, 0, 0]);
  const socialURL = await page.locator('meta[property="og:image"]').getAttribute('content');
  assert.equal(await page.locator('meta[name="twitter:image"]').getAttribute('content'), socialURL);
  const canonical = await page.locator('link[rel="canonical"]').getAttribute('href');
  assert.equal(new URL(socialURL).origin, new URL(canonical).origin);
  assert.equal(new URL(socialURL).pathname, '/assets/social-card.jpg');
  const card = await page.evaluate(async (src) => {
    const image = new Image();
    image.src = src;
    await image.decode();
    return [image.width, image.height];
  }, new URL('assets/social-card.jpg', base).href);
  assert.deepEqual(card, [1200, 630]);
  await page.close();
  console.log('Shared SVG mark, transparent raster favicon and 1200×630 card passed');
}

async function main() {
  await fs.mkdir(screenshots, { recursive: true });
  const browser = await chromium.launch({ executablePath: process.env.ORIGIN_CHROMIUM_PATH || undefined });
  try {
    const renderCardOnly = process.argv.includes('--render-card-only');
    if (renderCardOnly || process.argv.includes('--render-card')) {
      const card = await browser.newPage({ viewport: { width: 1200, height: 630 }, deviceScaleFactor: 1 });
      const response = await card.goto(new URL('design/social-card.html', base).href, { waitUntil: 'networkidle' });
      assert.equal(response.status(), 200);
      await card.evaluate(() => Promise.all([document.fonts.ready, ...[...document.images].map((img) => img.decode())]));
      await card.screenshot({ path: path.join(__dirname, '../assets/social-card.jpg'), type: 'jpeg', quality: 93 });
      await card.close();
      console.log('Rendered 1200×630 social card');
    }
    if (renderCardOnly) return;
    for (const size of dimensions) await checkViewport(browser, size);
    await checkBrand(browser);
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
