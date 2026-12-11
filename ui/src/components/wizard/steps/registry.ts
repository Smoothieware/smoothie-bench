/** The steps implemented by the guided wizard. */
export const WIZARD_STEPS = [
    { id: 'purpose', label: 'Purpose' },
    { id: 'tools', label: 'Tools' },
    { id: 'layout', label: 'Head layout' },
    { id: 'heights', label: 'Tool height' },
    { id: 'architecture', label: 'Frame' },
    { id: 'axes', label: 'Travel' },
    { id: 'accessories', label: 'Accessories' },
    { id: 'electronics', label: 'Wiring' },
    { id: 'material', label: 'First workpiece' },
    { id: 'review', label: 'Review' },
] as const;

export type WizardStep = typeof WIZARD_STEPS[number]['id'];

/** Resolves a step in the wizard URL. */
export function wizard_step(id: string): WizardStep {
    return WIZARD_STEPS.find(step => step.id === id)?.id ?? 'purpose';
}
