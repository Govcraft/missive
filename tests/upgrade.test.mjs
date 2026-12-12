import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';

test('page and offline styles bypass the previous service worker cache on first load', async () => {
    const worker = await readFile('static/sw.js', 'utf8');
    const version = worker.match(/CACHE_NAME = 'missive-v(\d+)'/)[1];
    // The previous worker still handles the first navigation after an upgrade.
    const stylesheet = `/static/css/app.css?v=${version}`;
    assert.ok(worker.includes(`'${stylesheet}'`));
    for (const file of ['templates/base.html', 'static/offline.html']) {
        const html = await readFile(file, 'utf8');
        assert.ok(html.includes(`href="${stylesheet}"`), file);
    }
});
