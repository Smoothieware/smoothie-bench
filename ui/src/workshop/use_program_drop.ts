// External
import { onBeforeUnmount, onMounted, ref, watch } from 'vue';
import type { Ref } from 'vue';

// Ours
import { UNASSIGNED, use_workshop_programs } from '../stores/workshop_programs';
import { carries_files, offer_of, read_offer } from './program_import';
import type { Offer } from './program_import';

/** Longest silence between two drag events of one drag; after it the drag has ended somewhere this page cannot see. */
const DRAG_SILENCE_MS = 1500;

/** The machine a dropped program is meant for. */
export interface DropTarget {
    board_id: string;
    /** Machine and bench, shown while the file hovers. */
    label: string;
    /** Changes whenever the link, the board or its session does. */
    serial: string;
}

/** What the owner of the laptop screen tells and wants to know. */
interface DropOptions {
    /** The lit screen of the open laptop, or null while no laptop is open. */
    screen: () => HTMLElement | null;
    /** The live board the laptop controls now, or null. */
    target: () => DropTarget | null;
    /** A program became a local draft. */
    opened: () => void;
    /** Something to tell the player; a refusal has to stay until it was seen. */
    say: (text: string, is_refusal: boolean) => void;
}

/** Dropping G-code from the real desktop. */
export interface ProgramDrop {
    /** A file from the real desktop is over the page. */
    is_dragging: Readonly<Ref<boolean>>;
    /** An embedded page noticed the file first. */
    begin: () => void;
}

/** Takes one G-code file dropped on the open laptop and opens it as a local draft. It never writes to a card and never starts anything. */
export function use_program_drop(options: DropOptions): ProgramDrop {
    const programs = use_workshop_programs();
    const is_dragging = ref(false);
    let depth = 0;
    let silence: ReturnType<typeof setTimeout> | null = null;

    /** The drag is over. */
    function clear(): void {
        depth = 0;
        is_dragging.value = false;
        if (silence !== null) clearTimeout(silence);
        silence = null;
    }
    /** The drag is still going on. */
    function begin(): void {
        is_dragging.value = true;
        if (silence !== null) clearTimeout(silence);
        silence = setTimeout(clear, DRAG_SILENCE_MS);
    }
    /** Whether the pointer is on the lit screen. The frame around it does not count. */
    function is_on_screen(event: DragEvent): boolean {
        const box = options.screen()?.getBoundingClientRect();
        return box !== undefined && event.clientX >= box.left && event.clientX < box.right && event.clientY >= box.top && event.clientY < box.bottom;
    }

    /** Opens an offered program as a draft of the machine it was dropped for. */
    async function accept(offer: Offer): Promise<void> {
        const target = options.target();
        const result = await read_offer(offer);
        if (!result.is_ok) { options.say(result.message, true); return; }
        // Another machine chosen meanwhile is not what the player dropped it for, so it waits for an explicit choice.
        const is_current = target !== null && options.target()?.serial === target.serial;
        const { name, raw } = result;
        const draft = programs.import_program({ board_id: is_current ? target.board_id : UNASSIGNED, name, raw, source: 'dropped' });
        programs.spotlight = draft.key;
        options.say(is_current ? `${name} is open as a local draft for ${target.label}. Nothing was written to the card.`
            : `${name} is open as a draft without a machine. Choose where it goes.`, false);
        if (options.screen() !== null) options.opened();
    }

    const on_enter = (event: DragEvent): void => {
        if (!carries_files(event.dataTransfer)) return;
        event.preventDefault();
        depth += 1;
        begin();
    };
    const on_over = (event: DragEvent): void => {
        if (!carries_files(event.dataTransfer)) return;
        event.preventDefault();
        begin();
        if (event.dataTransfer !== null) event.dataTransfer.dropEffect = is_on_screen(event) ? 'copy' : 'none';
    };
    const on_leave = (event: DragEvent): void => {
        if (!is_dragging.value) return;
        depth -= 1;
        if (depth <= 0 || event.relatedTarget === null && !is_on_screen(event)) clear();
    };
    const on_drop = (event: DragEvent): void => {
        if (!carries_files(event.dataTransfer) || event.dataTransfer === null) return;
        // Without this the browser would leave the workshop and show the file.
        event.preventDefault();
        event.stopPropagation();
        clear();
        if (!is_on_screen(event)) {
            options.say(options.screen() === null ? 'Open a laptop and drop the G-code file on its screen.' : 'Drop the G-code file on the laptop’s screen.', true);
            return;
        }
        void accept(offer_of(event.dataTransfer));
    };
    onMounted(() => {
        window.addEventListener('dragenter', on_enter, true);
        window.addEventListener('dragover', on_over, true);
        window.addEventListener('dragleave', on_leave, true);
        window.addEventListener('drop', on_drop, true);
        window.addEventListener('dragend', clear, true);
        window.addEventListener('blur', clear);
    });
    onBeforeUnmount(() => {
        clear();
        window.removeEventListener('dragenter', on_enter, true);
        window.removeEventListener('dragover', on_over, true);
        window.removeEventListener('dragleave', on_leave, true);
        window.removeEventListener('drop', on_drop, true);
        window.removeEventListener('dragend', clear, true);
        window.removeEventListener('blur', clear);
    });
    watch(() => options.screen(), clear);
    return { is_dragging, begin };
}
