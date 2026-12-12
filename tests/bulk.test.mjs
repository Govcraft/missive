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
