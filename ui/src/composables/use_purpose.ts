// Ours
import type { use_wizard_design } from '../stores/wizard_design';

/** The edits made by the wizard's Purpose step. */
export function use_purpose(wizard: ReturnType<typeof use_wizard_design>) {
    function rename(name: string): void {
        wizard.edit(next => { next.name = name; });
    }

    /** Saves one intended-part dimension. */
    function part_size(axis: 0 | 1 | 2, value: number): void {
        wizard.edit(next => { next.design.purpose.part_size_mm[axis] = value; });
    }

    /** Updates the weight borne by the moving table. */
    function set_part_mass(value: number): void {
        wizard.edit(next => { next.design.purpose.part_mass_kg = value; });
    }

    /** Changes the precision goal used by the pulse-resolution advice. */
    function set_tolerance(value: number): void {
        wizard.edit(next => { next.design.purpose.tolerance_mm = value; });
    }

    /** Adds or removes a work material answer. */
    function set_material(id: string, is_chosen: boolean): void {
        wizard.edit(next => {
            const others = next.design.purpose.materials.filter(material => material !== id);
            next.design.purpose.materials = is_chosen ? [...others, id] : others;
        });
    }

    /** Records whether the machine will be enclosed. */
    function set_enclosed(is_enclosed: boolean): void {
        wizard.edit(next => { next.design.purpose.enclosed = is_enclosed; });
    }

    return { rename, part_size, set_part_mass, set_tolerance, set_material, set_enclosed };
}
