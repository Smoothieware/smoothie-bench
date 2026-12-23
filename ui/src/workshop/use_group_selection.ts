// External
import { watch, type Ref } from 'vue';

// Ours
import type { Item, WorkshopCommand } from '@shared-types/generated';
import type { use_workshop_store } from '../stores/workshop';
import type { WorkshopScene } from '../three/workshop/WorkshopScene';
import type { ItemPart } from '../three/workshop/part_role';

interface GroupSelection {
    store: ReturnType<typeof use_workshop_store>;
    scene(): WorkshopScene | null;
    view_machine(): Item | null;
    group: Ref<ReadonlySet<string>>;
    selected_id: Ref<string | null>;
    click_item(item: string, part: ItemPart): void;
    open_pendant(item: Item): Promise<void>;
}

/** Resolve selection and keep its outlines synchronized with the room. */
export function use_group_selection({ store, scene, view_machine, group, selected_id, click_item, open_pendant }: GroupSelection) {
    /** Select a room item or add it to the current group. */
    function choose(item_id: string, is_added: boolean, part: ItemPart): void {
        if (view_machine() !== null) {
            const item = store.workshop?.items[item_id];
            if (item?.kind === 'pendant') void open_pendant(item);
            else selected_id.value = item_id;
            return;
        }
        if (!is_added) { group.value = new Set(); click_item(item_id, part); return; }
        const next = new Set(group.value.size === 0 && selected_id.value !== null ? [selected_id.value] : group.value);
        if (!next.delete(item_id)) next.add(item_id);
        [group.value, selected_id.value] = [next, item_id];
    }
    watch(group, ids => scene()?.set_group(ids));
    async function group_command(build: (item_id: string) => WorkshopCommand): Promise<void> {
        const ids = [...group.value];
        [group.value, selected_id.value] = [new Set(), null];
        await store.send(ids.map(build));
    }
    return { choose, group_command };
}
