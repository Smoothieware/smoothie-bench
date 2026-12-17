"""Helpers shared by the models: merging generated visuals into the template's existing tree."""
import copy


def merge(definition: dict, visuals: dict, links: list | None = None, joints: list | None = None, attach: dict | None = None,
          drop: tuple = ()) -> dict:
    """The existing tree with each link's visuals replaced. `links` appends new `(link_id, parent_joint)` links;
    `joints` replaces joints of the same id or appends; `attach` replaces a link's attachments; `drop` removes links."""
    tree = copy.deepcopy(definition["tree"])
    # A separate fixed link lets the room place equipment independently of the
    # machine without losing fan, power and display material tags.
    frame = visuals.get("frame", [])
    wall = [part for part in frame if part.get("_wall")]
    if wall:
        visuals["frame"] = [part for part in frame if not part.get("_wall")]
        for part in wall:
            del part["_wall"]
        visuals["wall_equipment"] = wall
        links = [*(links or []), ("wall_equipment", "wall_mount")]
        joints = [*(joints or []), {"joint_id":"wall_mount", "parent_link":"frame",
                                    "kind":"fixed", "axis_in_parent":[0.0, 0.0, 1.0]}]
    tree["links"] = [link for link in tree["links"] if link["link_id"] not in drop]
    by_id = {link["link_id"]: link for link in tree["links"]}
    for link_id, parent in links or []:
        link = by_id.get(link_id)
        if link is None:
            link = {"link_id": link_id}
            tree["links"].append(link)
            by_id[link_id] = link
        if parent is not None:
            link["parent_joint"] = parent
    for joint in joints or []:
        existing = [j for j in tree.get("joints", []) if j["joint_id"] != joint["joint_id"]]
        tree["joints"] = existing + [joint]
    for link_id, attachments in (attach or {}).items():
        by_id[link_id]["attachments"] = attachments
    unknown = set(visuals) - set(by_id)
    if unknown:
        raise ValueError(f"visuals for unknown links: {sorted(unknown)}")
    for link in tree["links"]:
        link.pop("visual", None)
        if visuals.get(link["link_id"]):
            link["visual"] = visuals[link["link_id"]]
    return tree


def prismatic(joint_id: str, parent: str, axis: tuple, source: dict, limits: tuple | None = None) -> dict:
    out = {"joint_id": joint_id, "parent_link": parent, "kind": "prismatic", "axis_in_parent": [float(a) for a in axis], "value_source": source}
    if limits:
        out["limits"] = [float(v) for v in limits]
    return out


def revolute(joint_id: str, parent: str, axis: tuple, source: dict, limits: tuple | None = None) -> dict:
    return prismatic(joint_id, parent, axis, source, limits) | {"kind": "revolute"}


def xyz_limits(definition: dict, tree: dict) -> dict:
    """Copy travel by axis identity. Tree order is usually Z, Y, X."""
    axes = {a["axis_id"]: [a["min"], a["max"]] for a in definition["axes"]}
    for joint in tree["joints"]:
        source = joint.get("value_source", {}).get("solver_output", {})
        if source.get("joint") in axes:
            joint["limits"] = axes[source["joint"]]
    return tree
