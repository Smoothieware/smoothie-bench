// Ours
import type { UiPreferences } from '../persistence/ui_preferences';

const MM_PER_INCH = 25.4;

/** Maps one canonical input unit to a display unit and converts in either direction. */
export interface DisplayUnit {
    label: string;
    display: (value: number) => number;
    canonical: (value: number) => number;
}

/** Chooses a reversible conversion at the UI boundary. Unrecognized units retain their original meaning. */
export function display_unit(unit: string, preferences: UiPreferences): DisplayUnit {
    if (unit === 'mm' && preferences.length_unit === 'inch') {
        return { label: 'in', display: value => value / MM_PER_INCH, canonical: value => value * MM_PER_INCH };
    }
    if ((unit === '°C' || unit === 'C') && preferences.temperature_unit === 'F') {
        return { label: '°F', display: value => value * 9 / 5 + 32, canonical: value => (value - 32) * 5 / 9 };
    }
    if (unit === 'mm/min' || unit === 'mm/s') {
        const from = unit === 'mm/min' ? 1 : 60;
        const selected = preferences.feed_unit;
        const to = selected === 'mm/s' ? 60 : selected === 'inch/min' ? MM_PER_INCH : 1;
        return { label: selected === 'inch/min' ? 'in/min' : selected, display: value => value * from / to, canonical: value => value * to / from };
    }
    return { label: unit, display: value => value, canonical: value => value };
}
