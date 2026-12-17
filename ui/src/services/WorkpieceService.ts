// Ours
import { decode_heightfield, type Heightfield } from '../format/heightfield';
import type {
    ListPage,
    TileList,
    MaterialView,
    WorkpieceCreate, WorkpiecePatch,
    WorkpieceEstimate,
    WorkpieceJournal,
    WorkpieceSummary,
} from '@shared-types/generated';
import { parse_tile_id } from '../format/tile_columns';
import type { ApiService, BinaryBody } from './ApiService';
import {
    is_material_page,
    is_tile_list,
    is_workpiece_estimate,
    is_workpiece_journal,
    is_workpiece_page,
    is_workpiece_summary,
} from './guards';
import { is_plotter_sheet } from './plotter_guards';
import type { PlotterSheet } from './plotter_guards';
import { CLIENT_ERROR_CODES, fail } from './result';
import type { ServiceResult } from './result';

/** Request body of the batched tile read (spec 06). */
export interface TileBatchBody {
    tiles: string[];
    if_none_match: Record<string, string>;
    representation: 'heightfield';
}

/** `POST /workpieces/estimate` answer (generated from the Rust contract). */
export type { WorkpieceEstimate };

/** Export formats of `GET .../export`. */
export type ExportFormat = 'stl' | 'sbwp' | 'heightmap_png';

/** Percent-encodes one path segment. */
function segment(value: string): string {
    return encodeURIComponent(value);
}

/** A stock request as sent: JSON, or a form with the mesh file (spec 06 6.14.8). */
function stock_body(create: WorkpieceCreate, mesh: File | null): WorkpieceCreate | FormData {
    if (mesh === null) return create;
    const form = new FormData();
    form.set('request', JSON.stringify(create));
    form.set('file', mesh);
    return form;
}

/** The box around a workpiece's material, mm. */
export interface MaterialBounds { min_mm: [number, number, number]; max_mm: [number, number, number] }

function is_material_bounds(value: unknown): value is MaterialBounds {
    const is_point = (point: unknown): boolean => Array.isArray(point) && point.length === 3 && point.every(part => typeof part === 'number');
    return typeof value === 'object' && value !== null && 'min_mm' in value && 'max_mm' in value && is_point(value.min_mm) && is_point(value.max_mm);
}

/** Typed access to the workpiece routes (spec 06 6.14); components reach it through the `workpiece` store. */
export class WorkpieceService {
    private readonly api: ApiService;

    /** Creates the service over the shared HTTP client. */
    public constructor(api: ApiService) {
        this.api = api;
    }

    /** Path of one session's workpiece collection. */
    private base(session_id: string): string {
        return `/sessions/${segment(session_id)}/workpieces`;
    }

    /** `GET /materials`: the material table (colour per `MaterialId` byte). */
    public materials(): Promise<ServiceResult<ListPage<MaterialView>>> {
        return this.api.request({ method: 'GET', path: '/materials', guard: is_material_page });
    }

    /** `GET .../layers/plotter`: the pen strokes drawn on the workpiece's sheet. */
    public plotter_strokes(session_id: string, workpiece_id: string): Promise<ServiceResult<PlotterSheet>> {
        return this.api.request({
            method: 'GET', path: `${this.base(session_id)}/${segment(workpiece_id)}/layers/plotter`, guard: is_plotter_sheet,
        });
    }

    /** `GET .../layers/dose`: the laser dose map, J/mm² in `top`; the `mark` view holds darkening, 0 to 1. */
    public async dose_map(session_id: string, workpiece_id: string, view: 'dose' | 'mark' = 'dose'): Promise<ServiceResult<Heightfield>> {
        const body = await this.api.request_bytes(`${this.base(session_id)}/${segment(workpiece_id)}/layers/dose${view === 'mark' ? '?view=mark' : ''}`);
        return body.is_ok ? decode_heightfield(body.value.bytes) : body;
    }

    /** `POST /sessions/:id/workpieces`; mesh stock sends its file along. */
    public create(session_id: string, body: WorkpieceCreate, mesh: File | null = null): Promise<ServiceResult<WorkpieceSummary>> {
        return this.api.request({
            method: 'POST', path: this.base(session_id), guard: is_workpiece_summary, body: stock_body(body, mesh),
        });
    }

