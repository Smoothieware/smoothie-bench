/** What a typed number means, or why it cannot be used. An empty text is null when the field allows it. */
export function read_number(parameters: { text: string; min?: number; max?: number; is_nullable?: boolean }):
    { is_ok: true; value: number | null } | { is_ok: false; error: string } {
    const text = parameters.text.trim().replace(',', '.');
    if (text === '') {
        return parameters.is_nullable === true ? { is_ok: true, value: null } : { is_ok: false, error: 'Enter a number.' };
    }
    const value = Number(text);
    if (!Number.isFinite(value)) return { is_ok: false, error: 'Not a number.' };
    if (parameters.min !== undefined && value < parameters.min) {
        return { is_ok: false, error: `At least ${parameters.min}.` };
    }
    if (parameters.max !== undefined && value > parameters.max) {
        return { is_ok: false, error: `At most ${parameters.max}.` };
    }
    return { is_ok: true, value };
}
