// External
import { defineStore } from 'pinia';
import { computed, ref } from 'vue';

// Ours
import type { ControlScreenSize } from '../workshop/control_screen';
import { dock_width } from '../workshop/control_screen';

/** The control screen open beside the machine, if any: which screen it is and how much room it takes. */
export const use_control_screen_store = defineStore('control_screen', () => {
    const screen = ref<ControlScreenSize | null>(null);
    /** The machine whose panel was clicked in the room, or null when the page names it itself. */
    const machine_id = ref<string | null>(null);
    const viewport_px = ref(typeof window === 'undefined' ? 1280 : window.innerWidth);
    const is_open = computed(() => screen.value !== null);
    /** Pixels the dock covers on the right of the machine view, so the machine can stay centred in the rest. */
    const preferred_px = ref<number | null>(null);
    const maximum_px = computed(() => Math.max(1, Math.min(viewport_px.value - 24, Math.max(320, Math.round(viewport_px.value * 0.72)))));
    const minimum_px = computed(() => Math.min(320, maximum_px.value));
    const dock_px = computed(() => {
        if (!screen.value) return 0;
        const preferred = preferred_px.value ?? dock_width(screen.value, viewport_px.value);
        return Math.round(Math.max(minimum_px.value, Math.min(maximum_px.value, preferred)));
    });

    /** The screen each machine was last shown on, so a machine reopens on the screen it had. */
    const last_by_machine = ref<Record<string, ControlScreenSize>>({});
    /** The most recently closed dock, for the reopen shortcut. */
    const last_closed = ref<{ screen: ControlScreenSize; machine_id: string | null } | null>(null);

    /** A panel button the user pressed (the dock, always mounted, carries it out); `n` makes a repeated press a new event. */
    const press = ref<{ name: string; machine_id: string; n: number } | null>(null);
    /** Which panel buttons are switched on, keyed by machine and button. */
    const button_on = ref<Record<string, boolean>>({});
    /** Why the last pressed button did nothing, shown in the dock. */
    const notice = ref<string | null>(null);
    /** Records a press of a panel button of a machine. */
    function press_button(name: string, machine: string): void { press.value = { name, machine_id: machine, n: (press.value?.n ?? 0) + 1 }; }

    /** Opens (or switches to) a screen. */
    function open(next: ControlScreenSize, machine?: string | null): void {
        screen.value = next; machine_id.value = machine ?? null;
        if (machine) last_by_machine.value = { ...last_by_machine.value, [machine]: next };
    }
    /** The screen a machine last used, or the fallback. */
    function screen_for(machine: string, fallback: ControlScreenSize): ControlScreenSize { return last_by_machine.value[machine] ?? fallback; }
    /** Reopens the dock that was last closed (shortcut C); false when there is none. */
    function reopen(): boolean {
        if (last_closed.value === null) return false;
        open(last_closed.value.screen, last_closed.value.machine_id);
        return true;
    }
    /** Closes the dock. */
    function close(): void {
        if (screen.value !== null) last_closed.value = { screen: screen.value, machine_id: machine_id.value };
        screen.value = null; machine_id.value = null; notice.value = null;
    }
    /** Records the window width the dock is sized from. */
    function set_viewport(width_px: number): void { viewport_px.value = width_px; }
    return { screen, machine_id, last_closed, is_open, dock_px, minimum_px, maximum_px, preferred_px, last_by_machine, press, button_on, notice, press_button, open, screen_for, reopen, close, set_viewport };
});
