import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { chromium } from 'playwright';

const template = async name => readFile(`templates/partials/${name}.html`, 'utf8');
const form = (await template('compose_form')).replace(/\{[%{].*?[}%]\}/g, '');
const attachment = (await template('attachment_row'))
    .replaceAll('{{ name }}', 'sample.txt').replace('{{ blob_id }}', 'blob1')
    .replace('{{ content_type }}', 'text/plain');

test('only completed uploads from this composer can be sent or saved', async t => {
    const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH });
    t.after(() => browser.close());
    const page = await browser.newPage();
    page.setDefaultTimeout(5000);
    const posts = [];
    await page.route('**/*', route => {
        const request = route.request();
        if (request.method() === 'POST') {
            posts.push([new URL(request.url()).pathname, new URLSearchParams(request.postData())]);
            return route.fulfill({ status: 204 });
        }
        return route.fulfill({ contentType: 'text/html', body: '<main id="email-detail-pane"></main>' });
    });
    await page.goto('https://example.test/');
    await page.addScriptTag({ path: 'node_modules/htmx.org/dist/htmx.min.js' });
    await page.addScriptTag({ path: 'node_modules/trix/dist/trix.umd.min.js' });
    await page.addScriptTag({ path: 'static/js/compose.js' });
    await page.evaluate(() => {
        window.uploads = [];
        window.fetch = () => new Promise(resolve => uploads.push(resolve));
    });
    async function open() {
        await page.evaluate(html => {
            const pane = document.querySelector('main');
            pane.innerHTML = html;
            htmx.process(pane);
        }, form);
        await page.fill('#to', 'user@example.test');
    }
    const upload = () => page.evaluate(() => {
        const file = new File(['sample'], 'sample.txt', { type: 'text/plain' });
        document.querySelector('trix-editor').editor.insertFile(file);
    });
    const finish = (status = 200, html = attachment) => page.evaluate(
        ([status, html]) => uploads.shift()(new Response(html, { status })), [status, html]);
    const blocked = () => page.locator('#compose-form button[hx-post]:disabled').count();
    const json = () => page.inputValue('#attachments-json');

    await open();
    await upload();
    assert.equal(await blocked(), 2);
    await page.click('[data-remove-attachment]');
    await finish();
    assert.equal(await json(), '[]');
    await upload();
    await open();
    await finish();
    assert.equal(await json(), '');
    assert.equal(await blocked(), 0);

    for (const status of [503, 200]) {
        await upload();
        await finish(status, '<div>Unexpected response</div>');
        await page.waitForSelector('[data-upload="failed"]');
        assert.equal(await blocked(), 2);
        await page.click('[data-remove-attachment]');
    }
    await upload();
    await upload();
    await finish();
    await page.waitForSelector('[data-blob-id]');
    assert.equal(await blocked(), 2);
    await page.evaluate(() => document.querySelector('#compose-form').requestSubmit());
    await page.click('[data-upload] button');
    await finish();
    assert.equal(await blocked(), 0);
    assert.deepEqual(posts, []);
    for (const path of ['/api/v1/drafts', '/api/v1/send']) {
        await Promise.all([page.waitForResponse('**' + path), page.click(`[hx-post="${path}"]`)]);
        const [url, body] = posts.shift();
        assert.equal(url, path);
        assert.deepEqual(JSON.parse(body.get('attachments_json')), [
            { blob_id: 'blob1', name: 'sample.txt', content_type: 'text/plain' }
        ]);
    }
    await page.click('[data-remove-attachment]');
    assert.equal(await json(), '[]');
});
