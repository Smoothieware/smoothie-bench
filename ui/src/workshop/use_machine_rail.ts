// External
import { ref, type Ref } from 'vue';

// Ours
import { use_control_screen_store } from '../stores/control_screen';

/** Page state for the accessible nameplate and per-machine control screen. */
export function use_machine_rail({ bench_index, work_note, pendant_id }: {
    bench_index: Ref<number>; work_note: Ref<string | null>; pendant_id: Ref<string | null>;
}) {
    const control_screen = use_control_screen_store();
    const following = ref(false);
    const auto_camera = ref(true);
    const detail_label = ref<string | null>(null);
    const follow_problem = ref<string | null>('Waiting for tool position');
    const dock_sizes = new Map<string, number | null>();

    /** Move the page and the control dock to the destination before exposing its item. */
    function prepare_machine(id: string, bench: number): void {
        bench_index.value = bench;
        work_note.value = null;
        pendant_id.value = null;
        const outgoing = control_screen.machine_id;
        if (outgoing && outgoing !== id && control_screen.screen) {
            dock_sizes.set(outgoing, control_screen.preferred_px);
            const size = control_screen.screen_for(id, control_screen.screen);
            control_screen.close();
            control_screen.preferred_px = dock_sizes.get(id) ?? null;
            control_screen.open(size, id);
        }
    }

    return { auto_camera, following, detail_label, follow_problem, prepare_machine };
}