    /** `PATCH /sessions/:id/workpieces/:wid`: renames, moves or reports the hold of a workpiece. */
    public update(session_id: string, workpiece_id: string, patch: WorkpiecePatch): Promise<ServiceResult<WorkpieceSummary>> {
        return this.api.request({ method: 'PATCH', path: `${this.base(session_id)}/${segment(workpiece_id)}`, guard: is_workpiece_summary, body: patch });
    }

    /** `POST /workshops/:id/parts/:item/keep`: saves the shape of a workshop item's workpiece. */
    public keep_part(workshop_id: string, item_id: string, session_id: string, from_workpiece: string | null = null): Promise<ServiceResult<void>> {
        return this.api.request<void>({
            method: 'POST', path: this.part_path(workshop_id, item_id, 'keep', session_id) + (from_workpiece === null ? '' : `&from=${segment(from_workpiece)}`),
            guard: (value: unknown): value is void => value === undefined, is_empty_allowed: true,
        });
    }

    /** `POST /workshops/:id/parts/:item/restore`: puts a saved shape back; no value (204) when none was saved. */
    public restore_part(workshop_id: string, item_id: string, session_id: string, origin_in_machine_mm: readonly number[], material: string | null = null, newer_only = false): Promise<ServiceResult<WorkpieceSummary | undefined>> {
        return this.api.request<WorkpieceSummary | undefined>({
            method: 'POST', path: this.part_path(workshop_id, item_id, 'restore', session_id), is_empty_allowed: true, body: { origin_in_machine_mm, ...(material === null ? {} : { material }), ...(newer_only ? { newer_only } : {}) },
            guard: (value: unknown): value is WorkpieceSummary | undefined => value === undefined || is_workpiece_summary(value),
        });
    }

    private part_path(workshop_id: string, item_id: string, action: 'keep' | 'restore', session_id: string): string {
        return `/workshops/${segment(workshop_id)}/parts/${segment(item_id)}/${action}?session=${segment(session_id)}`;
    }

    /** `GET /sessions/:id/workpieces`. */
    public list(session_id: string, signal?: AbortSignal): Promise<ServiceResult<ListPage<WorkpieceSummary>>> {
        return this.api.request({ method: 'GET', path: this.base(session_id), guard: is_workpiece_page, signal });
    }

    /** `GET /sessions/:id/workpieces/:wid`. */
    public get(session_id: string, workpiece_id: string, signal?: AbortSignal): Promise<ServiceResult<WorkpieceSummary>> {
        return this.api.request({
            method: 'GET', path: `${this.base(session_id)}/${segment(workpiece_id)}`, guard: is_workpiece_summary, signal,
        });
    }

    /** `GET .../material_bounds`: the box around the material; no value (204) when the workpiece is empty. */
    public material_bounds(session_id: string, workpiece_id: string): Promise<ServiceResult<MaterialBounds | undefined>> {
        return this.api.request<MaterialBounds | undefined>({
            method: 'GET', path: `${this.base(session_id)}/${segment(workpiece_id)}/material_bounds`, is_empty_allowed: true,
            guard: (value: unknown): value is MaterialBounds | undefined => value === undefined || is_material_bounds(value),
        });
    }

    /** `DELETE /sessions/:id/workpieces/:wid` (204). */
    public remove(session_id: string, workpiece_id: string): Promise<ServiceResult<void>> {
        return this.api.request<void>({
            method: 'DELETE',
            path: `${this.base(session_id)}/${segment(workpiece_id)}`,
            guard: (value: unknown): value is void => value === undefined,
            is_empty_allowed: true,
        });
    }

    /** `POST /sessions/:id/workpieces/:wid/remove_body`: takes out the loose piece around `seed_mm`; 204. */
    public remove_body(session_id: string, workpiece_id: string, seed_mm: [number, number, number]): Promise<ServiceResult<void>> {
        return this.api.request<void>({
            method: 'POST', path: `${this.base(session_id)}/${segment(workpiece_id)}/remove_body`, body: { seed_mm },
            guard: (_value: unknown): _value is void => true, is_empty_allowed: true,
        });
    }

    /** `POST /sessions/:id/workpieces/:wid/reset`. */
    public reset(session_id: string, workpiece_id: string): Promise<ServiceResult<WorkpieceSummary>> {
        return this.api.request({
            method: 'POST', path: `${this.base(session_id)}/${segment(workpiece_id)}/reset`, guard: is_workpiece_summary,
        });
    }

