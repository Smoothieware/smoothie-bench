// External
import { onBeforeUnmount, readonly, ref, watch } from 'vue';
import type { Ref } from 'vue';

// Ours
import { use_services } from '../services';
import { use_definition_editor_store } from '../stores/definition_editor';

/** How often a held lock is refreshed (it goes stale after 20 s). */
export const LOCK_REFRESH_MS = 5000;

/** Session storage key under which a reloading page leaves its identity for its successor. */
const TAB_KEY = 'definition_tab_id';

/**
 * This tab's identity in the lock table. It survives a reload: the lock release of the page being left may not
 * finish, and the new page must still recognise the lock as its own. The entry is taken out while the page lives,
 * so a duplicated tab gets its own identity.
 */
export function take_tab_id(): string {
    try {
        const left = window.sessionStorage.getItem(TAB_KEY);
        window.sessionStorage.removeItem(TAB_KEY);
        if (left !== null) return left;
    } catch (error: unknown) {
        console.warn('use_definition_lock.ts:take_tab_id, session storage unavailable', error);
    }
    return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

/** Leaves the identity for the next page of this tab. */
function leave_tab_id(tab_id: string): void {
    try {
        window.sessionStorage.setItem(TAB_KEY, tab_id);
    } catch (error: unknown) {
        console.warn('use_definition_lock.ts:leave_tab_id, session storage unavailable', error);
    }
}

/** The identity of this page; taken once, whichever component asks first. */
let page_tab_id: string | null = null;

/** Holds the edit lock of the machine being edited while the component is mounted. */
export function use_definition_lock(machine_id: Readonly<Ref<string | null>>, given_tab_id?: string): Readonly<Ref<boolean>> {
    const tab_id = given_tab_id ?? (page_tab_id ??= take_tab_id());
    const services = use_services();
    const editor = use_definition_editor_store();
    const is_locked_elsewhere = ref(false);

    /** Takes or refreshes the lock and tells the editor who holds it. */
    async function acquire(): Promise<void> {
        const wanted = machine_id.value;
        if (wanted === null) return;
        const holder = await services.editor_storage.acquire_lock({
            machine_id: wanted, tab_id, refreshed_at_ms: Date.now(),
        });
        if (machine_id.value === wanted) {
            is_locked_elsewhere.value = holder !== tab_id;
            editor.set_locked_elsewhere(is_locked_elsewhere.value);
        }
    }

    /** Gives the lock of one machine back. */
    function release(held: string | null): void {
        if (held !== null) void services.editor_storage.release_lock({ machine_id: held, tab_id });
    }

    watch(machine_id, (next, previous) => {
        release(previous ?? null);
        is_locked_elsewhere.value = false;
        editor.set_locked_elsewhere(false);
        if (next !== null) void acquire();
    }, { immediate: true });
    const refresh = setInterval(() => void acquire(), LOCK_REFRESH_MS);
    const leave = (event: PageTransitionEvent): void => {
        leave_tab_id(tab_id);
        // A page kept in the back/forward cache is frozen: a transaction started now would never finish and would
        // block the lock table for the next page. Its lock goes stale instead.
        if (!event.persisted) release(machine_id.value);
    };
    window.addEventListener('pagehide', leave);
    onBeforeUnmount(() => {
        clearInterval(refresh);
        window.removeEventListener('pagehide', leave);
        release(machine_id.value);
    });
    return readonly(is_locked_elsewhere);
}
