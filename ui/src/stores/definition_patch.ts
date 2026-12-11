/** Pure, reversible edits of a JSON document addressed by JSON pointers (RFC 6901). */

/** One edit. `set ""` replaces the whole document; `add` appends with a last segment of `-`. */
export type DefinitionPatch =
    | { op: 'set'; path: string; value: unknown }
    | { op: 'add'; path: string; value: unknown }
    | { op: 'remove'; path: string }
    | { op: 'move'; from: string; path: string };

/** An applied edit and the edit that undoes it, or why nothing changed. */
export type PatchResult<T> =
    | { is_ok: true; document: T; inverse: DefinitionPatch }
    | { is_ok: false; error: string };

/** A JSON object or array. */
type Container = Record<string, unknown> | unknown[];

/** Splits a pointer into its unescaped segments. */
export function pointer_segments(path: string): string[] {
    return path.split('/').slice(1).map(part => part.replaceAll('~1', '/').replaceAll('~0', '~'));
}

/** An object or array. */
function is_container(value: unknown): value is Container {
    return typeof value === 'object' && value !== null;
}

/** An object that is not an array. */
function is_record(value: unknown): value is Record<string, unknown> {
    return is_container(value) && !Array.isArray(value);
}

/** An array index within `0..limit`, or null. */
function index_of(segment: string, limit: number): number | null {
    return /^(0|[1-9]\d*)$/.test(segment) && Number(segment) < limit ? Number(segment) : null;
}

/** The value at a pointer; `is_found` tells a missing member from a stored null. */
export function read_pointer(document: unknown, path: string): { is_found: boolean; value: unknown } {
    let value = document;
    for (const segment of pointer_segments(path)) {
        if (Array.isArray(value)) {
            const index = index_of(segment, value.length);
            if (index === null) return { is_found: false, value: undefined };
            value = value[index];
        } else if (is_record(value) && Object.hasOwn(value, segment)) {
            value = value[segment];
        } else {
            return { is_found: false, value: undefined };
        }
    }
    return { is_found: true, value };
}

/** A JSON deep copy. */
export function copy<T>(value: T): T {
    return value === undefined ? value : JSON.parse(JSON.stringify(value)) as T;
}

/**
 * Applies a patch to a copy of `document`, which is never changed. The caller keeps the document's type:
 * the server validates the result.
 */
export function apply_patch<T>(parameters: { document: T; patch: DefinitionPatch }): PatchResult<T> {
    const { document, patch } = parameters;
    if (patch.op === 'set' && patch.path === '') {
        return { is_ok: true, document: copy(patch.value) as T, inverse: { op: 'set', path: '', value: copy(document) } };
    }
    if (patch.op === 'move') return move<T>(document, patch);
    const next = copy(document);
    const cut = patch.path.lastIndexOf('/');
    const parent = read_pointer(next, patch.path.slice(0, Math.max(cut, 0)));
    const last = pointer_segments(patch.path).at(-1);
    if (cut < 0 || last === undefined || !parent.is_found || !is_container(parent.value)) {
        return { is_ok: false, error: `nothing at ${patch.path}` };
    }
    const target = parent.value;
    const prefix = patch.path.slice(0, cut);
    if (Array.isArray(target)) {
        const index = patch.op === 'add' && last === '-' ? target.length
            : index_of(last, patch.op === 'add' ? target.length + 1 : target.length);
        if (index === null) return { is_ok: false, error: `no item at ${patch.path}` };
        const path = `${prefix}/${index}`;
        if (patch.op === 'add') {
            target.splice(index, 0, copy(patch.value));
            return { is_ok: true, document: next, inverse: { op: 'remove', path } };
        }
        if (patch.op === 'remove') {
            const [value] = target.splice(index, 1);
            return { is_ok: true, document: next, inverse: { op: 'add', path, value } };
        }
        const previous = target[index];
        target[index] = copy(patch.value);
        return { is_ok: true, document: next, inverse: { op: 'set', path, value: previous } };
    }
    const exists = Object.hasOwn(target, last);
    const previous = target[last];
    if (patch.op === 'remove') {
        if (!exists) return { is_ok: false, error: `nothing at ${patch.path}` };
        delete target[last];
        return { is_ok: true, document: next, inverse: { op: 'add', path: patch.path, value: previous } };
    }
    target[last] = copy(patch.value);
    const inverse: DefinitionPatch = exists
        ? { op: 'set', path: patch.path, value: previous }
        : { op: 'remove', path: patch.path };
    return { is_ok: true, document: next, inverse };
}

/** Moves an array item or member: a removal followed by an insertion. */
function move<T>(document: T, patch: { from: string; path: string }): PatchResult<T> {
    const found = read_pointer(document, patch.from);
    if (!found.is_found) return { is_ok: false, error: `nothing at ${patch.from}` };
    const removed = apply_patch({ document, patch: { op: 'remove', path: patch.from } });
    if (!removed.is_ok) return removed;
    const added = apply_patch({ document: removed.document, patch: { op: 'add', path: patch.path, value: found.value } });
    if (!added.is_ok) return added;
    const landed = added.inverse.op === 'remove' ? added.inverse.path : patch.path;
    return { is_ok: true, document: added.document, inverse: { op: 'move', from: landed, path: patch.from } };
}

/** Applies several patches as one edit: all of them, or none. The inverses are in undo order. */
export function apply_patches<T>(parameters: { document: T; patches: readonly DefinitionPatch[] }):
    { is_ok: true; document: T; inverses: DefinitionPatch[] } | { is_ok: false; error: string } {
    let document = parameters.document;
    const inverses: DefinitionPatch[] = [];
    for (const patch of parameters.patches) {
        const result = apply_patch({ document, patch });
        if (!result.is_ok) return result;
        document = result.document;
        inverses.unshift(result.inverse);
    }
    return { is_ok: true, document, inverses };
}

/** The patches of a JSON merge patch (RFC 7386) on the document's top-level members, as suggestions send them. */
export function merge_patches(document: unknown, change: Record<string, unknown>): DefinitionPatch[] {
    return Object.entries(change).flatMap(([key, value]): DefinitionPatch[] => {
        const path = `/${key.replaceAll('~', '~0').replaceAll('/', '~1')}`;
        const current = read_pointer(document, path);
        if (value === null) return current.is_found ? [{ op: 'remove', path }] : [];
        if (is_container(value) && !Array.isArray(value) && is_container(current.value) && !Array.isArray(current.value)) {
            return merge_patches(current.value, value).map(inner => ({ ...inner, path: `${path}${inner.path}` }));
        }
        return [{ op: 'set', path, value }];
    });
}
