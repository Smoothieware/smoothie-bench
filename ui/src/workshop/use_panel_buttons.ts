// External
import { onBeforeUnmount, watch } from 'vue';

// Ours
import type { BoardView, PeripheralView } from '@shared-types/generated';
import { use_services } from '../services';
import type { BoardConnection } from '../services/BoardControlService';
import { use_control_screen_store } from '../stores/control_screen';
import { use_workshop_store } from '../stores/workshop';
import { board_endpoints } from './control_screen';
import { panel_command } from './panel_actions';
import { powered_target } from './links';
import { STATUS, parse_status } from './control_commands';
import { parse_report } from './status_report';

interface Pending {
    close: () => void;
}

/** A button operates the board under the finger even if a different screen is docked. */
export function use_panel_buttons(directory: () => ReadonlyMap<string, BoardView> | undefined, expected: () => string | undefined) {
    const control = use_control_screen_store();
    const store = use_workshop_store();
    const services = use_services();
    const pending = new Map<string, Pending>();
    const last_session = new Map<string, string>();

    /** The closed dock still needs to explain a refusal. */
    function tell(id: string, text: string): void {
        if (control.is_open && (!control.machine_id || control.machine_id === id)) control.notice = text;
        else store.announcement = { text };
    }

    /** Resolve at most one press per machine at a time. Never queue a late toggle. */
    async function press(id: string, name: string): Promise<void> {
        if (panel_command(name, true) === null) {
            tell(id, `The ${name.replaceAll('_', ' ')} button has no function on this simulated board.`);
            return;
        }
        const item = store.workshop?.items[id];
        const target = powered_target(item ?? null);
        if (!target || !item || item.location === 'trash') { tell(id, 'Switch the machine on to use its panel.'); return; }
        if (pending.has(id)) { tell(id, 'Waiting for the previous panel button.'); return; }
        const { board_id } = target;
        if (control.machine_id === id || !control.machine_id) control.notice = null;
        let connection: BoardConnection | null = null;
        const request = new AbortController();
        let sent = false;
        /** The board acknowledged the line. That is transport success only; completion needs an observation. */
        let is_acknowledged = false;
        let confirm: ReturnType<typeof setInterval> | null = null;
        const operation: Pending = { close: () => {
            if (pending.get(id) !== operation) return;
            pending.delete(id);
            request.abort();
            clearTimeout(timer);
            if (confirm !== null) clearInterval(confirm);
            connection?.close();
        } };
        const timer = setTimeout(() => {
            operation.close();
            tell(id, is_acknowledged ? `The board acknowledged the ${name.replaceAll('_', ' ')} command but the machine has not shown the change. Check its state before repeating.`
                : sent ? 'No confirmation from the board. Check its state before repeating.' : 'The board did not answer the panel.');
        }, 6000);
        pending.set(id, operation);

        /** Power loss and removal invalidate even a handshake already in flight. */
        const active = (session?: string): boolean => {
            if (pending.get(id) !== operation) return false;
            const now = store.workshop?.items[id];
            const boards = directory();
            if (!now || now.location === 'trash' || powered_target(now)?.board_id !== board_id ||
                (session && boards && boards.get(board_id)?.session_id !== session)) {
                operation.close();
                return false;
            }
            return true;
        };
        const refuse = (message: string): void => {
            if (!active()) return;
            operation.close();
            tell(id, message);
        };

        try {
            const boards = directory();
            const board = boards ? boards.get(board_id) : await store.find_board(board_id);
            if (!active()) return;
            const session = board?.session_id;
            if (!board || !session || board.status.state !== 'running') return refuse('The board is not running yet.');
            if (expected() && session !== expected()) return refuse('The board is now attached to a different session.');
            const ws = board_endpoints(board).ws;
            if (!ws) return refuse('This board has no control socket.');
            const key = `${id}:${name}`;
            // Pause reads the firmware's hold state later; fan and bed read the simulated output now. A cached lamp state
            // may decorate the button but never supplies the prior value of a state-changing command.
            let was_on = false;
            if (name !== 'pause') {
                const state = await services.api.get_state(session, request.signal);
                if (!active(session)) return;
                if (!state.is_ok) return refuse(state.error.message);
                const observed = observed_output(name, state.value.machine?.peripherals ?? []);
                if (observed === null) return refuse(`This machine reports no ${name} output, so its current state is unknown.`);
                was_on = observed;
            }
            if (!active(session)) return;
            let turn_on = !was_on;
            const accept = (): void => {
                last_session.set(key, session);
                control.button_on = { ...control.button_on, [key]: turn_on };
                operation.close();
            };
            const observe = async (): Promise<void> => {
                if (!active(session) || observing) return;
                observing = true;
                const state = await services.api.get_state(session, request.signal);
                observing = false;
                if (!active(session) || !state.is_ok) return;
                if (observed_output(name, state.value.machine?.peripherals ?? []) === turn_on) accept();
            };
            let observing = false;
            connection = services.board_control.connect(ws, {
                on_open: () => { if (active(session)) connection?.send(STATUS); },
                on_text: text => {
                    if (!active(session)) return;
                    const state = parse_status(text);
                    if (sent) {
                        if (/\b(error|alarm|failed)\b/i.test(text)) return refuse(text.trim());
                        if (name === 'pause') {
                            if (state && state !== 'unknown' && (state === 'hold') === turn_on) accept();
                        } else if (/^ok\b/im.test(text) && !is_acknowledged) {
                            is_acknowledged = true;
                            // Completion is the simulated output showing the requested state, not the acknowledgement.
                            confirm = setInterval(() => { void observe(); }, 300);
                            void observe();
                        }
                        return;
                    }
                    if (!state) return;
                    if (state === 'alarm') return refuse('The board is in alarm. Check its control screen.');
                    if (name === 'pause') turn_on = state !== 'hold';
                    if (name === 'bed') {
                        const bed = parse_report(text)?.temperatures.find(one => /^(b|bed)$/i.test(one.name));
                        if (bed) turn_on = bed.target_c <= 0;
                    }
                    const command = panel_command(name, turn_on);
                    if (!command) return refuse('No command for this button.');
                    sent = true;
                    connection?.send(command);
                    if (name === 'pause' && active(session)) {
                        // Only query status again. Repeating the toggle could undo the player's press.
                        confirm = setInterval(() => { if (active(session)) connection?.send(STATUS); }, 300);
                        connection?.send(STATUS);
                    }
                },
                on_close: reason => refuse(`Panel connection closed. ${reason}`),
            });
        } catch (error) {
            refuse(error instanceof Error ? error.message : 'Panel connection failed.');
        }
    }

    watch(() => control.press, next => { if (next) void press(next.machine_id, next.name); }, { flush: 'sync' });
    watch(() => control.machine_id, () => { control.notice = null; });
    onBeforeUnmount(() => { for (const operation of pending.values()) operation.close(); });
}

/** Feedback from other hosts wins over the previous local press. Heater duty alone is not the target. */
function observed_output(name: string, outputs: readonly PeripheralView[]): boolean | null {
    if (name === 'fan') {
        const fans = outputs.filter(one => one.kind === 'fan');
        const fan = fans.length === 1 ? fans[0] : fans.find(one => one.peripheral_id === 'fan');
        return fan?.is_on ?? null;
    }
    const bed = outputs.find(one => one.kind === 'heater' && /bed/i.test(one.peripheral_id));
    const target = /(?:^|\s)target=([\d.]+)/.exec(bed?.detail ?? '');
    return target ? Number(target[1]) > 0 : null;
}
