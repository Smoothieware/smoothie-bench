// External
import { ref } from 'vue';

/** Milliseconds the hover controls stay after the pointer leaves the item, so it can travel onto them. */
const LINGER_MS = 700;

/** Which item shows its hover controls, and where on screen. */
export function use_item_ring(locate: (item_id: string) => { x: number; y: number; bottom: number } | null) {
    /** `y` is the top of the item on screen and `bottom` its foot: the name tag sits clear of both. */
    const ring = ref<{ item_id: string; x: number; y: number; bottom: number } | null>(null);
    let timer: ReturnType<typeof setTimeout> | null = null;

    /** Cancels a pending disappearance. */
    function keep(): void { if (timer !== null) clearTimeout(timer); timer = null; }
    /** Hides the controls at once. */
    function drop(): void { keep(); ring.value = null; }
    /** Hides them shortly, unless the pointer reaches them first. */
    function release(): void { keep(); timer = setTimeout(drop, LINGER_MS); }
    /** Follows the item under the pointer. */
    function hover(item_id: string | null): void {
        if (item_id === null) { if (ring.value !== null) release(); return; }
        const at = locate(item_id);
        if (at === null) return;
        keep();
        ring.value = { item_id, ...at };
    }
    return { ring, hover, keep, release, drop };
}
