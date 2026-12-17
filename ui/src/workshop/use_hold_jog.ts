// External
import { onBeforeUnmount, ref } from 'vue';

// Ours
import { bench_sound } from '../sound';
import { STOP_JOG, continuous_jog_line, jog_line } from './control_commands';
import type { JogAxis, MachineState } from './control_commands';

/** How long a jog button must be held before the move becomes continuous. */
export const HOLD_TO_RUN_MS = 350;

/** What a jog button needs from the control program. */
export interface JogHost {
    send: (line: string) => void;
    step_mm: () => number;
    feed: () => number;
    enabled?: () => boolean;
    machine_state: () => MachineState | null;
}

/** A jog button: a short press moves one step, holding it runs until release. */
export function use_hold_jog(host: JogHost) {
    const held = ref<{ axis: JogAxis; direction: 1 | -1 } | null>(null);
    const is_running = ref(false);
    let timer: ReturnType<typeof setTimeout> | null = null;
    /** Watches the link while a button is held: a lost or relinked board ends the press at once. */
    let guard: ReturnType<typeof setInterval> | null = null;

    let pointer: number | undefined;
    /** Moves one step. */
    function step(axis: JogAxis, direction: 1 | -1): void { if (host.enabled?.() === false) return; bench_sound.play('jog'); host.send(jog_line(axis, direction * host.step_mm(), host.feed())); }

    /** Ends the press; a short one becomes a step unless it was abandoned. */
    function finish(is_click: boolean): void {
        const active = held.value;
        if (active === null) return;
        held.value = null;
        if (guard !== null) { clearInterval(guard); guard = null; }
        window.removeEventListener('pointerup', release);
        window.removeEventListener('pointercancel', cancel);
        window.removeEventListener('blur', stop);
        document.removeEventListener('visibilitychange', stop);
        if (timer !== null) { clearTimeout(timer); timer = null; if (is_click) step(active.axis, active.direction); }
        if (is_running.value) {
            is_running.value = false;
            // A halted machine has already stopped, and would read this as an unlock.
            if (host.machine_state() !== 'alarm') host.send(STOP_JOG);
        }
    }
    /** The button was let go. */
    function release(event: PointerEvent): void { if (pointer === undefined || pointer === event.pointerId) finish(true); }
    /** Ignore cancellation of another finger. */
    function cancel(event: PointerEvent): void { if (pointer === undefined || pointer === event.pointerId) stop(); }
    /** The press was interrupted. */
    function stop(): void { finish(false); }

    /** Starts watching a press. */
    function press(axis: JogAxis, direction: 1 | -1, pointer_id?: number): void {
        if (held.value !== null || host.enabled?.() === false) return;
        pointer = pointer_id;
        held.value = { axis, direction };
        window.addEventListener('pointerup', release);
        window.addEventListener('pointercancel', cancel);
        window.addEventListener('blur', stop);
        document.addEventListener('visibilitychange', stop);
        guard = setInterval(() => { if (host.enabled?.() === false) stop(); }, 100);
        timer = setTimeout(() => {
            timer = null;
            if (host.enabled?.() === false || document.hidden) { stop(); return; }
            is_running.value = true;
            bench_sound.play('jog');
            host.send(continuous_jog_line(axis, direction, host.feed()));
        }, HOLD_TO_RUN_MS);
    }
    onBeforeUnmount(stop);
    return { held, is_running, step, press, stop };
}
