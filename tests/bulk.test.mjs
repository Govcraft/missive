import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { chromium } from 'playwright';

test('bulk actions only target the remaining selection in this mailbox', async t => {
    const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH });
    t.after(() => browser.close());
    const page = await browser.newPage();
    const base = await readFile('templates/base.html', 'utf8');
    const bar = await readFile('templates/partials/bulk_actions_bar.html', 'utf8');
    await page.setContent(`${bar}
        <input id="active-mailbox-id" value="inbox">
        <div id="email-list-pane">
            <input type="checkbox" checked class="bulk-checkbox" value="first">
            <input type="checkbox" checked class="bulk-checkbox" value="second">
        </div>`);
    await page.addScriptTag({ content: base.slice(base.lastIndexOf('<script>') + 8, base.lastIndexOf('</script>')) });
    const selection = () => page.evaluate(() => {
        document.body.dispatchEvent(new Event('bulkSelectionChanged'));
        return document.getElementById('bulk-email-ids').value;
    });
    assert.equal(await selection(), 'first,second');
    await page.locator('.bulk-checkbox').first().evaluate(row => row.remove());
    assert.equal(await selection(), 'second');
    assert.equal(await page.inputValue('#bulk-mailbox-id'), 'inbox');
    await page.evaluate(() => {
        const target = document.querySelector('#email-list-pane');
        target.replaceChildren();
        document.body.dispatchEvent(new CustomEvent('htmx:afterSwap', { detail: { target } }));
    });
    assert.equal(await page.inputValue('#bulk-email-ids'), '');
    assert.equal(await page.inputValue('#bulk-mailbox-id'), '');
});

test('the selection toolbar sends the selected IDs and can clear without a request', async t => {
    const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH });
    t.after(() => browser.close());
    const page = await browser.newPage({ viewport: { width: 320, height: 568 } });
    page.setDefaultTimeout(5000);
    const base = await readFile('templates/base.html', 'utf8');
    const bar = await readFile('templates/partials/bulk_actions_bar.html', 'utf8');
    const submissions = [];
    await page.route('**/*', route => {
        const req = route.request();
        if (req.method() === 'POST') {
            submissions.push(Object.fromEntries(new URLSearchParams(req.postData())));
            return route.fulfill({ status: 204 });
        }
        return route.fulfill({ contentType: 'text/html', body: `
            <input id="active-mailbox-id" value="inbox">
            <input type="checkbox" class="bulk-checkbox" value="one" checked>
            <input type="checkbox" class="bulk-checkbox" value="two">
            <div id="email-detail-pane"></div>${bar}` });
    });
    await page.goto('https://example.test/');
    await page.addScriptTag({ content: base.slice(base.lastIndexOf('<script>') + 8, base.lastIndexOf('</script>')) });
    await page.addScriptTag({ path: 'node_modules/htmx.org/dist/htmx.min.js' });
    await page.evaluate(() => document.body.dispatchEvent(new Event('bulkSelectionChanged')));
    await Promise.all([
        page.waitForResponse('**/api/v1/emails/bulk'),
        page.getByRole('button', { name: 'Mark read' }).click()
    ]);
    await page.getByText('Clear selection').click();
    assert.equal(await page.locator('.bulk-checkbox:checked').count(), 0);
    assert.equal(await page.inputValue('#bulk-email-ids'), '');
    assert.deepEqual(submissions, [{ mailbox_id: 'inbox', email_ids: 'one', action: 'read' }]);
});

test('Select all and the count stay pinned across message pages', async t => {
    const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH });
    t.after(() => browser.close());
    const page = await browser.newPage();
    const css = await readFile('static/css/input.css', 'utf8');
    const template = await readFile('templates/partials/email_list.html', 'utf8');
    const controls = template.match(/<div class="selection-line">[\s\S]*?<\/div>/)[0]
        .replace(/\{% if let[\s\S]*<\/div>/, '<span>20 messages</span></div>');
    const rows = '<li class="email-row" style="height:72px"><a href="#">Message</a></li>'.repeat(10);
    const batch = controls + `<ul class="messages">${rows}</ul>`;
    for (const width of [390, 1440]) {
        await page.setViewportSize({ width, height: 600 });
        await page.setContent(`<style>${css}</style>
            <div id="email-list-pane" style="height:300px;overflow:auto">${batch}${batch}</div>`);
        const list = page.locator('#email-list-pane');
        const header = list.locator('.selection-line:visible');
        assert.equal(await header.count(), 1);
        const checkbox = header.locator('.select-all');
        const count = header.locator('span');
        const positions = async () => [(await checkbox.boundingBox()).y, (await count.boundingBox()).y];
        const before = await positions();
        assert.ok(await list.evaluate(el => { el.scrollTop = el.scrollHeight; return el.scrollTop; }));
        assert.deepEqual(await positions(), before);
        await checkbox.check({ trial: true });
        const row = list.locator('.email-row').nth(1);
        await row.evaluate(el => el.scrollIntoView({ block: 'nearest' }));
        const box = await header.boundingBox();
        assert.ok((await row.boundingBox()).y >= box.y + box.height - 1);
    }
});
