import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { chromium } from 'playwright';

test('HTML mail keeps a light canvas in either theme and resizes after a swap', async t => {
    const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH });
    t.after(() => browser.close());
    const page = await browser.newPage({ colorScheme: 'dark' });
    const base = await readFile('templates/base.html', 'utf8');
    const detail = await readFile('templates/partials/email_detail.html', 'utf8');
    const frame = detail.match(/<iframe[\s\S]*?<\/iframe>/)[0];
    await page.route('**/*', route => route.fulfill({
        contentType: 'text/html',
        body: route.request().url().endsWith('/message')
            ? frame.replace('{{ html }}', "<div style='color:#18242a'>Hello</div><table bgcolor='white'><tr><td>News</td></tr></table>")
            : '<main id="email-detail-pane"></main>'
    }));
    await page.goto('https://example.test/');
    await page.addScriptTag({ path: 'node_modules/htmx.org/dist/htmx.min.js' });
    await page.addScriptTag({ content: base.slice(base.lastIndexOf('<script>') + 8, base.lastIndexOf('</script>')) });
    for (const dark of [true, false]) {
        await page.evaluate(async dark => {
            document.documentElement.classList.toggle('dark', dark);
            document.body.style.background = dark ? '#122' : '#fff';
            await htmx.ajax('GET', '/message', '#email-detail-pane');
        }, dark);
        const iframe = page.locator('iframe');
        await page.frameLocator('iframe').getByText('Hello').waitFor();
        const result = await iframe.evaluate(f => {
            const doc = f.contentDocument;
            return [getComputedStyle(doc.documentElement).backgroundColor,
                getComputedStyle(doc.documentElement).filter,
                getComputedStyle(doc.querySelector('div')).color, f.sandbox.contains('allow-scripts')];
        });
        assert.deepEqual(result, ['rgb(255, 255, 255)', 'none', 'rgb(24, 36, 42)', false]);
        await iframe.evaluate(f => { f.contentDocument.querySelector('div').style.height = '600px'; });
        await page.waitForFunction(() => document.querySelector('iframe').offsetHeight > 600);
    }
});
