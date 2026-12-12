// Folder names are user-defined. Only the server's special-use role determines
// which actions are available and whether the destination is permanent.
(() => {
    const list = document.getElementById('email-list-pane');
    const reader = document.getElementById('email-detail-pane');
    const empty = document.getElementById('empty-folder');
    const dialog = document.getElementById('cleanup-dialog');
    const form = dialog.querySelector('form');
    const cancel = form.querySelector('[type=button]');
    const submit = form.querySelector('[type=submit]');
    const description = document.getElementById('cleanup-description');
    const search = document.getElementById('search-input');
    const notice = document.getElementById('selection-notice');
    let preview;
    let submitting = false;

    function currentFolder() {
        const link = document.querySelector('.mailbox-item[aria-current]');
        if (!link || link.dataset.id !== document.getElementById('active-mailbox-id').value) return;
        return { id: link.dataset.id, role: link.dataset.role, name: link.querySelector('.folder-name').textContent };
    }

    function canEmpty(folder) {
        const results = list.querySelector('.select-unread');
        return folder && ['junk', 'trash'].includes(folder.role) &&
            results?.dataset.mailbox === folder.id && !results.dataset.search && !search.value.trim() &&
            list.querySelector('.email-row') && document.getElementById('bulk-actions-bar').classList.contains('hidden');
    }

    function updateActions() {
        const folder = currentFolder();
        empty.hidden = !canEmpty(folder);
        if (!folder) return;
        const { role, name } = folder;
        const permanent = role === 'trash';
        const restore = ['junk', 'trash', 'archive'].includes(role);
        empty.querySelector('span').textContent = 'Empty ' + name;
        empty.title = 'Empty ' + name;
        search.placeholder = 'Search ' + name;
        search.setAttribute('aria-label', search.placeholder);
        document.title = name + ' - Missive';
        const back = list.querySelector('.return-inbox');
        if (back) {
            list.querySelector('.empty-list strong').textContent = name + ' is empty';
            back.hidden = role === 'inbox' || !document.querySelector('.mailbox-item[data-inbox]');
        }
        document.getElementById('bulk-inbox').hidden = !restore;
        document.getElementById('bulk-archive').hidden = permanent || role === 'archive';
        document.getElementById('bulk-spam').hidden = role === 'junk';
        const bulkDelete = document.querySelector('.selection-tools [hx-confirm]');
        bulkDelete.setAttribute('hx-confirm', permanent
            ? 'Permanently delete the selected messages? You cannot undo this.'
            : 'Move the selected messages to Trash?');
        const actions = reader.querySelector('.reader-actions');
        if (!actions) return;
        const recovery = reader.querySelector('.folder-recovery');
        recovery.hidden = !restore;
        recovery.querySelector('span').textContent = 'In ' + name;
        actions.querySelector('[title="Archive"]').hidden = restore;
        actions.querySelector('[title="Report spam"]').hidden = role === 'junk';
        const remove = actions.querySelector('[hx-delete]');
        remove.setAttribute('hx-confirm', permanent
            ? 'Permanently delete this message? You cannot undo this.'
            : 'Move this message to Trash?');
        remove.setAttribute('aria-label', permanent ? 'Delete permanently' : 'Move to Trash');
        for (const option of actions.querySelectorAll('option[value]')) {
            option.hidden = option.value === folder.id;
        }
    }

    search.addEventListener('input', updateActions);
    document.body.addEventListener('htmx:afterSwap', event => {
        if ([list, reader, document.getElementById('mailbox-list')].includes(event.detail.target)) updateActions();
    });
    document.getElementById('bulk-actions-bar').addEventListener('selectionUpdated', updateActions);

    function stillCurrent() {
        const folder = currentFolder();
        return canEmpty(folder) && form.elements.mailbox_id.value === folder.id &&
            form.elements.action.value === 'empty-' + folder.role;
    }

    empty.addEventListener('click', async () => {
        const folder = currentFolder();
        if (!canEmpty(folder) || dialog.open) return;
        const permanent = folder.role === 'trash';
        const request = new AbortController();
        preview = request;
        form.elements.mailbox_id.value = folder.id;
        form.elements.action.value = 'empty-' + folder.role;
        form.elements.email_ids.value = '';
        dialog.dataset.role = folder.role;
        document.getElementById('cleanup-title').textContent = 'Empty ' + folder.name + '?';
        description.textContent = 'Counting all messages…';
        submit.textContent = permanent ? 'Delete permanently' : 'Move to Trash';
        submit.disabled = true;
        dialog.showModal();
        try {
            const query = new URLSearchParams({ mailbox_id: folder.id });
            const response = await fetch('/api/v1/mailboxes/empty-preview?' + query, {
                cache: 'no-store', redirect: 'error', signal: request.signal
            });
            if (!response.ok) throw new Error('Preview unavailable');
            const { role, ids } = await response.json();
            if (request.signal.aborted) return;
            if (!stillCurrent() || role !== folder.role || !Array.isArray(ids) ||
                ids.some(id => typeof id !== 'string' || !id || id.includes(','))) {
                throw new Error('Folder changed');
            }
            if (!ids.length) {
                description.textContent = folder.name + ' is already empty.';
                return;
            }
            const count = ids.length.toLocaleString() + (ids.length === 1 ? ' message' : ' messages');
            description.textContent = permanent
                ? 'This permanently deletes ' + count + '. You cannot undo this.'
                : count + ' will move to Trash. You can restore ' + (ids.length === 1 ? 'it' : 'them') + ' from there.';
            form.elements.email_ids.value = ids.join(',');
            submit.disabled = false;
        } catch {
            if (!request.signal.aborted) description.textContent = 'Could not check this folder. Refresh and try again.';
        }
    });

    cancel.addEventListener('click', () => dialog.close());
    dialog.addEventListener('cancel', event => {
        if (submitting) event.preventDefault();
    });
    dialog.addEventListener('close', () => {
        preview?.abort();
        form.elements.email_ids.value = '';
        submit.disabled = true;
    });
    form.addEventListener('htmx:beforeRequest', event => {
        if (submitting || submit.disabled || !form.elements.email_ids.value || !stillCurrent()) {
            event.preventDefault();
            description.textContent = 'The folder changed. Close this window and try again.';
            submit.disabled = true;
            return;
        }
        submitting = true;
        cancel.disabled = submit.disabled = true;
        submit.textContent = dialog.dataset.role === 'trash' ? 'Deleting…' : 'Moving…';
    });
    form.addEventListener('htmx:afterRequest', event => {
        submitting = false;
        cancel.disabled = false;
        dialog.close();
        if (!event.detail.successful) {
            notice.textContent = 'Could not confirm the change. Refresh this folder before trying again.';
        }
    });
    form.addEventListener('bulkActionCompleted', () => {
        if (reader.querySelector('[data-email-detail]')) closeMessage();
        list.scrollTop = 0;
    });
})();
