import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { chromium } from 'playwright';

test('bulk actions only target the remaining selection in this mailbox', async t => {
    const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH });
    t.after(() => browser.close());
    const page = await browser.newPage();
    const bar = await readFile('templates/partials/bulk_actions_bar.html', 'utf8');
    await page.setContent(`${bar}
        <input id="search-input"><div id="selection-notice"></div><input id="active-mailbox-id" value="inbox">
        <div id="email-list-pane">
            <input type="checkbox" checked class="bulk-checkbox" value="first">
            <input type="checkbox" checked class="bulk-checkbox" value="second">
        </div>`);
    await page.addScriptTag({ path: 'static/js/selection.js' });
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
    const bar = await readFile('templates/partials/bulk_actions_bar.html', 'utf8');
    const submissions = [];
    await page.route('**/*', route => {
        const req = route.request();
        if (req.method() === 'POST') {
            submissions.push(Object.fromEntries(new URLSearchParams(req.postData())));
            return route.fulfill({ status: 204 });
        }
        return route.fulfill({ contentType: 'text/html', body: `
            <input id="search-input"><div id="selection-notice"></div><input id="active-mailbox-id" value="inbox">
            <input type="checkbox" class="bulk-checkbox" value="one" checked>
            <input type="checkbox" class="bulk-checkbox" value="two">
            <div id="email-detail-pane"></div>${bar}` });
    });
    await page.goto('https://example.test/');
    await page.addScriptTag({ path: 'static/js/selection.js' });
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

async function selectionHeader() {
    const template = await readFile('templates/partials/email_list.html', 'utf8');
    return template.match(/<div class="selection-line">[\s\S]*?<\/div>/)[0]
        .replace('{{ mailbox_id }}', 'inbox')
        .replace(/data-search="[^"]*"/, 'data-search="a &amp; b"')
        .replace(/\{% if let[\s\S]*<\/div>/, '<span>50 messages</span></div>');
}

test('Select all and the count stay pinned across message pages', async t => {
    const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH });
    t.after(() => browser.close());
    const page = await browser.newPage();
    const css = await readFile('static/css/input.css', 'utf8');
    const controls = await selectionHeader();
    const rows = '<li class="email-row" style="height:72px"><a href="#">Message</a></li>'.repeat(10);
    const batch = controls + `<ul class="messages">${rows}</ul>`;
    for (const width of [320, 390, 1440]) {
        await page.setViewportSize({ width, height: 600 });
        await page.setContent(`<style>${css}</style>
            <div id="email-list-pane" style="height:300px;overflow:auto">${batch}${batch}</div>`);
        const list = page.locator('#email-list-pane');
        const header = list.locator('.selection-line:visible');
        assert.equal(await header.count(), 1);
        const checkbox = header.locator('.select-all');
        const count = header.locator('span');
        const unread = header.getByRole('button', { name: 'Select unread' });
        await unread.click({ trial: true });
        const positions = async () => [(await checkbox.boundingBox()).y, (await unread.boundingBox()).y, (await count.boundingBox()).y];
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

async function unreadList(t, respond) {
    const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH });
    t.after(() => browser.close());
    const page = await browser.newPage({ viewport: { width: 320, height: 568 } });
    page.setDefaultTimeout(4000);
    const bar = await readFile('templates/partials/bulk_actions_bar.html', 'utf8');
    const header = await selectionHeader();
    const rows = ids => '<ul class="messages">' + ids.map(id =>
        '<li><input type="checkbox" class="bulk-checkbox" value="' + id +
        '" onchange="document.body.dispatchEvent(new Event(\'bulkSelectionChanged\'))"></li>').join('') + '</ul>';
    await page.route('https://example.test/', route => route.fulfill({ contentType: 'text/html', body: `
        <input id="active-mailbox-id" value="inbox">
        <input id="search-input" value="a &amp; b"><div id="selection-notice"></div>
        <div id="email-list-pane">${header}${rows(['read', 'one'])}
            <button hx-get="/next" hx-swap="outerHTML">Next</button>
        </div>
        <div id="email-detail-pane"></div>${bar}` }));
    await page.route('**/next', route => route.fulfill({ contentType: 'text/html', body: rows(['two', 'new']) }));
    await page.route('**/api/v1/emails/unread-ids?*', respond);
    await page.goto('https://example.test/');
    await page.addScriptTag({ path: 'static/js/selection.js' });
    await page.addScriptTag({ path: 'node_modules/htmx.org/dist/htmx.min.js' });
    return page;
}

