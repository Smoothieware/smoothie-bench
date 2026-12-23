"""Finite declarative construction. Length expressions use mm and angles use degrees."""
import ast
import math
import operator
import re
from pathlib import Path

from OCP.BRepAlgoAPI import BRepAlgoAPI_Common, BRepAlgoAPI_Cut, BRepAlgoAPI_Fuse
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakePolygon, BRepBuilderAPI_Transform
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepPrimAPI import BRepPrimAPI_MakePrism, BRepPrimAPI_MakeRevol
from OCP.TopAbs import TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.gp import gp_Ax1, gp_Ax2, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec

from dimensions import Parameters
from geometry import placement, positive, primitive

BINARY = {ast.Add: operator.add, ast.Sub: operator.sub, ast.Mult: operator.mul, ast.Div: operator.truediv}
CALLS = {'min': min, 'max': max, 'sin_deg': lambda x: math.sin(math.radians(x)),
         'cos_deg': lambda x: math.cos(math.radians(x))}
BOOLEAN = {'difference': BRepAlgoAPI_Cut, 'union': BRepAlgoAPI_Fuse, 'intersection': BRepAlgoAPI_Common}
FIELDS = {'box': ['size'], 'cylinder': ['radius','height'], 'capsule': ['radius','height'],
          'sphere': ['radius'], 'triangle_prism': ['side','height']}


def number(n):
    if type(n) not in (int, float) or not math.isfinite(n):
        raise ValueError('expected finite number')
    return float(n)


def evaluate(text, names):
    def visit(node):
        if isinstance(node, ast.Constant):
            return number(node.value)
        if isinstance(node, ast.Name) and node.id in names:
            return number(names[node.id])
        if isinstance(node, ast.UnaryOp) and isinstance(node.op, (ast.USub, ast.UAdd)):
            return (-1 if isinstance(node.op, ast.USub) else 1) * visit(node.operand)
        if isinstance(node, ast.BinOp) and type(node.op) in BINARY:
            return number(BINARY[type(node.op)](visit(node.left), visit(node.right)))
        if isinstance(node, ast.Call) and isinstance(node.func, ast.Name) and not node.keywords:
            if node.func.id in CALLS:
                return number(CALLS[node.func.id](*(visit(arg) for arg in node.args)))
        raise ValueError(f'unknown or forbidden expression at column {node.col_offset+1}')

    try:
        if not isinstance(text, str):
            return number(text)
        if len(text) > 512:
            raise ValueError('expression too long')
        return visit(ast.parse(text, mode='eval').body)
    except (ArithmeticError, SyntaxError, TypeError) as error:
        raise ValueError(f'invalid arithmetic: {text}') from error


def profile(points, radial):
    if not 3 <= len(points) <= 4096:
        raise ValueError('profile requires 3 to 4096 points')
    polygon = BRepBuilderAPI_MakePolygon()
    for x, y in points:
        if radial and x < 0:
            raise ValueError('negative revolution radius')
        polygon.Add(gp_Pnt(x, 0, y) if radial else gp_Pnt(x, y, 0))
    polygon.Close()
    if not polygon.IsDone():
        raise ValueError('invalid polygon')
    return polygon.Wire()


def extrude(part):
    radial = part['operation'] == 'rotate_extrude'
    face = BRepBuilderAPI_MakeFace(profile(part['profile'], radial))
    for hole in part.get('holes', []):
        wire = profile(hole, radial)
        wire.Reverse()
        face.Add(wire)
    if not face.IsDone() or not BRepCheck_Analyzer(face.Face()).IsValid():
        raise ValueError('invalid profile or hole')
    if radial:
        angle = positive(part.get('angle', 360))
        if angle > 360:
            raise ValueError('revolution exceeds 360 degrees')
        axis = gp_Ax1(gp_Pnt(0,0,0), gp_Dir(0,0,1))
        return BRepPrimAPI_MakeRevol(face.Face(), axis, math.radians(angle)).Shape()
    return BRepPrimAPI_MakePrism(face.Face(), gp_Vec(0,0,positive(part['height']))).Shape()


def values(data, names, unit='mm'):
    if isinstance(data, list):
        return [values(item, names, unit) for item in data]
    names.check(data, unit)
    return evaluate(data, names)


def transform(record, names):
    return dict(translation=values(record.get('translation', [0,0,0]), names),
                rotation_euler_deg=values(record.get('rotation_euler_deg', [0,0,0]), names, 'deg'))


def transformed(body, part, parameters):
    point = gp_Pnt(*values(part.get('pivot', [0,0,0]), parameters))
    operation = part['operation']
    trsf = gp_Trsf()
    if operation == 'scale':
        trsf.SetScale(point, positive(values(part['factor'], parameters, 'number')))
    else:
        key = 'axis' if operation == 'rotate' else 'normal'
        vector = values(part[key], parameters, 'number')
        if len(vector) != 3 or math.hypot(*vector) < 1e-12:
            raise ValueError('expected a nonzero direction')
        direction = gp_Dir(*vector)
        if operation == 'rotate':
            trsf.SetRotation(gp_Ax1(point, direction), math.radians(values(part['angle'], parameters, 'deg')))
        else:
            trsf.SetMirror(gp_Ax2(point, direction))
    return BRepBuilderAPI_Transform(body, trsf, True).Shape()


