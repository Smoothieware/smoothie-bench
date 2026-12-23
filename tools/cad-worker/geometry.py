"""Centred link-local machine geometry in millimetres."""
import math

from OCP.BRepAlgoAPI import BRepAlgoAPI_Fuse
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakePolygon
from OCP.BRepPrimAPI import (BRepPrimAPI_MakeBox, BRepPrimAPI_MakeCylinder,
                             BRepPrimAPI_MakePrism, BRepPrimAPI_MakeSphere)
from OCP.TopLoc import TopLoc_Location
from OCP.gp import (gp_Ax2, gp_Dir, gp_EulerSequence, gp_Pnt, gp_Quaternion,
                    gp_Trsf, gp_Vec)


def positive(value):
    if not math.isfinite(value) or value <= 0:
        raise ValueError('expected positive finite dimension')
    return value


def placement(offset):
    translation = offset.get('translation', [0, 0, 0])
    angles = offset.get('rotation_euler_deg', [0, 0, 0])
    if len(translation) != 3 or len(angles) != 3 or not all(map(math.isfinite, translation + angles)):
        raise ValueError('expected three finite coordinates and angles')
    if 'rotation' in offset:
        q = offset['rotation']
        if len(q) != 4 or not math.isclose(math.hypot(*q), 1.0, abs_tol=1e-8):
            raise ValueError('invalid link quaternion')
        rotation = gp_Quaternion(*q)
    else:
        rotation = gp_Quaternion()
        rotation.SetEulerAngles(gp_EulerSequence.gp_Intrinsic_XYZ, *map(math.radians, angles))
    pose = gp_Trsf()
    pose.SetRotation(rotation)
    pose.SetTranslationPart(gp_Vec(*translation))
    return TopLoc_Location(pose)


def primitive(shape):
    ((kind, fields),) = shape.items()
    if kind == 'box':
        x, y, z = map(positive, fields['size'])
        return BRepPrimAPI_MakeBox(gp_Pnt(-x/2, -y/2, -z/2), x, y, z).Shape()
    if kind == 'sphere':
        return BRepPrimAPI_MakeSphere(positive(fields['radius'])).Shape()
    if kind == 'triangle_prism':
        side = positive(fields['side'])
        height = positive(fields['height'])
        r = side / (2 * math.sqrt(3))
        polygon = BRepBuilderAPI_MakePolygon()
        for x, y in ((-side/2, -r), (side/2, -r), (0, 2*r)):
            polygon.Add(gp_Pnt(x, y, -height/2))
        polygon.Close()
        face = BRepBuilderAPI_MakeFace(polygon.Wire()).Face()
        return BRepPrimAPI_MakePrism(face, gp_Vec(0, 0, height)).Shape()
    if kind not in ('cylinder', 'capsule'):
        raise ValueError(f'not a primitive: {kind}')
    radius = positive(fields['radius'])
    if kind == 'capsule' and fields['height'] == 0:
        return BRepPrimAPI_MakeSphere(radius).Shape()
    height = positive(fields['height'])
    axis = gp_Ax2(gp_Pnt(0, 0, -height/2), gp_Dir(0, 0, 1))
    body = BRepPrimAPI_MakeCylinder(axis, radius, height).Shape()
    if kind == 'capsule':
        for z in (-height/2, height/2):
            cap = BRepPrimAPI_MakeSphere(gp_Pnt(0, 0, z), radius).Shape()
            body = BRepAlgoAPI_Fuse(body, cap).Shape()
    return body


def construct(shape, offset):
    return primitive(shape).Moved(placement(offset))