    /** `GET .../tiles?axis=z`: the allocated Z tiles. */
    public list_tiles(session_id: string, workpiece_id: string, signal?: AbortSignal): Promise<ServiceResult<TileList>> {
        return this.api.request({
            method: 'GET', path: `${this.base(session_id)}/${segment(workpiece_id)}/tiles?axis=z`, guard: is_tile_list, signal,
        });
    }

    /** Path of one tile's heightfield (the tile id is `z/level/u/v/w`); `null` for another axis or a malformed id. */
    public heightfield_path(session_id: string, workpiece_id: string, tile: string): string | null {
        if (parse_tile_id(tile)?.axis !== 'z') {
            return null;
        }
        return `${this.base(session_id)}/${segment(workpiece_id)}/tiles/${tile}/heightfield`;
    }

    /** `POST .../tiles:batch` (heightfield representation): the path of one batched read of Z tiles. */
    public heightfield_batch_path(session_id: string, workpiece_id: string): string {
        return `${this.base(session_id)}/${segment(workpiece_id)}/tiles:batch`;
    }

    /** JSON body of a batched heightfield read; `if_none_match` maps a tile id to the entity tag already held. */
    public heightfield_batch_body(tiles: readonly string[], if_none_match: Readonly<Record<string, string>>): TileBatchBody {
        return { tiles: [...tiles], if_none_match: { ...if_none_match }, representation: 'heightfield' };
    }

    /** `GET .../tiles/z/L/U/V/W/heightfield`: raw `SBHF` bytes. */
    public get_heightfield(
        session_id: string, workpiece_id: string, tile: string, signal?: AbortSignal,
    ): Promise<ServiceResult<BinaryBody>> {
        const path = this.heightfield_path(session_id, workpiece_id, tile);
        if (path === null) {
            return Promise.resolve(fail({
                code: CLIENT_ERROR_CODES.invalid_request, message: `tile id ${tile} is not a z tile`, is_retryable: false,
            }));
        }
        return this.api.request_bytes(path, signal);
    }

    /** Reads the version 2 interval tile for developer inspection. */
    public get_tile_intervals(options: {
        session_id: string; workpiece_id: string; tile_id: string; signal: AbortSignal;
    }): Promise<ServiceResult<BinaryBody>> {
        if (parse_tile_id(options.tile_id) === null) {
            return Promise.resolve(fail({ code: CLIENT_ERROR_CODES.invalid_request, message: 'Enter a tile id such as z/0/0/0/0.', is_retryable: false }));
        }
        const path = `${this.base(options.session_id)}/${segment(options.workpiece_id)}/tiles/${options.tile_id}`;
        return this.api.request_bytes(path, options.signal);
    }

    /** `GET .../journal?since=N&limit=M`. */
    public get_journal(
        session_id: string, workpiece_id: string, since: number, limit: number, signal?: AbortSignal,
    ): Promise<ServiceResult<WorkpieceJournal>> {
        return this.api.request({
            method: 'GET',
            path: `${this.base(session_id)}/${segment(workpiece_id)}/journal?since=${Math.max(0, Math.floor(since))}&limit=${limit}`,
            guard: is_workpiece_journal,
            signal,
        });
    }

    /** The current surface of a workpiece as STL bytes (the export, read into memory). */
    public surface(session_id: string, workpiece_id: string, options?: { level: number; signal: AbortSignal }): Promise<ServiceResult<BinaryBody>> {
        const level = options ? `&level=${options.level}` : '';
        return this.api.request_bytes(`${this.base(session_id)}/${segment(workpiece_id)}/export?format=stl${level}`, options?.signal);
    }

    /** Download link of an export (a plain link: the browser saves the file). */
    public export_url(session_id: string, workpiece_id: string, format: ExportFormat, level?: number): string {
        return this.api.url_for(`${this.base(session_id)}/${segment(workpiece_id)}/export?format=${format}${level === undefined ? '' : `&level=${level}`}`);
    }

    /** `POST /workpieces/estimate`. */
    public estimate(
        body: WorkpieceCreate, signal?: AbortSignal, mesh: File | null = null,
    ): Promise<ServiceResult<WorkpieceEstimate>> {
        return this.api.request({
            method: 'POST', path: '/workpieces/estimate', guard: is_workpiece_estimate, body: stock_body(body, mesh), signal,
        });
    }
}