def identifier(name):
    if not re.fullmatch('[a-z][a-z0-9_]{0,127}', name):
        raise ValueError(f'invalid identifier: {name}')
    return name


def imported_solid(pin):
    from exchange import read_step
    from OCP.XCAFDoc import XCAFDoc_DocumentTool
    from OCP.collections import Sequence_TDF_Label

    if not re.fullmatch('[a-f0-9]{64}', pin):
        raise ValueError('invalid STEP source digest')
    doc = read_step(Path('/input.step') / (pin + '.step'))
    tool = XCAFDoc_DocumentTool.ShapeTool_s(doc.Main())
    roots = Sequence_TDF_Label()
    tool.GetFreeShapes(roots)
    if roots.Length() != 1:
        raise ValueError('map each STEP root to its own mechanical frame')
    solids = TopExp_Explorer(tool.GetShape_s(roots.Value(1)), TopAbs_SOLID)
    if not solids.More():
        raise ValueError('STEP part has no solid')
    body = solids.Current()
    solids.Next()
    if solids.More():
        raise ValueError('multi-solid STEP requires explicit assembly mapping')
    return body


def build(doc):
    if doc.get('schema_version') != 1:
        raise ValueError('unsupported geometry version')
    parameters = Parameters()
    for key, raw in doc.get('parameters', {}).items():
        if key == 'i':
            raise ValueError('reserved loop index')
        if isinstance(raw, dict):
            unit = raw['unit']
            if unit not in ('mm', 'deg', 'number'):
                raise ValueError(f'{key}: unknown unit')
            parameters.check(raw['default'], unit)
            value = evaluate(raw['default'], parameters)
            if not number(raw['min']) <= value <= number(raw['max']):
                raise ValueError(f'{key}: outside permitted range')
            parameters.units[key] = unit
        else:
            value = evaluate(raw, parameters)
        parameters[identifier(key)] = value
    definitions = {identifier(item['id']): item for item in doc['parts']}
    if len(definitions) != len(doc['parts']):
        raise ValueError('duplicate part')
    solids = {}

    def resolve(key, chain):
        if key in solids:
            return solids[key]
        if key in chain or len(chain) >= 64 or key not in definitions:
            raise ValueError(f'invalid dependency: {chain + [key]}')
        part = definitions[key]
        op = part['operation']
        if op in FIELDS:
            body = primitive({op: {k: values(part[k], parameters) for k in FIELDS[op]}})
        elif op == 'import_step':
            body = imported_solid(part['sha256'])
        elif op in ('mirror', 'scale', 'rotate', 'translate'):
            child = resolve(part['child'], chain+[key])
            body = child if op == 'translate' else transformed(child, part, parameters)
        elif op in BOOLEAN:
            children = part['children']
            if not 2 <= len(children) <= 256:
                raise ValueError('expected 2 to 256 operands')
            body = resolve(children[0], chain+[key])
            for child in children[1:]:
                result = BOOLEAN[op](body, resolve(child, chain+[key]))
                if not result.IsDone():
                    raise ValueError(f'{key}: {op} failed')
                body = result.Shape()
        elif op in ('rotate_extrude', 'linear_extrude'):
            fields = ('profile','holes','angle','height')
            body = extrude(dict(operation=op, **{k: values(part[k], parameters, 'deg' if k == 'angle' else 'mm') for k in fields if k in part}))
        else:
            raise ValueError(f'unsupported operation: {op}')
        if not TopExp_Explorer(body, TopAbs_SOLID).More() or not BRepCheck_Analyzer(body).IsValid():
            raise ValueError(f'{key}: empty or invalid result')
        solids[key] = body.Moved(placement(transform(part, parameters)))
        return solids[key]

    result = []
    used = set()
    for entry in doc['occurrences']:
        count = values(entry.get('count', 1), parameters, 'number')
        if not count.is_integer() or not 1 <= count <= 10000-len(result):
            raise ValueError('invalid occurrence count')
        for index in range(int(count)):
            name = identifier(entry['id']) + (f'_{index}' if count > 1 else '')
            if name in used:
                raise ValueError(f'duplicate occurrence: {name}')
            used.add(name)
            iteration = Parameters()
            iteration.update(parameters, i=index)
            iteration.units = parameters.units
            result.append(dict(id=name, link=identifier(entry['link']), part=entry['part'],
                               solid=resolve(entry['part'], []), color=entry.get('color',[0.5,0.5,0.5,1]),
                               material_name=entry.get('material_name'),
                               **transform(entry, iteration)))
    return result
