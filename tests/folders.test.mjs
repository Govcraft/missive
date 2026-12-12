import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { chromium } from 'playwright';

test('folder settings keep nested unread mail visible and Compose above the scroll area', async t => {
    const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH });
    t.after(() => browser.close());
    const page = await browser.newPage({ viewport: { width: 1280, height: 620 } });
    page.setDefaultTimeout(5000);
    const [base, inbox, settings, css] = await Promise.all([
        'templates/base.html', 'templates/inbox.html', 'templates/partials/settings.html', 'static/css/input.css'
    ].map(file => readFile(file, 'utf8')));
    const folder = (id, parent, unread) => `
        <li><a href="#" class="mailbox-item" data-id="${id}" data-parent="${parent}">
            <span class="folder-label"><span class="folder-path"></span><span class="folder-name">${id}</span></span>
            ${unread ? '<span class="folder-count">1</span>' : ''}
        </a></li>`;
    const rows = folder('Clients', 'inbox', false) + folder('Studio', 'Clients', false) +
        folder('Invoices', 'Studio', true) + folder('Hidden', 'Studio', false) +
        folder('Receipts', 'Studio', true) + Array.from({ length: 50 }, (_, i) => folder(i, '', false)).join('');
    const html = `<!doctype html><head>
        ${base.match(/<script>[\s\S]*?<\/script>/)[0]}
        <style>${css}</style></head><body>
        <button class="account" onclick="document.querySelector('dialog').showModal()">Settings</button>
        ${settings}
        <main class="missive-grid" style="height:450px;width:240px;display:block">
            <aside id="mailbox-pane" style="height:100%">
                <div class="mailbox-actions"><button class="compose-button">Compose</button></div>
                <div id="mailbox-list">
                    <a class="mailbox-item" data-id="inbox" data-inbox><span class="folder-name">Inbox</span></a>
                    <ul id="custom-folders" class="folders">${rows}</ul>
                </div>
            </aside>
        </main>
        ${inbox.match(/<script>[\s\S]*?<\/script>/)[0]}</body>`;
    await page.route('https://example.test/', route => route.fulfill({ contentType: 'text/html', body: html }));
    await page.goto('https://example.test/');
    const list = page.locator('#mailbox-list');
    const links = list.locator('#custom-folders a:visible');
    const headings = list.locator('h3:visible');
    const refresh = () => list.evaluate(target => document.body.dispatchEvent(
        new CustomEvent('htmx:afterSwap', { detail: { target } })
    ));
    await refresh();
    assert.equal(await links.count(), 2);
    assert.deepEqual(await headings.allTextContents(), ['Clients / Studio']);
    assert.equal(await links.first().getAttribute('title'), 'Inbox / Clients / Studio / Invoices');
    await links.first().locator('.folder-count').evaluate(el => el.remove());
    await refresh();
    assert.equal(await links.count(), 1);
    assert.deepEqual(await headings.allTextContents(), ['Clients / Studio']);
    assert.equal(await links.locator('.folder-name').textContent(), 'Receipts');
    await page.locator('.account').click();
    await page.getByText('Show all folders').click();
    await page.getByText('Done').click();
    await page.reload();
    await refresh();
    assert.equal(await links.count(), 55);
    assert.deepEqual(await headings.allTextContents(), ['Inbox']);
    const compose = page.locator('.compose-button');
    const before = await compose.boundingBox();
    assert.ok(await list.evaluate(el => { el.scrollTop = el.scrollHeight; return el.scrollTop; }));
    assert.deepEqual(await compose.boundingBox(), before);
    await page.locator('.account').click();
    await page.getByText('Unread only').click();
    await page.getByText('Done').click();
    assert.deepEqual(await headings.allTextContents(), ['Clients / Studio']);
    await links.last().locator('.folder-count').evaluate(el => el.remove());
    await refresh();
    await links.locator('.folder-count').evaluate(el => {
        el.closest('a').setAttribute('aria-current', 'page');
        el.remove();
    });
    assert.equal(await links.count(), 1);
    await links.evaluate(el => el.removeAttribute('aria-current'));
    await refresh();
    assert.equal(await links.count(), 0);
    assert.equal(await headings.count(), 0);
});
