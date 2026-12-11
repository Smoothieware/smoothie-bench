// Ours
import type { BoardFileView, LibraryTool, ListPage, MaterialView, PinCatalog, PinCatalogEntry, BoardDeclarationsView, ToolFile, ToolImport, MachineSchema } from '@shared-types/generated';
import { is_record } from './guards';

/** A page whose items all pass. */
function is_page<T>(value: unknown, is_item: (item: unknown) => item is T): value is ListPage<T> {
    return is_record(value) && Array.isArray(value.items) && value.items.every(is_item);
}

/** One library tool. */
function is_tool(value: unknown): value is LibraryTool {
    if (!is_record(value) || typeof value.is_builtin !== 'boolean' || !Array.isArray(value.used_by)) return false;
    const tool = value.tool;
    return is_record(tool) && typeof tool.id === 'string' && typeof tool.kind === 'string'
        && typeof tool.diameter_mm === 'number';
}

/** One material. */
function is_material(value: unknown): value is MaterialView {
    return is_record(value) && typeof value.id === 'string' && typeof value.name === 'string'
        && Array.isArray(value.color_srgb) && value.color_srgb.length === 3;
}

/** One board pin. */
function is_pin(value: unknown): value is PinCatalogEntry {
    return is_record(value) && typeof value.name === 'string' && typeof value.capability === 'string'
        && Array.isArray(value.uses);
}

/** `GET /tools`. */
export function is_tool_page(value: unknown): value is ListPage<LibraryTool> {
    return is_page(value, is_tool);
}

/** One tool, as `PUT /tools/{id}` answers. */
export function is_library_tool(value: unknown): value is LibraryTool {
    return is_tool(value);
}

/** One material, as `PUT /materials/{id}` answers. */
export function is_material_view(value: unknown): value is MaterialView {
    return is_material(value);
}

/** `GET /tools/export`. */
export function is_tool_file(value: unknown): value is ToolFile {
    return is_record(value) && Array.isArray(value.tool)
        && value.tool.every((item: unknown) => is_record(item) && typeof item.id === 'string' && typeof item.kind === 'string');
}

/** `POST /tools/import`. */
export function is_tool_import(value: unknown): value is ToolImport {
    return is_record(value) && Array.isArray(value.collisions);
}

/** `GET /materials`. */
export function is_material_page(value: unknown): value is ListPage<MaterialView> {
    return is_page(value, is_material);
}

/** `GET /machines/pin_catalog`. */
export function is_pin_catalog(value: unknown): value is PinCatalog {
    return is_record(value) && Array.isArray(value.pins) && value.pins.every(is_pin);
}

/** A board file as the API serves it. */
export function is_board_file(value: unknown): value is BoardFileView {
    return is_record(value) && typeof value.text === 'string' && typeof value.etag === 'string';
}

/** What a running firmware declared. */
export function is_board_declarations(value: unknown): value is BoardDeclarationsView {
    if (typeof value !== 'object' || value === null) return false;
    const found = value as Partial<BoardDeclarationsView>;
    return Array.isArray(found.pins) && found.pins.every(pin => typeof pin === 'string') && Array.isArray(found.actuators)
        && found.actuators.every(item => typeof item?.actuator === 'number' && typeof item.steps_per_mm === 'number');
}

/** The field schema with the new-heater defaults. */
export function is_machine_schema(value: unknown): value is MachineSchema {
    if (typeof value !== 'object' || value === null) return false;
    const found = value as Partial<MachineSchema>;
    return Array.isArray(found.fields) && Array.isArray(found.heater_defaults)
        && found.heater_defaults.every(item => typeof item?.kind === 'string' && typeof item.thermal === 'object');
}
