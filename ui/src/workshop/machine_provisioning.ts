// Ours
import type { Item } from '@shared-types/generated';
import type { Services } from '../services';
import { fail, ok } from '../services/result';
import type { ServiceResult } from '../services/result';

/** What unboxing a machine created. */
export interface ProvisionedMachine { machine_id: string; board_ids: string[] }

/**
 * Creates the machine definition and board of a machine item from its template, through the existing
 * endpoints (plan 20 section 20.5, "Unboxed"). The server derives the definition id from the name, which includes the item id.
 */
export async function provision_machine(services: Services, item: Item, template_id: string | undefined): Promise<ServiceResult<ProvisionedMachine>> {
    if (template_id === undefined) {
        return fail({ code: 'workshop.no_template', message: `${item.name} has no machine template yet.`, is_retryable: false });
    }
    const created = await services.definitions.create_from_template({ template_id, name: `${item.name} (${item.item_id})`, create_board: true });
    if (!created.is_ok) return created;
    const boards = await services.boards.list();
    if (!boards.is_ok) return boards;
    const board_ids = boards.value.items.filter(board => board.definition.machine_id === created.value.machine_id).map(board => board.definition.board_id);
    return ok({ machine_id: created.value.machine_id, board_ids });
}

/** The boards of a machine designed in the wizard: the ones its definition already has, otherwise a new one. */
export async function provision_design(services: Services, item: Item, machine_id: string): Promise<ServiceResult<ProvisionedMachine>> {
    const boards = await services.boards.list();
    if (!boards.is_ok) return boards;
    const existing = boards.value.items.filter(board => board.definition.machine_id === machine_id).map(board => board.definition.board_id);
    if (existing.length > 0) return ok({ machine_id, board_ids: existing });
    const created = await services.boards.create({
        board_id: null, machine_id, name: `${item.name} (${item.item_id})`, sd: null, ports: null,
        autostart: false, initial_files: 'generate', acknowledge_lan_exposure: false,
    });
    return created.is_ok ? ok({ machine_id, board_ids: [created.value.definition.board_id] }) : created;
}
