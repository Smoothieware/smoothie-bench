// External
import { defineStore } from 'pinia';
import { computed, ref, shallowRef } from 'vue';

// Ours
import type { BoardView, CreateBoardRequest, FirmwareView } from '@shared-types/generated';
import { board_problem } from '../format/board_state';
import type { BoardProblem } from '../format/board_state';
import { use_services } from '../services';
import type { BoardAction } from '../services/BoardService';

/** The simulated boards and what the last request about each one answered. */
export const use_boards_store = defineStore('boards', () => {
    const services = use_services();
    const boards = shallowRef<BoardView[]>([]);
    const firmware = shallowRef<FirmwareView | null>(null);
    const problems = ref<Record<string, BoardProblem>>({});
    const busy = ref<Record<string, boolean>>({});
    const is_loaded = ref(false);
    const error = ref<string | null>(null);
    const followers = new Set<symbol>();
    let stop_following: (() => void) | null = null;
    const sorted = computed(() => [...boards.value].sort((a, b) =>
        a.definition.board_id.localeCompare(b.definition.board_id, undefined, { numeric: true })));
    const lan_exposed_boards = computed(() => sorted.value.filter(board => board.is_lan_exposed));
    const has_board_problem = computed(() => boards.value.some(board => ['crashed', 'failed'].includes(board.status.state)));

    /** Puts one board's newest view in the list. */
    function put(board: BoardView): void {
        const id = board.definition.board_id;
        boards.value = [...boards.value.filter(item => item.definition.board_id !== id), board];
    }

    /** Reads the boards and the firmware state. */
    async function load(): Promise<void> {
        const [listed, built] = await Promise.all([services.boards.list(), services.boards.firmware()]);
        if (listed.is_ok) {
            boards.value = listed.value.items;
            is_loaded.value = true;
        }
        if (built.is_ok) firmware.value = built.value;
        error.value = listed.is_ok ? null : listed.error.message;
    }

    /** Follows board changes over the socket; call the result to stop. */
    function follow(): () => void {
        const follower = Symbol();
        followers.add(follower);
        if (stop_following === null) {
            services.ws.connect();
            stop_following = services.ws.subscribe({ kind: 'boards' }, {
                on_board_status: put,
                on_gap: () => { void load(); },
            });
        }
        return () => {
            if (!followers.delete(follower) || followers.size !== 0) return;
            stop_following?.();
            stop_following = null;
        };
    }

    /** Starts, stops or restarts a board; a refusal is kept for its row. */
    async function act(board_id: string, action: BoardAction): Promise<void> {
        if (busy.value[board_id]) return;
        busy.value[board_id] = true;
        delete problems.value[board_id];
        try {
            const result = await services.boards.act(board_id, action);
            if (result.is_ok) put(result.value);
            else problems.value[board_id] = board_problem(result.error);
        } finally {
            // A request that throws (the connection dropped mid-call) must not leave the board's buttons busy for ever.
            busy.value[board_id] = false;
        }
    }

    /** Creates a board; the answer is its id, or the reason it was refused. */
    async function create(request: CreateBoardRequest): Promise<{ board_id: string | null; refusal: string | null }> {
        const result = await services.boards.create(request);
        if (!result.is_ok) return { board_id: null, refusal: result.error.message };
        put(result.value);
        return { board_id: result.value.definition.board_id, refusal: null };
    }

    /** Moves the first two redirects (HTTP, WebSocket) to the typed host ports; zero keeps the assigned one. Answers a refusal. */
    async function set_host_ports(board_id: string, host_ports: number[]): Promise<string | null> {
        const board = boards.value.find(item => item.definition.board_id === board_id);
        if (!board) return null;
        const ports = board.definition.ports;
        const redirects = ports.redirects.map((item, index) => ({ ...item, host_port: host_ports[index] || item.host_port }));
        const result = await services.boards.set_ports(board_id, { ports: { ...ports, redirects }, acknowledge_lan_exposure: false }, false);
        if (!result.is_ok) {
            const text = `The board was created, but its ports were not changed: ${result.error.message}`;
            problems.value[board_id] = { text, is_config: false, line: null };
            return text;
        }
        put(result.value);
        return null;
    }

    /** Deletes a stopped board. */
    async function remove(board_id: string, is_purge: boolean): Promise<void> {
        const result = await services.boards.remove(board_id, is_purge);
        if (result.is_ok) {
            boards.value = boards.value.filter(item => item.definition.board_id !== board_id);
            delete problems.value[board_id];
        } else {
            problems.value[board_id] = board_problem(result.error);
        }
    }

    return { boards: sorted, firmware, problems, busy, is_loaded, error, lan_exposed_boards, has_board_problem, load, follow, act, create, remove, set_host_ports };
});
