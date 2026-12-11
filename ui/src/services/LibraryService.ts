// Ours
import type { BoardFileView, LibraryTool, ListPage, MaterialView, PinCatalog, BoardDeclarationsView, MachineSchema, ToolDefinition, ToolFile, ToolImport, MaterialEntry } from '@shared-types/generated';
import type { ApiService } from './ApiService';
import { is_board_declarations, is_board_file, is_machine_schema, is_library_tool, is_material_view, is_tool_file, is_tool_import, is_material_page, is_pin_catalog, is_tool_page } from './library_guards';
import type { ServiceResult } from './result';

/** The guard of an answer without a body. */
const is_nothing = (value: unknown): value is undefined => value === undefined;

/** What the builder's pickers read: tools, materials, board pins and board config files. */
export class LibraryService {
    /** Creates the service on the API client. */
    public constructor(private readonly api: ApiService) {}

    /** `GET /tools`. */
    public tools(): Promise<ServiceResult<ListPage<LibraryTool>>> {
        return this.api.request({ method: 'GET', path: '/tools', guard: is_tool_page });
    }

    /** `PUT /tools/{id}`: creates or replaces a user tool. */
    public put_tool(tool: ToolDefinition): Promise<ServiceResult<LibraryTool>> {
        return this.api.request({ method: 'PUT', path: `/tools/${encodeURIComponent(tool.id)}`, guard: is_library_tool, body: tool });
    }

    /** `DELETE /tools/{id}`. */
    public delete_tool(id: string): Promise<ServiceResult<undefined>> {
        return this.api.request({ method: 'DELETE', path: `/tools/${encodeURIComponent(id)}`, guard: is_nothing, is_empty_allowed: true });
    }

    /** `GET /tools/export`: the user's own tools. */
    public export_tools(): Promise<ServiceResult<ToolFile>> {
        return this.api.request({ method: 'GET', path: '/tools/export', guard: is_tool_file });
    }

    /** `POST /tools/import`. */
    public import_tools(file: ToolFile): Promise<ServiceResult<ToolImport>> {
        return this.api.request({ method: 'POST', path: '/tools/import', guard: is_tool_import, body: file });
    }

    /** `PUT /materials/{name}`: creates or replaces a user material. */
    public put_material(entry: MaterialEntry): Promise<ServiceResult<MaterialView>> {
        return this.api.request({ method: 'PUT', path: `/materials/${encodeURIComponent(entry.name)}`, guard: is_material_view, body: entry });
    }

    /** `DELETE /materials/{id}`. */
    public delete_material(id: string): Promise<ServiceResult<undefined>> {
        return this.api.request({ method: 'DELETE', path: `/materials/${encodeURIComponent(id)}`, guard: is_nothing, is_empty_allowed: true });
    }

    /** `GET /materials`. */
    public materials(): Promise<ServiceResult<ListPage<MaterialView>>> {
        return this.api.request({ method: 'GET', path: '/materials', guard: is_material_page });
    }

    /** `GET /boards/{id}/declarations`: what the running firmware declared. */
    public declarations(board_id: string): Promise<ServiceResult<BoardDeclarationsView>> {
        return this.api.request({ method: 'GET', path: `/boards/${encodeURIComponent(board_id)}/declarations`, guard: is_board_declarations });
    }

    /** `GET /machines/schema`: field limits and the defaults of new devices. */
    public schema(): Promise<ServiceResult<MachineSchema>> {
        return this.api.request({ method: 'GET', path: '/machines/schema', guard: is_machine_schema });
    }

    /** `GET /machines/pin_catalog`: with a board, also what its config uses each pin for. */
    public pin_catalog(board_id: string | null): Promise<ServiceResult<PinCatalog>> {
        const query = board_id === null ? '' : `?board_id=${encodeURIComponent(board_id)}`;
        return this.api.request({ method: 'GET', path: `/machines/pin_catalog${query}`, guard: is_pin_catalog });
    }

    /** `GET /boards/:id/config`. */
    public board_config(board_id: string): Promise<ServiceResult<BoardFileView>> {
        return this.api.request({
            method: 'GET', path: `/boards/${encodeURIComponent(board_id)}/config`, guard: is_board_file,
        });
    }
}
