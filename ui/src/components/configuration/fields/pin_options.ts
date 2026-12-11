// Ours
import type { PinCatalog, PinUseView } from '@shared-types/generated';

/** What a field needs of a pin. */
export type PinNeed = 'any' | 'pwm' | 'adc';

/** One pin offered by a picker. */
export interface PinOption {
    name: string;
    /** Function and capability, for the list. */
    detail: string;
    uses: readonly PinUseView[];
}

/** The pins of a board that can do what the field needs. */
export function pin_options(catalog: PinCatalog | undefined, need: PinNeed, running: readonly string[] = []): PinOption[] {
    return (catalog?.pins ?? [])
        .filter(pin => need === 'any' || pin.capability.startsWith(need))
        .map(pin => ({
            name: pin.name,
            detail: [pin.function, pin.capability, ...(running.includes(pin.name) ? ['used by the running firmware'] : [])].join(', '),
            uses: pin.uses,
        }));
}

/** Who else uses a typed pin (`PD0`, `PH6!`: the `!` inverts, it is the same pin). */
export function pin_uses_of(catalog: PinCatalog | undefined, pin: string | null): readonly PinUseView[] {
    const name = (pin ?? '').split('!')[0]?.split('^')[0]?.trim().toUpperCase();
    return catalog?.pins.find(item => item.name.toUpperCase() === name)?.uses ?? [];
}
