// External
import { computed, nextTick, onBeforeUnmount, reactive, shallowRef } from 'vue';
import type { ComputedRef } from 'vue';

// Ours
import type { StoredDesktop, WorkshopDesktops } from '../persistence/workshop_desktop';
import { capture_desktop, is_hidden, merge_behind, restore_desktop } from './desktop_restore';
import {
    MIN_WINDOW, close_window, empty_desktop, fit_desktop, focus_window, minimise_all, minimise_window, move_window, open_window, pair_windows,
    resize_window, toggle_maximise, window_of,
} from './desktop_windows';
import type { DesktopArea, DesktopRect, DesktopState } from './desktop_windows';
import { DEFAULT_WORKSHOP_ID } from './machine_contents';

/** Quiet time before a changed layout is stored. */
const SAVE_DELAY_MS = 250;

/** What the desktop of a laptop needs to know. */
interface SessionOptions {
    /** The laptop in the room. Without one nothing is stored or restored. */
    laptop_id: string | undefined;
    /** Ids of the apps that may have a window now. */
    allowed: () => ReadonlySet<string>;
    /** Measures the free desktop. */
    measure: () => DesktopArea;
    storage: WorkshopDesktops;
}

/** The windows of one laptop, and the operations on them. */
export interface DesktopSession {
    /** The windows as drawn: inside the present screen, whatever size they have on a larger one. */
    state: ComputedRef<DesktopState>;
    can_pair: ComputedRef<boolean>;
    /** The desktop got another size. The first size that is not empty also lets a stored desktop come back. */
    resized: () => void;
    open: (id: string) => void;
    focus: (id: string) => void;
    /** Takes the focus from every window. */
    blur: () => void;
    close: (id: string) => void;
    minimise: (id: string) => void;
    show_desktop: () => void;
    maximise: (id: string) => void;
    pair: () => void;
    drag: (id: string, move: { kind: 'move' | 'resize'; from: DesktopRect; delta: { x: number; y: number } }) => void;
    drag_end: () => void;
    /** Whether an app has been on screen in this session, so its content exists. */
    is_started: (id: string) => boolean;
    /** Stores the layout now. */
    flush: () => void;
}

/** Keeps the desktop of one laptop. Every operation changes the windows at once; storage follows and never leads. */
export function use_desktop_session(options: SessionOptions): DesktopSession {
    const { laptop_id, storage } = options;
    const layout = shallowRef<DesktopState>(empty_desktop());
    const size = shallowRef<DesktopArea | null>(null);
    const started = reactive(new Set<string>());
    /** Apps the player opened, moved or closed before the stored desktop arrived. */
    const touched = new Set<string>();
    let is_cleared = false;
    let is_released = false;
    /** undefined while the stored desktop is being read. */
    let stored: StoredDesktop | null | undefined = laptop_id === undefined ? null : undefined;
    let is_hydrated = laptop_id === undefined;
    let timer: ReturnType<typeof setTimeout> | null = null;
    let is_changed = false;

    const state = computed<DesktopState>(() => {
        const allowed = options.allowed();
        const windows = layout.value.windows.filter(entry => allowed.has(entry.id));
        const focused = windows.some(entry => entry.id === layout.value.focused) ? layout.value.focused : null;
        const visible = { ...layout.value, windows, focused };
        return size.value === null ? visible : fit_desktop(visible, size.value);
    });
    const can_pair = computed(() => size.value !== null && (size.value.width >= 2 * MIN_WINDOW.width || size.value.height >= 2 * MIN_WINDOW.height));

    /** Stores the layout now, if it changed. */
    function flush(): void {
        if (timer !== null) clearTimeout(timer);
        timer = null;
        if (!is_changed || !is_hydrated || laptop_id === undefined || size.value === null) return;
        is_changed = false;
        void storage.save(capture_desktop(layout.value, { workshop_id: DEFAULT_WORKSHOP_ID, laptop_id, size: size.value }));
    }

    /** Stores the layout once it has been quiet for a moment. */
    function schedule(): void {
        is_changed = true;
        if (timer !== null) clearTimeout(timer);
        timer = is_released ? null : setTimeout(flush, SAVE_DELAY_MS);
    }

    /** Creates the content of the windows that can be seen. */
    function start_visible(): void {
        for (const entry of layout.value.windows) if (!started.has(entry.id) && !is_hidden(layout.value, entry.id)) started.add(entry.id);
    }

    /** The one way a window changes. */
    function change(next: DesktopState, ids: readonly string[], is_final = true): void {
        for (const id of ids) touched.add(id);
        layout.value = next;
        start_visible();
        if (is_final) schedule();
    }

    /** Brings the stored desktop back once both it and the size of the screen are known. */
    function hydrate(): void {
        if (is_hydrated || stored === undefined || size.value === null) return;
        is_hydrated = true;
        if (stored !== null && !is_cleared) {
            const restored = restore_desktop(stored, size.value, options.allowed());
            layout.value = touched.size === 0 ? restored : merge_behind(layout.value, restored, touched);
            // The front app first; the others follow once it stands.
            if (layout.value.focused !== null) started.add(layout.value.focused);
            void nextTick(() => { if (!is_released) start_visible(); });
        }
        if (is_changed) schedule();
    }

    /** The desktop got another size. */
    function resized(): void {
        const space = options.measure();
        if (space.width <= 0 || space.height <= 0) return;
        size.value = space;
        hydrate();
    }

    if (laptop_id !== undefined) {
        void storage.load(DEFAULT_WORKSHOP_ID, laptop_id).then(found => {
            if (is_released) return;
            stored = found;
            hydrate();
        });
    }
    window.addEventListener('pagehide', flush);
    onBeforeUnmount(() => {
        // Leaving the laptop is not closing its windows: they are stored as they stand.
        flush();
        is_released = true;
        window.removeEventListener('pagehide', flush);
    });

    const area = (): DesktopArea => { const space = options.measure(); return space.width > 0 && space.height > 0 ? space : { ...space, width: 960, height: 560 }; };
    return {
        state, can_pair, resized, flush,
        open: id => change(open_window(layout.value, id, area()), [id]),
        focus: id => { if (layout.value.focused !== id) change(focus_window(layout.value, id), [id]); },
        blur: () => { if (layout.value.focused !== null) change({ ...layout.value, focused: null }, []); },
        close: id => {
            change(close_window(layout.value, id), [id]);
            started.delete(id);
            if (layout.value.windows.length === 0) is_cleared = true;
        },
        minimise: id => change(minimise_window(layout.value, id), [id]),
        show_desktop: () => { is_cleared = true; change(minimise_all(layout.value), []); },
        maximise: id => change(toggle_maximise(layout.value, id), [id]),
        pair: () => change(pair_windows(layout.value, area()), layout.value.windows.map(entry => entry.id)),
        drag: (id, { kind, from, delta }) => change((kind === 'move' ? move_window : resize_window)(layout.value, id, from, delta, area()), [id], false),
        drag_end: schedule,
        is_started: id => started.has(id) && window_of(layout.value, id) !== undefined,
    };
}
