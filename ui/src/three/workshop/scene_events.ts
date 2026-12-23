// Ours
import type { PlacementProposal } from '../../workshop/group_move';
import type { FocusLevel } from '../../workshop/tuning';
import type { ItemPart } from './part_role';
import type { Offset } from './work_area';
import type { PropName } from './room_props';

/** What the scene reports to the page; the scene never calls the server. */
export interface WorkshopSceneEvents {
    is_pending?: (id: string) => boolean;
    rail_state?: (problem: string | null, following: boolean, detail: string | null, auto: boolean) => void;
    /** The auto camera button changed the choice to remember. */
    on_auto_camera?: (wanted: boolean) => void;
    views?: import('./machine_navigation').ViewStorage;
    navigation_note?: (text: string) => void;
    /** An item was clicked without dragging: on its frame, or on the part you work with. */
    on_item_click: (item_id: string, is_added: boolean, part: ItemPart) => void;
    /** A box dragged over a bench top selected these items. */
    on_box_select: (item_ids: string[]) => void;
    /** The turn handle was let go at a new heading in degrees (the server validates it). */
    on_item_turn?: (item_id: string, heading_deg: number) => void;
    /** An item was dropped at a place (the server validates it). */
    on_item_drop: (item_id: string, proposal: PlacementProposal) => void;
    /** A thing could not be picked up, or put where it was held. */
    on_item_blocked?: (item_id: string, reason: string) => void;
    /** A drag ended on nothing legal: the item springs back. */
    on_cancel: () => void;
    /** A machine table was clicked on its top, legs or rails. */
    on_table_select?: (bench_index: number) => void;
    /** A bench part was clicked: focus that bench and level. */
    on_focus_request: (bench_index: number, level: FocusLevel) => void;
    /** A drawer was pulled out or pushed in (`drawer` is the one now wanted out, -1 for none). */
    on_drawer_change?: (slot_id: string, drawer: number) => void;
    /** An item was right-clicked at a screen position. */
    on_item_context?: (item_id: string, client_x: number, client_y: number) => void;
    /** The pointer entered an item, or left them all. */
    on_item_hover?: (item_id: string | null) => void;
    on_item_double?: (item_id: string) => void;
    on_item_pickup?: (item_id: string) => void;
    /** Whether a dragged item can be fitted to a machine, and the drop that does it. */
    can_mount?: (item_id: string) => boolean;
    /** A drop on a machine, with the place on its bed that was pointed at. */
    on_item_mount?: (item_id: string, machine_id: string, place: Offset & { turn_deg: number; slot?: number }) => void;
    /** A fitted thing was put down on the tray in front of the machine in view. */
    on_tray_drop?: (item_id: string) => void;
    /** The tape, screws or straps of the parcel in view are all done. */
    /** Resolves true when the parcel is still sealed afterwards (the unpack was refused), so it is shown again. */
    on_unboxed?: (item_id: string) => Promise<boolean> | void;
    /** The player clicked away from what is in view. */
    on_pendant_lift?: () => void;
    on_leave_request?: () => void;
    /** A refresh removed the subject, so the room has already left the close-up. */
    on_view_lost?: () => void;
    /** A hand on one of the room's own controls. */
    on_prop?: (name: PropName) => void;
    /** The rocker switch on a machine or a computer was flipped. */
    on_power?: (item_id: string) => void;
    on_estop?: (item_id: string) => void;
    /** A click on a part of a machine's front panel: its control screen (`screen:control:5.0`) or a button (`button:power`). */
    on_panel_tag?: (item_id: string, tag: string) => boolean;
    /** A tool of the rail was used on a thing on the machine in view. */
    /** The instruments that lie on the rail beside this machine. */
    instruments?: (machine_id: string) => import('./tool_rail').Instrument[];
    absent_tools?: () => import('./tool_rail').RailTool[];
    on_tool?: (tool: import('./tool_rail').RailTool, item_id: string, machine_id: string) => void;
    /** An item was dragged into the bin. */
    on_bin_drop?: (item_id: string) => void;
    /** What a click under the pointer would do, at canvas pixel coordinates; null for nothing. */
    on_hint?: (hint: { text: string; x: number; y: number; refusal?: string | null } | null) => void;
    /** What the feed dials need from the page: the fresh board reading and the one write path. */
    dial?: {
        request_read: (item_id: string) => void;
        commit: (item_id: string, percent: number, floor_sequence: number) => void;
        announce: (text: string) => void;
    };
    /** A tool touched a parcel. */
    on_part_sound?: (sound: import('./parcel_opening').PartSound) => void;
}
