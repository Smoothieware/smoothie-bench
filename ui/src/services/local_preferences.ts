/**
 * Per-viewer conveniences in `localStorage` (for example the camera of each machine view). Storage can be
 * missing, full or blocked (private windows, previews), so every access is wrapped in try/catch and a
 * failure only means the preference is not remembered.
 */

/** Key prefix of every preference. */
const PREFIX = 'smoothie-bench.';

/** Reads and parses a preference; `null` when absent, unreadable or rejected by `guard`. */
export function read_preference<T>(key: string, guard: (value: unknown) => value is T): T | null {
    try {
        const text = globalThis.localStorage?.getItem(PREFIX + key) ?? null;
        if (text === null) {
            return null;
        }
        const value: unknown = JSON.parse(text);
        return guard(value) ? value : null;
    } catch (error: unknown) {
        console.error(`Error in local_preferences.ts:read_preference, cannot read ${key}`, error);
        return null;
    }
}

/** Stores a preference; returns false when storage is unavailable. */
export function write_preference(key: string, value: unknown): boolean {
    try {
        globalThis.localStorage?.setItem(PREFIX + key, JSON.stringify(value));
        return true;
    } catch (error: unknown) {
        console.error(`Error in local_preferences.ts:write_preference, cannot write ${key}`, error);
        return false;
    }
}
