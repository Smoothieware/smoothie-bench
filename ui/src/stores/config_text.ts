/** Reading `config.ini` text for display. The server's checker stays the authority on what it means. */

/** One `key = value` line. */
export interface ConfigLine {
    section: string;
    key: string;
    value: string;
    /** 1-based. */
    line: number;
}

/** Every setting of the file; a later line of the same key wins, as in the firmware. */
export function parse_config(text: string): Map<string, ConfigLine> {
    const settings = new Map<string, ConfigLine>();
    let section = '';
    text.split('\n').forEach((raw, index) => {
        const content = raw.replace(/(^|\s)#.*$/, '').trim();
        const header = /^\[(.+)\]$/.exec(content);
        if (header?.[1] !== undefined) {
            section = header[1].trim();
            return;
        }
        const cut = content.indexOf('=');
        if (cut <= 0) return;
        const key = content.slice(0, cut).trim();
        settings.set(setting_id(section, key), { section, key, value: content.slice(cut + 1).trim(), line: index + 1 });
    });
    return settings;
}

/** The map key of a setting. */
export function setting_id(section: string, key: string): string {
    return `[${section}] ${key}`;
}

/** Whether a file value says the same as the definition's value. */
export function is_same_value(file: string, expected: string | number | boolean): boolean {
    if (typeof expected === 'number') return Number(file) === expected && file !== '';
    if (typeof expected === 'boolean') return file.toLowerCase() === String(expected);
    return file === expected;
}
