// External
import { onBeforeUnmount, onMounted, watch } from 'vue';
import { useRoute } from 'vue-router';

// Ours
import { daylight_mode } from '../workshop/daylight_preference';
import { use_machine_store } from '../stores/machine';
import { use_session_store } from '../stores/session';
import { use_system_store } from '../stores/system';
import type { Cue } from './cues';
import { bench_sound } from './index';
import { HOLD_MS, machine_events, machine_loops } from './machine_sounds';
import type { MachineSample } from './machine_sounds';

const BUTTONS = 'button, [role="button"], [role="tab"], summary, a[href], input[type="checkbox"], input[type="radio"], select';

/** The sounds that belong to the application rather than to one page: buttons, the connection and the running machine. */
export function use_bench_sounds(): void {
    const machine_store = use_machine_store();
    const session_store = use_session_store();
    const system = use_system_store();
    const route = useRoute();
    let previous: MachineSample | null = null;
    let stale: ReturnType<typeof setTimeout> | null = null;

    /** Every control clicks, unless what it did already made its own sound. */
    function on_click(event: MouseEvent): void {
        if (!(event.target instanceof Element) || event.target.closest(BUTTONS) === null) return;
        const heard = bench_sound.played;
        setTimeout(() => { if (bench_sound.played === heard) bench_sound.play('click'); }, 60);
    }
    function unlock(): void { bench_sound.unlock(); }
    function silence(): void { bench_sound.set_loops([]); }
    function on_visibility(): void { if (document.hidden) silence(); }

    watch(() => [machine_store.snapshot, route.name] as const, ([snapshot, page], [, old_page]) => {
        if (page === 'workshop') {
            if (stale !== null) clearTimeout(stale);
            stale = null;
            previous = null;
            if (old_page !== 'workshop') silence();
            return;
        }
        // The clock has not moved: keep what is sounding, and let the timer already running end it if this lasts.
        if (snapshot?.machine && stale !== null && snapshot.sim_time_us === previous?.sim_time_us
            && snapshot.session.state === 'running' && !snapshot.session.is_paused && !document.hidden) return;
        if (stale !== null) clearTimeout(stale);
        if (snapshot === null || snapshot.machine === null) { previous = null; silence(); return; }
        const next: MachineSample = { machine: snapshot.machine, sim_time_us: snapshot.sim_time_us };
        const same = previous !== null && snapshot.session.state === 'running';
        // A seek or a new session jumps; only small forward steps are events.
        const is_step = same && next.sim_time_us > previous!.sim_time_us && next.sim_time_us - previous!.sim_time_us < 2_000_000;
        if (is_step) for (const cue of machine_events(previous!, next)) bench_sound.play(cue);
        const is_audible = snapshot.session.state === 'running' && !snapshot.session.is_paused && !document.hidden;
        bench_sound.set_loops(is_audible ? machine_loops(is_step ? previous : null, next) : []);
        previous = next;
        stale = setTimeout(silence, HOLD_MS);
    });
    watch(() => session_store.session_state, (state, before) => {
        if (before === null || before === undefined) return;
        const cue: Partial<Record<string, Cue>> = { finished: 'success', failed: 'error' };
        const found = cue[state ?? ''];
        if (found !== undefined) bench_sound.play(found);
    });
    watch(() => session_store.is_paused, paused => { if (session_store.session !== null) bench_sound.play(paused ? 'pause' : 'resume'); });
    watch(() => [session_store.session?.id, session_store.warnings.length] as const, ([id, count], [old_id, old_count]) => {
        if (id !== old_id || count <= old_count) return;
        const fresh = session_store.warnings.slice(old_count);
        if (fresh.some(warning => warning.severity === 'problem')) bench_sound.play('error');
        else if (fresh.some(warning => warning.severity === 'caution')) bench_sound.play('warning');
    });
    watch(() => system.connection_state, (state, before) => {
        if (before === 'open' && state !== 'open') { silence(); bench_sound.play('disconnected'); }
        if (state === 'open' && before === 'reconnecting') bench_sound.play('connected');
    });
    watch(daylight_mode, mode => bench_sound.play(mode === 'night' ? 'light_off' : 'light_on'));

    onMounted(() => {
        document.addEventListener('click', on_click, true);
        document.addEventListener('pointerdown', unlock, true);
        document.addEventListener('keydown', unlock, true);
        document.addEventListener('visibilitychange', on_visibility);
    });
    onBeforeUnmount(() => {
        document.removeEventListener('click', on_click, true);
        document.removeEventListener('pointerdown', unlock, true);
        document.removeEventListener('keydown', unlock, true);
        document.removeEventListener('visibilitychange', on_visibility);
        if (stale !== null) clearTimeout(stale);
        silence();
    });
}
