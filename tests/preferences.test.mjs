import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';

test('inline icons have a coordinate system even when displayed below 24px', async () => {
    for (const path of ['login', 'partials/app_nav', 'partials/settings']) {
        const html = await readFile('templates/' + path + '.html', 'utf8');
        for (const [svg] of html.matchAll(/<svg\b[^>]*class="icon"[^>]*>\s*<(?!use\b)/g)) {
            assert.match(svg, /viewBox="0 0 24 24"/, path);
        }
    }
});
