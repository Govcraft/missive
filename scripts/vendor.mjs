import { copyFile, mkdir } from 'node:fs/promises';

const assets = {
    'trix/dist/trix.umd.min.js': 'js/trix.js',
    'trix/LICENSE': 'vendor/trix-LICENSE',
    'trix/dist/trix.css': 'css/trix.css',
    'htmx.org/dist/htmx.min.js': 'vendor/htmx.js',
    'htmx-ext-sse/dist/sse.min.js': 'vendor/sse.js',
    'htmx.org/LICENSE': 'vendor/htmx-LICENSE',
    'htmx-ext-sse/LICENSE': 'vendor/sse-LICENSE',
};
for (const font of ['dm-sans', 'newsreader']) {
    const pkg = '@fontsource-variable/' + font;
    assets[pkg + '/files/' + font + '-latin-wght-normal.woff2'] = 'vendor/' + font + '.woff2';
    assets[pkg + '/LICENSE'] = 'vendor/' + font + '-LICENSE';
}
for (const dir of ['js', 'css', 'vendor']) await mkdir('static/' + dir, { recursive: true });
for (const [source, target] of Object.entries(assets)) {
    await copyFile('node_modules/' + source, 'static/' + target);
}
