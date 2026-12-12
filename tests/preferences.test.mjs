import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { chromium } from 'playwright';

test('inline icons have a coordinate system even when displayed below 24px', async () => {
    for (const path of ['login', 'partials/app_nav', 'partials/settings']) {
        const html = await readFile('templates/' + path + '.html', 'utf8');
        for (const [svg] of html.matchAll(/<svg\b[^>]*class="icon"[^>]*>\s*<(?!use\b)/g)) {
            assert.match(svg, /viewBox="0 0 24 24"/, path);
        }
    }
});

test('appearance and notifications work from Settings and persist after reload', async t => {
    const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH });
    t.after(() => browser.close());
    const page = await browser.newPage({ colorScheme: 'light' });
    page.setDefaultTimeout(3000);
    const [base, settings, nav] = await Promise.all(['base', 'partials/settings', 'partials/app_nav']
        .map(name => readFile('templates/' + name + '.html', 'utf8')));
    assert.ok(!nav.includes('theme_button'));
    await page.route('https://example.test/', route => route.fulfill({ contentType: 'text/html',
        body: base.match(/<script>[\s\S]*?<\/script>/)[0] +
            '<button class="account" onclick="document.querySelector(\'dialog\').showModal()">Settings</button>' + settings
    }));
    await page.context().grantPermissions(['notifications']);
    await page.goto('https://example.test/');
    await page.locator('.account').click();
    const alerts = page.getByRole('checkbox', { name: 'New mail alerts' });
    assert.equal(await alerts.isChecked(), true);
    await alerts.uncheck();
    await page.getByLabel('Dark', { exact: true }).check();
    await page.reload();
    await page.locator('.account').click();
    assert.equal(await alerts.isChecked(), false);
    assert.equal(await page.evaluate(() => notificationsEnabled()), false);
    assert.equal(await page.locator('html').getAttribute('class'), 'dark');
    await alerts.check();
    assert.equal(await page.evaluate(() => notificationsEnabled()), true);
    await page.getByLabel('System').check();
    assert.equal(await page.evaluate(() => document.documentElement.classList.contains('dark')), false);
    await page.evaluate(() => {
        Object.defineProperty(Notification, 'permission', { value: 'denied' });
        syncNotifications();
    });
    assert.equal(await alerts.isDisabled(), true);
    assert.equal(await alerts.isChecked(), false);
    assert.match(await page.locator('#notification-help').innerText(), /site settings/);
});
