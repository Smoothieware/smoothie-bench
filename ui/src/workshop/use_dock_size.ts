// External
import { onBeforeUnmount, watch } from 'vue';

// Ours
import { use_control_screen_store } from '../stores/control_screen';
import { use_ui_preferences_store } from '../stores/ui_preferences';
import { use_workshop_store } from '../stores/workshop';
import { CONTROL_SCREENS } from './control_screen';

/** The bezel remembers its width per machine. A viewport clamp never overwrites that preference. */
export function use_dock_size(definition: () => string | undefined) {
    const control = use_control_screen_store();
    const settings = use_ui_preferences_store();
    const store = use_workshop_store();
    let drag: { pointer: number; x: number; width: number; previous: number | null } | null = null;
    let disposed = false;
    let restoring = true;

    /** Only restore a screen still belonging to a machine in this workshop. */
    async function restore(): Promise<void> {
        await settings.load();
        if (disposed) return;
        const saved = settings.value.workshop_screen;
        if (saved && !definition() && !control.is_open && !control.last_closed?.machine_id) {
            const screen = CONTROL_SCREENS.find(entry => entry.size === saved.size);
            const item = store.workshop?.items[saved.item];
            if (screen && item && item.location !== 'trash' && typeof item.kind !== 'string' && 'machine' in item.kind) {
                control.open(screen, item.item_id);
            }
        }
        restoring = false;
        remember();
    }

    /** Separate simulation-page widths from workshop item identifiers. */
    function identity(): string {
        return control.machine_id ? `item/${control.machine_id}` : `definition/${definition() ?? ''}`;
    }

    /** Restore the saved width on a real switch, never during a drag. */
    function remember(): void {
        drag = null;
        control.preferred_px = settings.value.panel_widths?.[identity()] ?? null;
        if (restoring || definition() || disposed) return;
        const item = control.machine_id, size = control.screen?.size;
        const saved = settings.value.workshop_screen;
        if (item && size && saved?.item === item && saved.size === size) return;
        if (!saved && !item) return;
        settings.update({ workshop_screen: item && size ? { item, size } : null });
    }

    /** Wait for the workshop inventory before reopening a saved panel. */
    const stop = watch(() => !!definition() || !!store.workshop, ready => {
        if (ready && restoring) void restore();
    }, { immediate: true });
    watch([identity, () => control.screen?.size], remember, { immediate: true });

    /** Save once on release. The pointer can cross the embedded screen without losing the handle. */
    function persist(width: number | null): void {
        const widths = { ...settings.value.panel_widths };
        control.preferred_px = width;
        if (width === null) delete widths[identity()];
        else widths[identity()] = control.dock_px;
        settings.update({ panel_widths: widths });
    }

    /** The grip is the left edge of the right-hand screen. */
    function start(event: PointerEvent): void {
        if (event.button !== 0 || drag) return;
        (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
        drag = { pointer: event.pointerId, x: event.clientX, width: control.dock_px, previous: control.preferred_px };
    }

    /** Update the camera inset and the bezel from the same constrained width. */
    function move(event: PointerEvent): void {
        if (drag?.pointer !== event.pointerId) return;
        control.preferred_px = Math.max(control.minimum_px, Math.min(control.maximum_px, Math.round(drag.width + drag.x - event.clientX)));
    }

    /** A cancellation restores the previous size without persisting an intermediate value. */
    function end(event: PointerEvent): void {
        if (drag?.pointer !== event.pointerId) return;
        const before = drag;
        drag = null;
        if (event.type !== 'pointerup' || before.width === control.dock_px) control.preferred_px = before.previous;
        else persist(control.dock_px);
    }

    onBeforeUnmount(() => { disposed = true; stop(); drag = null; });
    return { start, move, end, reset: () => persist(null), adjust: (step: number) => persist(control.dock_px + step) };
}
