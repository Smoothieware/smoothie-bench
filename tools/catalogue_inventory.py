#!/usr/bin/env python3
"""Writes docs/plan/catalogue_inventory.md: every row of plan 24 against the catalogue ids that sell it (24.21).

Fails when a plan row has no mapping, or a mapped id no longer exists.
"""
import glob
import json
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PLAN = ROOT / "docs/plan/24-phase-workshop-catalogue.md"
OUT = ROOT / "docs/plan/catalogue_inventory.md"
TEST = "bench_workshop tests/catalogue.rs"

# One entry per table row of the plan, in order, per section.
ROWS = {
    "24.2": ["laptop laptop_thin laptop_rugged", "pc_mini_monitor pc_all_in_one touchscreen_wall tablet_arm sbc_screen",
             "pendant", "pendant_holder pendant_accessory", "estop_box foot_pedal_hold", "usb_media",
             "network_gear webcam_stand", "desk_input", "printer_office"],
    "24.3": ["endmill_3mm endmill_flat endmill_flutes", "endmill_special", "endmill_ball endmill_tapered",
             "vbit engraver_cone", "facemill", "drill_twist drill_special", "tap_ream", "cutter_undercut",
             "cutter_router", "pcb_tool", "knife_tool", "abrasive_tool", "bit_set", "tool_storage"],
    "24.4": ["collet_er collet_set", "collet_nut", "tool_holder_taper", "chuck_misc", "tool_marks"],
    "24.5": ["vise_machine vise_jaws", "clamp_step", "clamp_hardware", "fixture_plate", "raise_block", "spoilboard",
             "magnetic_hold", "rotary_holding", "laser_hold", "plotter_hold", "pcb_hold", "clamp_hand"],
    "24.6": ["adhesive", "tape", "solvent", "finishing", "fluids", "cleaning", "paint"],
    "24.7": ["spool_filament", "spool_special", "spool_gear", "nozzle hotend_part", "build_plate", "print_tool",
             "print_accessory", "resin_gear"],
    "24.8": ["laser_module", "laser_optics", "laser_peripheral", "laser_bed", "laser_safety", "laser_consumable"],
    "24.9": ["pen pen_set", "pen_part", "knife_part", "cutting_mat"],
    "24.10": ["pnp_nozzle", "pnp_feeder", "pnp_reel", "pcb_board pnp_board", "pnp_tool", "pnp_tool", "solder_gear"],
    "24.11": ["lathe_tooling", "lathe_tooling", "lathe_tooling", "lathe_tooling", "lathe_tooling", "lathe_bar"],
    "24.12": ["stock_aluminum_6061 stock_aluminum_7075 stock_brass stock_copper stock_steel_mild stock_stainless_304 "
              "stock_planned_tool_steel stock_planned_bronze stock_planned_titanium stock_planned_cast_iron",
              "stock_mdf stock_plywood stock_hardwood_oak stock_wood_100 stock_planned_birch_ply stock_planned_balsa "
              "stock_planned_pine stock_planned_beech stock_planned_walnut stock_planned_maple stock_planned_bamboo "
              "stock_planned_cork stock_planned_veneer",
              "stock_acrylic stock_abs stock_petg stock_pla stock_planned_pom stock_planned_hdpe stock_planned_ptfe "
              "stock_planned_polycarbonate stock_planned_nylon stock_planned_two_colour_laminate",
              "stock_foam_xps stock_machining_wax stock_planned_eva_foam stock_planned_polyurethane_tooling_board",
              "stock_paper stock_cardboard stock_planned_card_stock stock_planned_vinyl_roll stock_planned_vellum "
              "stock_planned_sticker_paper stock_planned_envelopes",
              "stock_planned_anodised_aluminium_tag stock_planned_slate_coaster stock_planned_leather "
              "stock_planned_felt stock_planned_fabric stock_planned_glass stock_planned_tile stock_planned_rubber",
              "stock_planned_fr4 stock_planned_fr1 stock_planned_carbon_fibre_sheet stock_planned_g10 "
              "stock_planned_aluminium_composite_panel",
              "stock_planned_scrap_cube stock_planned_boat_blank stock_planned_phone_case_blank "
              "stock_planned_wooden_spoon_blank stock_planned_bottle_blank"],
    "24.13": ["caliper_150 measure_tool", "indicator", "probe_gear", "gauge_misc", "meter", "test_part"],
    "24.14": ["hand_tool", "hand_tool", "hand_tool", "hand_tool", "power_tool", "power_tool", "bench_gear clamp_hand"],
    "24.15": ["safety_wear", "safety_gear", "power_dist", "housekeeping"],
    "24.16": ["dust_gear", "air_gear", "coolant_gear", "vacuum_gear"],
    "24.17": ["workbench", "wall_hanger", "storage_unit", "container", "room_unit", "decoration"],
}
# Sections the plan writes as prose.
PROSE = {"24.1": "mill_desktop_3axis router_1300 mill_5axis_trunnion mill_5axis_head hybrid_mill_extruder "
                 "delta_spindle printer_corexy_250 printer_delta_r120 laser_corexy_400 pick_place_scara "
                 "plotter_corexy_400 plotter_a3 lathe_machine",
         "24.18": "spare_hardware",
         "24.19": "kit_first_mill kit_first_printer kit_laser_safety kit_plotter_art kit_pcb kit_measuring "
                  "kit_clamping kit_cleanup"}