test('Select unread replaces a selection, follows pagination and submits unseen IDs in the search', async t => {
    const page = await unreadList(t, route => route.fulfill({ json: ['one', 'two', 'three'] }));
    const checked = id => page.locator('.bulk-checkbox[value="' + id + '"]');
    await checked('read').check();
    const query = page.waitForRequest('**/api/v1/emails/unread-ids?*');
    await page.getByRole('button', { name: 'Select unread' }).click();
    assert.deepEqual(Object.fromEntries(new URL((await query).url()).searchParams), { mailbox_id: 'inbox', search: 'a & b' });
    await page.getByText('3 selected · 2 not loaded').waitFor();
    assert.equal(await checked('read').isChecked(), false);
    await checked('one').uncheck();
    await page.getByText('Next').click();
    await page.getByText('2 selected · 1 not loaded').waitFor();
    assert.equal(await checked('two').isChecked(), true);
    assert.equal(await checked('new').isChecked(), false);
    assert.equal(await checked('one').isChecked(), false);
    await page.route('**/api/v1/emails/bulk', route => route.fulfill({
        headers: { 'HX-Trigger-After-Swap': 'bulkActionCompleted' }, body: 'Done'
    }));
    const request = page.waitForRequest('**/api/v1/emails/bulk');
    await page.getByRole('button', { name: 'Mark read' }).click();
    assert.deepEqual(Object.fromEntries(new URLSearchParams((await request).postData())),
        { mailbox_id: 'inbox', email_ids: 'two,three', action: 'read' });
    await page.waitForFunction(() => !document.getElementById('bulk-email-ids').value);
    assert.equal(await page.locator('.bulk-checkbox:checked').count(), 0);
});

test('Unread selection can be entirely offscreen and clears on replacement, new search or manual reset', async t => {
    const page = await unreadList(t, route => route.fulfill({ json: ['three'] }));
    for (const reset of ['clear', 'replace', 'all', 'search']) {
        await page.getByRole('button', { name: 'Select unread' }).click();
        await page.getByText('1 selected · 1 not loaded').waitFor();
        assert.equal(await page.locator('.bulk-checkbox:checked').count(), 0);
        if (reset === 'clear') await page.getByText('Clear selection').click();
        if (reset === 'replace') await page.evaluate(() => {
            const target = document.querySelector('#email-list-pane');
            target.dispatchEvent(new CustomEvent('htmx:afterSwap', { bubbles: true, detail: { target } }));
        });
        if (reset === 'all') {
            await page.locator('.select-all').click();
            assert.equal(await page.inputValue('#bulk-email-ids'), 'read,one');
            await page.locator('.select-all').click();
        }
        if (reset === 'search') await page.fill('#search-input', 'new query');
        assert.equal(await page.inputValue('#bulk-email-ids'), '');
    }
});

test('Empty, failed and superseded unread queries never leave actionable IDs', async t => {
    let finish;
    const pending = new Promise(resolve => { finish = resolve; });
    let n = 0;
    const page = await unreadList(t, async route => {
        if (++n === 1) return route.fulfill({ json: [] });
        if (n === 2) return route.fulfill({ status: 502 });
        await pending;
        return route.fulfill({ json: ['one'] });
    });
    const select = page.getByRole('button', { name: 'Select unread' });
    await select.click();
    await page.getByText('No unread messages in these results.').waitFor();
    await select.click();
    await page.getByText('Could not select unread messages. Try again.').waitFor();
    await select.click();
    await page.getByText('Selecting…').waitFor();
    await page.fill('#search-input', 'new query');
    finish();
    await select.waitFor();
    assert.equal(await page.inputValue('#bulk-email-ids'), '');
});
