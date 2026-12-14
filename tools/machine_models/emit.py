"""Writes a tree dictionary as the `[tree]` TOML of a machine definition: one visual per line."""


def value(v) -> str:
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, (int, float)):
        return repr(float(v)) if isinstance(v, float) else str(v)
    if isinstance(v, str):
        return '"' + v.replace("\\", "\\\\").replace('"', '\\"') + '"'
    if isinstance(v, (list, tuple)):
        return "[" + ", ".join(value(i) for i in v) + "]"
    return "{ " + ", ".join(f"{k} = {value(i)}" for k, i in v.items()) + " }"


def array(key: str, items: list) -> str:
    if not items:
        return ""
    return f"{key} = [\n" + "".join(f"  {value(i)},\n" for i in items) + "]\n"


def tree_toml(tree: dict) -> str:
    out = "[tree]\n" + f"root = {value(tree['root'])}\n"
    for link in tree["links"]:
        out += "\n[[tree.links]]\n"
        for key in ("link_id", "parent_joint", "origin"):
            if key in link:
                out += f"{key} = {value(link[key])}\n"
        for key in ("visual", "collision", "attachments"):
            out += array(key, link.get(key, []))
    for joint in tree.get("joints", []):
        out += "\n[[tree.joints]]\n" + "".join(f"{k} = {value(v)}\n" for k, v in joint.items())
    return out + "\n"
