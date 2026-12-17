// External
import { computed, onBeforeUnmount, ref, watch } from 'vue';

// Ours
import type { BoardView, Item } from '@shared-types/generated';
import { use_services } from '../services';
import { use_workshop_store } from '../stores/workshop';
import { bench_label } from './device_link';
import { resolve_link } from './links';
import { DEFAULT_WORKSHOP_ID } from './machine_contents';
import { use_device_board } from './use_device_board';
import { use_program_drop } from './use_program_drop';

/** What the page gives the laptop. */
interface LaptopOptions {
    directory: () => ReadonlyMap<string, BoardView>;
    refresh_boards: () => Promise<void>;
    /** Folds the lid of the laptop in the room, when it is up. */
    fold: (item_id: string) => void;
    /** The laptop's screen component, while it is open. */
    screen: () => { lit: HTMLElement | null; open: (id: string) => void } | null;
}

const is_laptop = (item: Item): boolean => item.kind === 'computer';

/** How long good news stays on the laptop's screen. */
const NOTICE_MS = 8000;

/** The laptop the player sits at: which one, what it controls, its lid, and files dropped on its screen. */
export function use_laptop(options: LaptopOptions) {
    const store = use_workshop_store();
    const desktops = use_services().workshop_desktops;
    const is_open = ref(false);
    /** The computer last sat down at; its link decides which machine the control app drives. */
    const chosen_id = ref<string | null>(null);

    const computer = computed(() => {
        const present = store.items.filter(item => is_laptop(item) && item.location !== 'trash');
        return chosen_id.value === null ? present[0] : present.find(item => item.item_id === chosen_id.value);
    });
    const target = computed(() => computer.value === undefined || store.workshop === null ? null : resolve_link(store.workshop, computer.value));
    const mode = computed(() => store.workshop?.links.find(link => link.device === computer.value?.item_id)?.mode ?? 'nearest');
    const { key, board } = use_device_board({ device: () => computer.value?.item_id, target: () => target.value, directory: options.directory });
    const drop_target = computed(() => target.value === null || board.value === null ? null : {
        board_id: board.value.definition.board_id, serial: key.value, label: `${target.value.name} at ${bench_label(store.workshop, target.value)}`,
    });
    /** What came of the last drop. A refusal stays until it is dismissed or another file arrives. */
    const notice = ref<string | null>(null);
    let fade: ReturnType<typeof setTimeout> | undefined;
    const drop = use_program_drop({
        screen: () => options.screen()?.lit ?? null,
        target: () => drop_target.value,
        opened: () => options.screen()?.open('control'),
        // The room's own notices are behind an open laptop.
        say: (text, is_refusal) => {
            clearTimeout(fade);
            if (options.screen() === null) store.announcement = { text };
            else {
                notice.value = text;
                if (!is_refusal) fade = setTimeout(() => { notice.value = null; }, NOTICE_MS);
            }
        },
    });
    // Only a new file clears it: the end of a drag is the moment its result appears.
    watch(drop.is_dragging, is_dragging => { if (is_dragging) notice.value = null; }, { flush: 'sync' });
    watch([is_open, chosen_id], () => { notice.value = null; });

    onBeforeUnmount(() => clearTimeout(fade));

    /** Closes the lid and leaves the laptop. A job on a card goes on. */
    function shut(): void {
        if (computer.value) options.fold(computer.value.item_id);
        is_open.value = false;
    }
    /** Never offer a previously used laptop's connection while looking up this one. */
    function use(item: Item): void {
        chosen_id.value = item.item_id;
        is_open.value = true;
        void options.refresh_boards();
    }
    // Undoing a purchase frees the item's id, and the next laptop to get it must not inherit this one's windows.
    watch(() => store.workshop === null ? null : store.items.filter(is_laptop).map(item => item.item_id).sort().join('\n'), ids => {
        if (ids !== null) void desktops.prune(DEFAULT_WORKSHOP_ID, ids.split('\n'));
    }, { immediate: true });

    return { is_open, computer, target, mode, key, board, drop_target, is_dragging: drop.is_dragging, begin_drag: drop.begin, notice, shut, use };
}
