// External
import { ref, watch } from 'vue';
import type { Ref } from 'vue';

// Ours
import type { MachineScene } from '../three/MachineScene';
import { use_control_screen_store } from '../stores/control_screen';
import { control_screen_of_tag, panel_button_of_tag } from './control_screen';
import type { ControlScreenSize } from './control_screen';

/** Most the pointer may travel between press and release for the release to count as a click (an orbit drag is not one). */
const CLICK_SLOP_PX = 5;
/** Shortest time between two ray casts while the pointer moves. */
const HOVER_MS = 60;

/**
 * Pointing at a machine's front panel in the 3D view: the control screen lights the cursor and a click opens it beside the
 * machine, a click on a panel button reports its name.
 */
export function use_panel_pick(scene: Ref<MachineScene | null>, is_busy: () => boolean, on_button: (name: string) => void) {
    const control_screen = use_control_screen_store();
    /** The control screen under the pointer, or null. */
    const hovered = ref<ControlScreenSize | null>(null);
    // The machine stays centred in the room the dock leaves free.
    watch([() => control_screen.dock_px, scene], ([dock]) => scene.value?.set_view_shift(dock));
    let last_ms = 0;
    let down: [number, number] | null = null;

    return {
        hovered,
        /** Pointer press: remembers where it began. */
        down(event: PointerEvent): void { down = event.button === 0 ? [event.clientX, event.clientY] : null; },
        /** Pointer motion over the canvas. */
        move(event: PointerEvent): void {
            const canvas = event.target;
            if (event.buttons !== 0 || !(canvas instanceof HTMLCanvasElement)) { hovered.value = null; return; }
            if (event.timeStamp - last_ms < HOVER_MS) return;
            last_ms = event.timeStamp;
            hovered.value = control_screen_of_tag(scene.value?.pick_tag(event.clientX, event.clientY));
            canvas.style.cursor = hovered.value === null ? '' : 'pointer';
        },
        leave(): void { hovered.value = null; },
        /** Click: a screen opens, a button is pressed. */
        click(event: MouseEvent): void {
            const start = down;
            down = null;
            if (is_busy() || start === null || !(event.target instanceof HTMLCanvasElement)
                || Math.hypot(event.clientX - start[0], event.clientY - start[1]) > CLICK_SLOP_PX) return;
            const tag = scene.value?.pick_tag(event.clientX, event.clientY) ?? null;
            const screen = control_screen_of_tag(tag);
            if (screen !== null) { control_screen.open(screen); return; }
            const button = panel_button_of_tag(tag);
            if (button !== null) on_button(button);
        },
    };
}
