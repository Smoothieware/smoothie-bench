// External
import { computed, ref } from 'vue';
import type { ComputedRef } from 'vue';

// Ours
import { bench_sound as sound } from '../sound';
import type { WorkshopScene } from '../three/workshop/WorkshopScene';
import type { use_workshop_store } from '../stores/workshop';
import type { Slot } from '@shared-types/generated';

/**
 * The drawers of the bench in view as the toolbar sees them: how many there are, which one is out (-1 when all are shut),
 * pulling one out or pushing it in, and tidying the open one. The scene owns the drawers themselves.
 */
export function use_bench_drawers(store: ReturnType<typeof use_workshop_store>, scene: () => WorkshopScene | null, focused_slot: ComputedRef<Slot | undefined>) {
    /** The drawer of the bench in view that is pulled out, -1 when all are shut. */
    const open_drawer_index = ref(-1);
    const drawer_count = computed(() => {
        const kind = focused_slot.value?.kind;
        return kind !== undefined && 'workbench' in kind ? kind.workbench.drawers.length : 0;
    });

    /** Reads the drawer of the bench now in view from the scene. */
    function refresh(): void { open_drawer_index.value = scene()?.drawer_open(focused_slot.value?.slot_id ?? '') ?? -1; }

    /** A drawer button: pulls that drawer out, or pushes it in when it is the one that is out. */
    function pull_drawer(drawer: number): void {
        const slot_id = focused_slot.value?.slot_id;
        if (slot_id === undefined) return;
        if (scene()?.drawer_open(slot_id) === drawer) scene()?.close_drawer(slot_id); else scene()?.open_drawer(slot_id, drawer);
    }

    /** The scene moved a drawer (a click on it, a thing put in it, the buttons): the toolbar follows and the drawer sounds. */
    function drawer_moved(slot_id: string, drawer: number): void {
        if (slot_id === focused_slot.value?.slot_id) open_drawer_index.value = drawer;
        sound.play('drawer_open');
    }

    /** Escape at the drawer level pushes the open drawer in first; returns whether it did. */
    function shut_open_drawer(): boolean {
        const slot_id = focused_slot.value?.slot_id;
        if (slot_id === undefined || (scene()?.drawer_open(slot_id) ?? -1) < 0) return false;
        scene()?.close_drawer(slot_id);
        return true;
    }

    /** Packs what lies in the open drawer. */
    async function tidy_drawer(): Promise<void> {
        const slot_id = focused_slot.value?.slot_id;
        if (slot_id === undefined || open_drawer_index.value < 0) return;
        await store.send([{ arrange_drawer: { slot_id, drawer: open_drawer_index.value } }]);
    }

    return { open_drawer_index, drawer_count, refresh, pull_drawer, drawer_moved, shut_open_drawer, tidy_drawer };
}
