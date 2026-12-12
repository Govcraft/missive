(() => {
    function syncAttachments(form) {
        const rows = form.querySelectorAll('#attachment-list [data-blob-id]');
        const attachments = Array.from(rows, ({ dataset }) => ({
            blob_id: dataset.blobId,
            name: dataset.name,
            content_type: dataset.contentType
        }));
        form.elements.attachments_json.value = JSON.stringify(attachments);

        // Pending and failed uploads both require resolution before submission.
        const blocked = !!form.querySelector('[data-upload]');
        for (const button of form.querySelectorAll('button[hx-post]')) {
            button.disabled = blocked;
        }
        return !blocked;
    }

    // HTMX sends from the buttons. Never fall through to a native form post.
    document.addEventListener('submit', event => {
        if (event.target.id === 'compose-form') event.preventDefault();
    });
    document.addEventListener('htmx:configRequest', event => {
        const form = event.target.closest('#compose-form');
        if (!form || event.detail.verb !== 'post') return;
        if (!syncAttachments(form)) {
            event.preventDefault();
            return;
        }
        event.detail.parameters.attachments_json = form.elements.attachments_json.value;
    });

    document.addEventListener('click', event => {
        const button = event.target.closest('[data-remove-attachment]');
        const form = button?.closest('#compose-form');
        if (!form) return;
        button.closest('[data-upload], [data-blob-id]').remove();
        syncAttachments(form);
    });

    document.addEventListener('trix-attachment-add', async event => {
        const form = event.target.closest('#compose-form');
        const file = event.attachment.file;
        if (!form || !file) return;

        const row = document.createElement('div');
        row.dataset.upload = 'pending';
        const status = document.createElement('span');
        status.textContent = 'Uploading ' + file.name + '… ';
        const remove = document.createElement('button');
        remove.type = 'button';
        remove.dataset.removeAttachment = '';
        remove.className = 'underline';
        remove.textContent = 'Cancel upload';
        row.append(status, remove);
        form.querySelector('#attachment-list').append(row);
        syncAttachments(form);
        event.attachment.remove();

        const body = new FormData();
        body.append('file', file);
        try {
            const response = await fetch('/api/v1/compose/upload', {
                method: 'POST', body, redirect: 'error'
            });
            if (!response.ok) throw new Error('Upload rejected');
            const template = document.createElement('template');
            template.innerHTML = await response.text();
            const result = template.content.firstElementChild;
            if (template.content.childElementCount !== 1 || !result?.dataset.blobId ||
                !result.dataset.name || !result.dataset.contentType) {
                throw new Error('Missing attachment metadata');
            }
            // A replacement composer has the same IDs but never owns this row.
            if (!row.isConnected || !form.contains(row)) return;
            row.replaceWith(result);
            syncAttachments(form);
        } catch {
            if (!row.isConnected || !form.contains(row)) return;
            row.dataset.upload = 'failed';
            status.textContent = 'Could not attach ' + file.name + '. Remove it and try again. ';
            remove.textContent = 'Remove';
        }
    });
})();
