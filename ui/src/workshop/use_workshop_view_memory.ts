// Ours
import type { Workshop } from '@shared-types/generated';
import type { WorkshopScene } from '../three/workshop/WorkshopScene';
import type { DexieUiPreferences } from '../persistence/ui_preferences';
import type { FocusLevel } from './tuning';

interface WorkshopViewMemory {
    workshop(): Workshop | null;
    scene(): WorkshopScene | null;
    current_focus(): { bench: number; level: FocusLevel };
    show(bench: number, level: FocusLevel): void;
    preferences: Pick<DexieUiPreferences, 'read_workshop_view' | 'save_workshop_view'>;
}

/** Remember only presentation state of the mounted workshop. */
export function use_workshop_view_memory(options: WorkshopViewMemory) {
    let view_interaction = 0;

    /** Save the displayed bench and each open drawer against the current workshop's layout. */
    function save_room_view(): void {
        view_interaction++;
        const workshop = options.workshop();
        const room = options.scene();
        const slot = workshop?.slots[options.current_focus().bench];
        if (!workshop || !room || !slot) return;
        const drawers = Object.fromEntries(workshop.slots.flatMap(one => {
            const drawer = room.drawer_open(one.slot_id);
            return drawer < 0 ? [] : [[one.slot_id, drawer]];
        }));
        void options.preferences.save_workshop_view(workshop.workshop_id, {
            focus: { slot: slot.slot_id, level: options.current_focus().level }, drawers,
        }).catch(() => undefined);
    }

    /** Restore only current bench ids, without overriding an interaction during the storage read. */
    async function restore_room_view(): Promise<void> {
        const workshop = options.workshop();
        const room = options.scene();
        const serial = view_interaction;
        if (!workshop || !room) return;
        const saved = await options.preferences.read_workshop_view(workshop.workshop_id).catch(() => null);
        const current = options.workshop();
        if (!saved || options.scene() !== room || !current || current.workshop_id !== workshop.workshop_id || serial !== view_interaction) return;
        const drawers = current.slots.flatMap(slot => {
            const value = saved.drawers[slot.slot_id];
            if (!('workbench' in slot.kind) || value === undefined || slot.kind.workbench.drawers.length === 0) return [];
            return [[slot.slot_id, Math.min(value, slot.kind.workbench.drawers.length - 1)] as const];
        });
        room.restore_drawers(drawers);
        const bench = current.slots.findIndex(slot => slot.slot_id === saved.focus?.slot);
        options.show(Math.max(0, bench), bench >= 0 ? saved.focus?.level ?? 'overview' : 'overview');
    }

    return { save_room_view, restore_room_view };
}
