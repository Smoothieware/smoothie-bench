// External
import type {
    BoardNetwork, BoardView, CreateBoardRequest, FirmwareLogPage, FirmwareView, ListPage, PortMap, PortValidation, SetPortsRequest,
} from '@shared-types/generated';

// Ours
import type { ApiService } from './ApiService';
import { is_board_page, is_board_view, is_firmware_view, is_log_page, is_port_validation } from './board_guards';
import type { ServiceResult } from './result';

/** What can be asked of a board's processes. */
export type BoardAction = 'start' | 'stop' | 'restart';

/** The simulated boards: list, create, delete and run them. */
export class BoardService {
    /** @param api the HTTP client. */
    public constructor(private readonly api: ApiService) {}

    /** `GET /boards`. */
    public list(): Promise<ServiceResult<ListPage<BoardView>>> {
        return this.api.request({ method: 'GET', path: '/boards', guard: is_board_page });
    }

    /** `GET /boards/{id}/network`. */
    public network(board_id: string): Promise<ServiceResult<BoardNetwork>> {
        const guard = (value: unknown): value is BoardNetwork => typeof (value as BoardNetwork | null)?.is_ready === 'boolean';
        return this.api.request({ method: 'GET', path: `/boards/${encodeURIComponent(board_id)}/network`, guard });
    }

    /** `POST /boards`. */
    public create(request: CreateBoardRequest): Promise<ServiceResult<BoardView>> {
        return this.api.request({ method: 'POST', path: '/boards', guard: is_board_view, body: request });
    }

    /** `POST /boards/{id}/start`, `/stop` or `/restart`. */
    public act(board_id: string, action: BoardAction): Promise<ServiceResult<BoardView>> {
        return this.api.request({ method: 'POST', path: `/boards/${encodeURIComponent(board_id)}/${action}`, guard: is_board_view, body: {} });
    }

    /** `DELETE /boards/{id}`: with `is_purge` the card files go too, otherwise they move to `fleet/removed/`. */
    public remove(board_id: string, is_purge: boolean): Promise<ServiceResult<undefined>> {
        return this.api.request({
            method: 'DELETE', path: `/boards/${encodeURIComponent(board_id)}${is_purge ? '?purge=true' : ''}`,
            guard: (value: unknown): value is undefined => value === undefined, is_empty_allowed: true,
        });
    }

    /** `PUT /boards/{id}/ports`: used at the next start, or at once with `is_restart`. */
    public set_ports(board_id: string, request: SetPortsRequest, is_restart: boolean): Promise<ServiceResult<BoardView>> {
        return this.api.request({
            method: 'PUT', path: `/boards/${encodeURIComponent(board_id)}/ports${is_restart ? '?apply=restart' : ''}`,
            guard: is_board_view, body: request,
        });
    }

    /** `POST /boards/validate_ports`. */
    public validate_ports(board_id: string, ports: PortMap): Promise<ServiceResult<PortValidation>> {
        return this.api.request({ method: 'POST', path: '/boards/validate_ports', guard: is_port_validation, body: { board_id, ports } });
    }

    /** `GET /boards/{id}/firmware_log`: the newest lines after a known cursor. */
    public log(board_id: string, options: { lines: number; since_seq?: number; signal?: AbortSignal }): Promise<ServiceResult<FirmwareLogPage>> {
        const query = new URLSearchParams({ lines: String(options.lines) });
        if (options.since_seq !== undefined) query.set('since_seq', String(options.since_seq));
        return this.api.request({
            method: 'GET', path: `/boards/${encodeURIComponent(board_id)}/firmware_log?${query}`,
            guard: is_log_page, signal: options.signal,
        });
    }

    /** `GET /firmware`: whether the board firmware executable can be started. */
    public firmware(signal?: AbortSignal): Promise<ServiceResult<FirmwareView>> {
        return this.api.request({ method: 'GET', path: '/firmware', guard: is_firmware_view, signal });
    }
}
