// Ours
import type { ShopEntry, CommandOutcome, ListPage, Workshop } from '@shared-types/generated';
import { is_record } from './guards';

/** A finite number. */
function is_number(value: unknown): value is number {
    return typeof value === 'number' && Number.isFinite(value);
}

/** One in-game shop entry. */
function is_catalogue_entry(value: unknown): value is ShopEntry {
    return is_record(value) && typeof value.id === 'string' && typeof value.name === 'string'
        && Array.isArray(value.size_mm) && value.size_mm.length === 3 && value.size_mm.every(is_number)
        && is_number(value.mass_g) && is_record(value.allowed) && typeof value.is_machine === 'boolean';
}

/** `GET /shop/catalogue`. */
export function is_catalogue_page(value: unknown): value is ListPage<ShopEntry> {
    return is_record(value) && Array.isArray(value.items) && value.items.every(is_catalogue_entry);
}

/** One workshop file as the server sends it. */
export function is_workshop(value: unknown): value is Workshop {
    return is_record(value) && typeof value.workshop_id === 'string' && is_number(value.revision)
        && Array.isArray(value.slots) && is_record(value.items) && Array.isArray(value.orders);
}

/** The reply to an accepted command batch, undo or redo. */
export function is_command_outcome(value: unknown): value is CommandOutcome {
    return is_record(value) && is_number(value.revision) && Array.isArray(value.changed);
}