GAPS = [
    "24.14 saw \"cut to size\" action: not built (the saws are sold, they do not split stock).",
    "24.20 sample content: the Files app ships a square, a circle, a laser engrave and a milled groove; the other "
    "listed samples (pocket, sign, drilling grid, PCB isolation, relief, prints, coaster, photo, knife, "
    "pick-and-place, hybrid) are not built.",
    "Entries with support `planned` are listed but cannot be used yet.",
]


def main() -> int:
    families = {}
    for path in sorted(glob.glob(str(ROOT / "crates/bench_workshop/catalogue/*.toml"))):
        for family in tomllib.loads(Path(path).read_text()).get("family", []):
            families[family["id"]] = family
    plan_rows, section = {}, None
    for line in PLAN.read_text().splitlines():
        heading = re.match(r"## (24\.\d+)", line)
        if heading:
            section = heading[1]
        elif line.startswith("|") and not re.match(r"\| (---|Entries|Entry|Family)", line):
            plan_rows.setdefault(section, []).append(line.split("|")[1].strip())
    problems, used = [], set()
    out = ["# Catalogue inventory (generated by tools/catalogue_inventory.py)", "",
           f"Every entry is covered by the load and completeness tests in {TEST}.", ""]

    def line_for(identifier):
        family = families.get(identifier)
        if family is None:
            problems.append(f"unknown id {identifier}")
            return identifier
        used.add(identifier)
        count = len(family.get("variants", [])) or 1
        return f"`{identifier}` {family.get('support')} x{count}"

    for number in sorted(set(plan_rows) | set(PROSE), key=lambda key: int(key.split(".")[1])):
        out += [f"## {number}", ""]
        if number in PROSE:
            out.append("- " + ", ".join(line_for(i) for i in PROSE[number].split()))
        else:
            mapping = ROWS.get(number, [])
            if len(mapping) != len(plan_rows[number]):
                problems.append(f"{number}: {len(plan_rows[number])} plan rows, {len(mapping)} mappings")
            for entry, ids in zip(plan_rows[number], mapping):
                out.append(f"- {entry}: " + ", ".join(line_for(i) for i in ids.split()))
        out.append("")
    extra = sorted(i for i in families if i not in used and not i.startswith(("parcel_", "design_")))
    out += ["## Known gaps", ""] + [f"- {gap}" for gap in GAPS]
    out += ["", "## Catalogue entries no plan row names", "", ", ".join(f"`{i}`" for i in extra) or "none"]
    OUT.write_text("\n".join(out) + "\n")
    print(json.dumps({"type": "summary", "families": len(families), "problems": problems, "extra": extra,
                      "ok": not problems}))
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
