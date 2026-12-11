/** A saved button of the control program: a name and the command lines it sends. */
export interface Macro { name: string; lines: string }

const STORAGE_KEY = 'smoothie-bench.workshop.macros';
/** Examples shipped with the control program; every line is a plain command the firmware knows. */
export const EXAMPLE_MACROS: readonly Macro[] = [
    { name: 'Spindle off', lines: 'M5' },
    { name: 'Lift 10 mm', lines: 'G91\nG0 Z10\nG90' },
];

/** The command lines of a macro, without blank ones. */
export function macro_lines(macro: Macro): string[] {
    return macro.lines.split('\n').map(line => line.trim()).filter(line => line !== '');
}

function is_macro(value: unknown): value is Macro {
    return typeof value === 'object' && value !== null && 'name' in value && 'lines' in value && typeof value.name === 'string' && typeof value.lines === 'string';
}

/** The saved macros; the examples until the user changes them, and again if the stored text is unreadable. */
export function load_macros(storage: Pick<Storage, 'getItem'>): Macro[] {
    try {
        const stored: unknown = JSON.parse(storage.getItem(STORAGE_KEY) ?? 'null');
        if (Array.isArray(stored)) return stored.filter(is_macro);
    } catch { /* unreadable: fall back to the examples */ }
    return [...EXAMPLE_MACROS];
}

/** Saves the macros in the browser. */
export function save_macros(storage: Pick<Storage, 'setItem'>, macros: readonly Macro[]): void {
    storage.setItem(STORAGE_KEY, JSON.stringify(macros));
}

/** Speed override in percent; the firmware clamps it to 10 to 1000. */
export function override_line(percent: number): string { return `M220 S${Math.round(percent)}`; }

/** Target temperature of the hot end (M104) or bed (M140), the firmware's default codes for the two. */
export function temperature_line(heater: 'hotend' | 'bed', celsius: number): string { return `${heater === 'hotend' ? 'M104' : 'M140'} S${Math.round(celsius)}`; }

/** The macro a numeric keypad key stands for (Numpad1 is the first), or null; keys typed into a field are left alone. */
export function keypad_macro(code: string, target_tag: string, macros: readonly Macro[]): Macro | null {
    const digit = /^Numpad([1-9])$/.exec(code)?.[1];
    if (digit === undefined || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target_tag)) return null;
    return macros[Number(digit) - 1] ?? null;
}
