"""Compare glTF nodes to the simulator's saved poses independently of OCCT."""
import math


def quaternion(degrees):
    x, y, z = (math.radians(angle) / 2 for angle in degrees)
    cx, cy, cz = map(math.cos, (x, y, z))
    sx, sy, sz = map(math.sin, (x, y, z))
    return (sx*cy*cz + cx*sy*sz, cx*sy*cz - sx*cy*sz,
            cx*cy*sz + sx*sy*cz, cx*cy*cz - sx*sy*sz)


def transform_error(node, expected):
    if 'matrix' in node or node.get('scale', [1, 1, 1]) != [1, 1, 1]:
        raise ValueError(f"unexpected affine transform: {node['name']}")
    x, y, z = node.get('translation', [0, 0, 0])
    shift = math.dist([1000*x, -1000*z, 1000*y], expected.get('translation', [0, 0, 0]))
    x, y, z, w = node.get('rotation', [0, 0, 0, 1])
    target = expected.get('rotation') or quaternion(expected.get('rotation_euler_deg', [0, 0, 0]))
    orientation = min(math.dist(target, [x, -z, y, w]), math.dist(target, [-x, z, -y, -w]))
    if not shift <= 1e-5 or not orientation <= 1e-7:
        raise ValueError(f"{node['name']} transform differs by {shift} mm, quaternion distance {orientation}")
    return shift, orientation


def check_scene(scene, pose):
    errors = []
    observed = set()
    for node in scene['nodes']:
        name = node['name']
        if 'mesh' not in node:
            if name in pose['frames']:
                errors.append(transform_error(node, pose['frames'][name]))
                observed.add(name)
            elif name != 'machine':
                raise ValueError(f'unexpected group: {name}')
            continue
        owner, ordinal = name.rsplit('_', 1)
        source = pose['links'][owner][int(ordinal)]
        errors.append(transform_error(node, source['offset']))
        for primitive in scene['meshes'][node['mesh']]['primitives']:
            material = scene['materials'][primitive['material']]
            if (material['name'] != (source['material_name'] or '')
                    or material['pbrMetallicRoughness']['baseColorFactor'] != source['color']
                    or (material['alphaMode'] == 'BLEND') != (source['color'][3] < 1)):
                raise ValueError(f'{name} visual style changed')
    if observed != {key for key, entries in pose['links'].items() if entries}:
        raise ValueError('missing or unexpected link groups')
    return dict(transforms=len(errors), max_translation_mm=max(e[0] for e in errors),
                max_quaternion_distance=max(e[1] for e in errors))
