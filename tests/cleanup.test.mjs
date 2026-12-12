import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { chromium } from 'playwright';

async function mailbox(t, role, preview) {
    const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH });
    t.after(() => browser.close());
    const page = await browser.newPage({ viewport: { width: 320, height: 568 } });
    page.setDefaultTimeout(3500);
    const [inbox, dialog, bar] = await Promise.all(['inbox', 'partials/cleanup_dialog', 'partials/bulk_actions_bar']
        .map(name => readFile('templates/' + name + '.html', 'utf8')));
    const empty = inbox.match(/<button type="button" id="empty-folder"[\s\S]*?<\/button>/)[0];
    const submissions = [];
    const errors = [];
    page.on('pageerror', e => errors.push(e.message));
    t.after(() => assert.deepEqual(errors, []));
    await page.route('https://example.test/', route => route.fulfill({ contentType: 'text/html', body: `
        <div id="mailbox-list"><a class="mailbox-item" data-role="${role}" data-id="m" aria-current="page">
            <span class="folder-name">${role === 'trash' ? 'Trash' : 'Junk'}</span></a></div>
        <input id="active-mailbox-id" value="m"><input id="search-input">${empty}
        <div id="selection-notice"></div>
        <div id="email-list-pane"><button class="select-unread" data-mailbox="m" data-search=""></button>
            <div class="email-row"><input type="checkbox" class="bulk-checkbox" value="first"></div></div>
        <div id="email-detail-pane"></div>${bar}${dialog}` }));
    await page.route('**/api/v1/mailboxes/empty-preview?mailbox_id=m', route => route.fulfill({ json: preview }));
    await page.route('**/api/v1/emails/bulk', route => {
        submissions.push(Object.fromEntries(new URLSearchParams(route.request().postData())));
        return route.fulfill({ headers: { 'HX-Trigger-After-Swap': 'bulkActionCompleted' }, body: 'Done' });
    });
    await page.goto('https://example.test/');
    for (const path of ['node_modules/htmx.org/dist/htmx.min.js', 'static/js/selection.js', 'static/js/folder-actions.js']) {
        await page.addScriptTag({ path });
    }
    await page.evaluate(() => syncSelection());
    return { page, submissions, empty: page.locator('#empty-folder'), submit: page.locator('dialog [type=submit]') };
}

for (const role of ['junk', 'trash']) {
    test('Empty ' + role + ' requires confirmation and uses the exact preview across pages', async t => {
        const { page, empty, submit, submissions } = await mailbox(t, role, { role, ids: ['first', 'unloaded'] });
        await empty.click();
        await page.getByText(/2 messages/).waitFor();
        assert.equal(await page.evaluate(() => document.activeElement.textContent.trim()), 'Cancel');
        await page.keyboard.press('Escape');
        await page.locator('dialog').waitFor({ state: 'hidden' });
        assert.equal(submissions.length, 0);
        await empty.click();
        await page.getByText(/2 messages/).waitFor();
        assert.equal(await submit.innerText(), role === 'trash' ? 'Delete permanently' : 'Move to Trash');
        await page.evaluate(() => {
            document.querySelector('#email-list-pane').insertAdjacentHTML('beforeend',
                '<div class="email-row"><input class="bulk-checkbox" value="new"></div>');
        });
        await submit.click();
        await page.locator('dialog').waitFor({ state: 'hidden' });
        assert.deepEqual(submissions, [{ action: 'empty-' + role, mailbox_id: 'm', email_ids: 'first,unloaded' }]);
    });
}

test('Empty stays unavailable in a custom folder named Junk, during search and with selected rows', async t => {
    const { page, empty, submissions } = await mailbox(t, '', {});
    assert.equal(await empty.isVisible(), false);
    await page.evaluate(() => {
        document.querySelector('.mailbox-item').dataset.role = 'junk';
        selectLoaded(true);
    });
    assert.equal(await empty.isVisible(), false);
    await page.evaluate(() => clearSelection());
    assert.equal(await empty.isVisible(), true);
    await page.fill('#search-input', 'receipt');
    assert.equal(await empty.isVisible(), false);
    assert.equal(submissions.length, 0);
});

test('A different server role blocks cleanup, even for a folder with the expected name', async t => {
    const { page, empty, submit, submissions } = await mailbox(t, 'junk', { role: 'trash', ids: ['first'] });
    await empty.click();
    await page.getByText(/Could not check this folder/).waitFor();
    assert.equal(await submit.isEnabled(), false);
    await page.getByRole('button', { name: 'Cancel' }).click();
    assert.equal(submissions.length, 0);
});
