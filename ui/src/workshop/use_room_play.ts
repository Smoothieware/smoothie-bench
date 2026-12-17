// External
import { computed, ref, watch } from 'vue';

// Ours
import { bench_sound, is_muted, set_muted } from '../sound';
import type { PropName, PropState } from '../three/workshop/room_props';
import type { WorkshopScene } from '../three/workshop/WorkshopScene';
import type { use_workshop_store } from '../stores/workshop';
import { earned, load_seen, save_seen, PLACES } from './achievements';
import type { Achievement } from './achievements';
import { daylight_mode } from './daylight_preference';
import { first_steps } from './first_steps';
import type { Item } from '@shared-types/generated';
import { absent_tools, instruments_for, is_instrument, TOOL_WORDS, use_tool, type Instrument, type RailTool } from '../three/workshop/tool_rail';
import type { MachineAccess } from './machine_contents';
import { use_machine_motion } from './use_machine_motion';

/** What the room's own controls do besides what the page already does. */
interface Hands {
    open_bin: () => void;
    halt: () => void;
    services: MachineAccess['services'];
    /** What each instrument does with the machine, and the sentence it reads back. */
    read: (tool: Instrument, machine: Item) => Promise<string | null>;
}

const TOAST_MS = 5000;

/** The game side of the workshop: its props, the hint under the pointer, the pinned to-do note and the milestones. */
export function use_room_play(store: ReturnType<typeof use_workshop_store>, scene: () => WorkshopScene | null, hands: Hands) {
    const hint = ref<{ text: string; x: number; y: number; refusal?: string | null } | null>(null);
    // The list is the note pinned on the wall; it is read up close only when taken, or asked back for in Settings.
    const is_note_open = ref(false);
    watch(() => store.settings?.steps_hidden, (now, before) => { if (before !== undefined) is_note_open.value = now === false; });
    const toasts = ref<Achievement[]>([]);
    const steps = computed(() => first_steps(store.workshop));
    const prop_state = computed<PropState>(() => {
        const items = Object.values(store.workshop?.items ?? {}).filter(item => item !== undefined);
        return {
            trashed: items.filter(item => item.location === 'trash' && item.kind !== 'parcel').length,
            is_powered: items.some(item => item.state.powered && typeof item.kind !== 'string' && 'machine' in item.kind),
            is_muted: is_muted.value,
            done: steps.value.filter(step => step.done).length,
            total: steps.value.length,
            cups: store.workshop === null ? 0 : earned(store.workshop).length,
            places: PLACES,
        };
    });
    const show_state = (): void => { scene()?.set_prop_state(prop_state.value); };
    watch(prop_state, show_state);
    const { live_note, directory, refresh_boards } = use_machine_motion(store, scene, hands.services);

    function use_prop(name: PropName): void {
        hint.value = null;
        switch (name) {
            case 'bin': hands.open_bin(); break;
            case 'switch':
                daylight_mode.value = daylight_mode.value === 'night' ? 'day' : 'night';
                bench_sound.play(daylight_mode.value === 'day' ? 'light_on' : 'light_off');
                break;
            case 'radio': set_muted(!is_muted.value); bench_sound.play('click'); break;
            case 'stop': hands.halt(); break;
            case 'cat': bench_sound.play('meow'); break;
            case 'mug': bench_sound.play('sip'); break;
            case 'trophies': {
                const won = store.workshop === null ? [] : earned(store.workshop);
                if (won.length === 0) announce({ id: 'none', title: 'The shelf is bare. Order something to start.', detail: '' });
                for (const entry of won) announce(entry);
                bench_sound.play('click');
                break;
            }
            case 'note': is_note_open.value = !is_note_open.value; bench_sound.play(is_note_open.value ? 'panel_open' : 'panel_close'); break;
        }
    }

    /** A caption over the room for a moment. */
    function announce(entry: Achievement): void {
        toasts.value = [...toasts.value.filter(other => other.id !== entry.id), entry];
        window.setTimeout(() => { toasts.value = toasts.value.filter(other => other !== entry); }, TOAST_MS);
    }

    // A workshop loaded for the first time in this browser counts what is already done as seen: no burst of old news.
    watch(() => store.workshop, workshop => {
        if (workshop === null) return;
        const done = earned(workshop);
        const seen = load_seen();
        const fresh = seen === null ? [] : done.filter(entry => !seen.has(entry.id));
        if (seen !== null && fresh.length === 0) return;
        save_seen(new Set([...(seen ?? []), ...done.map(entry => entry.id)]));
        for (const entry of fresh) {
            announce(entry);
            bench_sound.play('success');
        }
    }, { immediate: true });

    /** A tool of the rail used on a thing: the same command the card's list sends. */
    async function handle_tool(tool: RailTool, item_id: string, machine_id: string): Promise<void> {
        const target = store.workshop?.items[item_id];
        if (target === undefined && tool !== 'wrench' && !is_instrument(tool)) { announce({ id: 'refusal', title: `${TOOL_WORDS[tool]}: choose a block on the bed first.`, detail: '' }); return; }
        const machine = store.workshop?.items[machine_id];
        if (is_instrument(tool)) {
            bench_sound.play('click');
            const reading = machine === undefined ? null : await hands.read(tool, machine);
            if (reading !== null) announce({ id: 'reading', title: reading, detail: '' });
            return;
        }
        const done = use_tool(tool, target, Object.values(store.workshop?.items ?? {}).filter(item => item !== undefined), machine_id);
        if ('refusal' in done) { bench_sound.play('refuse'); announce({ id: 'refusal', title: done.refusal, detail: '' }); return; }
        const sent = await store.send(['hold' in done ? { set_hold: done.hold } : { set_tight: done.tight }]);
        bench_sound.play(sent.is_ok ? 'tighten' : 'refuse');
    }

    function absent(): RailTool[] {
        return absent_tools(Object.values(store.workshop?.items ?? {}).filter(item => item !== undefined));
    }

    function instruments(machine_id: string): Instrument[] {
        const machine = store.workshop?.items[machine_id];
        const all = Object.values(store.workshop?.items ?? {}).filter(item => item !== undefined);
        return machine === undefined ? [] : instruments_for(machine, all, store.is_printer(machine));
    }

    /** The name tag being written on, where the thing is. */
    const tag = ref<{ item_id: string; name: string; x: number; y: number } | null>(null);
    function write_tag(item_id: string, at: { x: number; y: number } | null): void {
        const item = store.workshop?.items[item_id];
        if (item === undefined || at === null) return;
        tag.value = { item_id, name: item.name, x: at.x, y: at.y };
        bench_sound.play('click');
    }
    function save_tag(name: string | null): void {
        const open = tag.value;
        tag.value = null;
        const next = name?.trim() ?? '';
        if (open === null || next === '' || next === open.name) return;
        void store.send([{ rename_item: { item_id: open.item_id, name: next } }]).then(sent => bench_sound.play(sent.is_ok ? 'rename' : 'refuse'));
    }

    return { live_note, directory, refresh_boards, tag, write_tag, save_tag, instruments, hint, is_note_open, toasts, steps, use_prop, show_state, handle_tool, announce, absent };
}
