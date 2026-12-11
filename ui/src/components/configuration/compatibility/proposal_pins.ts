// Ours
import type { ConfigEdit } from '@shared-types/generated';
import type { PinNeed } from '../fields/pin_options';

/** A pin line of a proposed config change. */
export interface ProposalPin {
    /** `section.key`, as the server's `choices` name it. */
    name: string;
    label: string;
    value: string;
    need: PinNeed;
    /** No pin yet: a `<placeholder>`, empty, or the PWM output left at `nc`. */
    is_open: boolean;
}

/** The lines of a proposal that name a pin. */
export function proposal_pins(edits: readonly ConfigEdit[]): ProposalPin[] {
    return edits.flatMap(edit => {
        if (edit.op !== 'set_key' || !edit.key.endsWith('pin')) return [];
        const is_pwm = edit.key.endsWith('pwm_pin');
        const value = edit.value;
        return [{
            name: `${edit.section}.${edit.key}`,
            label: `[${edit.section}] ${edit.key}`,
            value,
            need: is_pwm ? 'pwm' : 'any',
            is_open: value === '' || value.startsWith('<') || (is_pwm && value === 'nc'),
        } satisfies ProposalPin];
    });
}
