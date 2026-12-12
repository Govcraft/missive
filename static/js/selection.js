// Keep IDs until their rows arrive. Once loaded, the checkbox owns the selection
// so an unchecked or removed row cannot reappear in the next bulk request.
const unloaded = new Set();
const selectionBar = document.getElementById('bulk-actions-bar');
const selectionNotice = document.getElementById('selection-notice');
const activeMailbox = document.getElementById('active-mailbox-id');
const searchInput = document.getElementById('search-input');
let unreadRequest;

function syncSelection() {
    const boxes = document.querySelectorAll('.bulk-checkbox');
    const selected = [];
    for (const box of boxes) {
        if (unloaded.delete(box.value)) box.checked = true;
        if (box.checked) selected.push(box.value);
    }
    const total = selected.length + unloaded.size;
    const all = document.querySelector('.select-all');
    if (all) {
        all.checked = boxes.length > 0 && selected.length === boxes.length;
        all.indeterminate = total > 0 && !all.checked;
    }
    document.getElementById('bulk-email-ids').value = selected.concat([...unloaded]).join(',');
    document.getElementById('bulk-mailbox-id').value = total ? activeMailbox.value : '';
    document.getElementById('bulk-count').textContent = total + ' selected' +
        (unloaded.size ? ' · ' + unloaded.size + ' not loaded' : '');
    selectionBar.classList.toggle('hidden', !total);
    selectionBar.dispatchEvent(new Event('selectionUpdated'));
}

function cancelUnread() {
    unreadRequest?.abort();
    unreadRequest = undefined;
    selectionNotice.textContent = '';
}

function selectLoaded(checked) {
    cancelUnread();
    unloaded.clear();
    for (const box of document.querySelectorAll('.bulk-checkbox')) box.checked = checked;
    syncSelection();
}

function clearSelection() {
    selectLoaded(false);
}

async function selectUnread(button) {
    const mailbox = activeMailbox.value;
    const search = searchInput.value.trim();
    if (!mailbox || button.dataset.mailbox !== mailbox || button.dataset.search !== search) return;
    clearSelection();
    const request = new AbortController();
    unreadRequest = request;
    button.setAttribute('aria-busy', 'true');
    button.disabled = true;
    button.textContent = 'Selecting…';
    try {
        const query = new URLSearchParams({ mailbox_id: mailbox, search });
        const response = await fetch('/api/v1/emails/unread-ids?' + query, {
            signal: request.signal, cache: 'no-store', redirect: 'error'
        });
        if (!response.ok) throw new Error('Unread query failed');
        const ids = await response.json();
        if (request.signal.aborted || !button.isConnected ||
            activeMailbox.value !== mailbox || searchInput.value.trim() !== search) return;
        if (!Array.isArray(ids) || ids.some(id => typeof id !== 'string' || !id || id.includes(','))) {
            throw new Error('Invalid unread response');
        }
        for (const id of ids) unloaded.add(id);
        if (!ids.length) selectionNotice.textContent = 'No unread messages in these results.';
        syncSelection();
    } catch {
        if (!request.signal.aborted) selectionNotice.textContent = 'Could not select unread messages. Try again.';
    } finally {
        if (unreadRequest === request) unreadRequest = undefined;
        button.disabled = false;
        button.removeAttribute('aria-busy');
        button.textContent = 'Select unread';
    }
}

searchInput.addEventListener('input', clearSelection);
searchInput.addEventListener('htmx:beforeRequest', event => {
    // A deep scroll position would immediately load later pages of the new search.
    event.detail.target.scrollTop = 0;
});
document.body.addEventListener('bulkActionCompleted', clearSelection);
document.body.addEventListener('bulkSelectionChanged', () => {
    cancelUnread();
    syncSelection();
});
document.body.addEventListener('htmx:afterSwap', event => {
    if (event.detail.target.id === 'email-list-pane') {
        clearSelection();
    } else if (event.target.matches('.messages')) {
        syncSelection();
    }
});
