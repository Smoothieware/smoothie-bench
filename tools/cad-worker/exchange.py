"""XCAF assembly construction and STEP-backed display mesh generation."""
import json
import math
import struct
from pathlib import Path
import tempfile

from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.BRepTools import BRepTools
from detail import LEVELS
from OCP.IFSelect import IFSelect_RetDone
from OCP.Message import Message_ProgressRange
from OCP.Quantity import Quantity_Color, Quantity_TOC_RGB
from OCP.RWGltf import RWGltf_CafWriter
from OCP.RWMesh import RWMesh_CoordinateSystemConverter, RWMesh_CoordinateSystem
from OCP.STEPCAFControl import STEPCAFControl_Reader, STEPCAFControl_Writer
from OCP.TCollection import TCollection_AsciiString, TCollection_ExtendedString
from OCP.TDataStd import TDataStd_Name
from OCP.TDocStd import TDocStd_Document
from OCP.XCAFDoc import XCAFDoc_DocumentTool, XCAFDoc_ColorGen
from OCP.collections import IndexedDataMap_TCollection_AsciiString_TCollection_AsciiString, Sequence_TDF_Label
from geometry import placement, primitive


def document():
    return TDocStd_Document(TCollection_ExtendedString('BinXCAF'))


def named(label, name):
    TDataStd_Name.Set_s(label, TCollection_ExtendedString(name, True))
    return label


def assembly(links, frames):
    doc = document()
    tool = XCAFDoc_DocumentTool.ShapeTool_s(doc.Main())
    colors = XCAFDoc_DocumentTool.ColorTool_s(doc.Main())
    root = named(tool.NewShape(), 'machine')
    parts = {}
    for link, entries in links.items():
        if not entries:
            continue
        group = named(tool.NewShape(), link)
        named(tool.AddComponent(root, group, placement(frames[link])), link)
        for index, entry in enumerate(entries):
            color = entry.get('color', [0.5, 0.5, 0.5, 1])
            part = entry['part'] if 'solid' in entry else entry['shape']
            key = json.dumps([part, color], sort_keys=True, allow_nan=False)
            if key not in parts:
                body = entry['solid'] if 'solid' in entry else primitive(entry['shape'])
                label = tool.AddShape(body, False)
                parts[key] = named(label, entry.get('part', f'part_{len(parts)}'))
                colors.SetColor(label, Quantity_Color(*color[:3], Quantity_TOC_RGB), XCAFDoc_ColorGen)
            component = tool.AddComponent(group, parts[key], placement(entry.get('offset', {})))
            named(component, entry.get('id', f'{link}_{index}'))
    if not parts:
        raise ValueError('empty assembly')
    tool.UpdateAssemblies()
    return doc


def read_step(path):
    reader = STEPCAFControl_Reader()
    doc = document()
    if reader.ReadFile(str(path)) != IFSelect_RetDone or not reader.Transfer(doc):
        raise ValueError('cannot import STEP assembly')
    return doc


def display_levels(doc, folder, links=None):
    styles = {entry.get('id', f'{link}_{i}'): entry for link, entries in (links or {}).items()
              for i, entry in enumerate(entries)}
    for name, (deviation, angle) in LEVELS.items():
        tessellate(doc, folder / name, deviation, angle, styles)


def tessellate(doc, path, deviation=0.05, angle=10, styles=None):
    tool = XCAFDoc_DocumentTool.ShapeTool_s(doc.Main())
    labels = Sequence_TDF_Label()
    tool.GetFreeShapes(labels)
    if not labels.Length():
        raise ValueError('no free shapes')
    for index in range(1, labels.Length() + 1):
        shape = tool.GetShape_s(labels.Value(index))
        # A finer triangulation on the same solid otherwise satisfies coarser requests.
        BRepTools.Clean_s(shape)
        mesh = BRepMesh_IncrementalMesh(shape, deviation, False, math.radians(angle), False)
        if not mesh.IsDone():
            raise ValueError('tessellation failed')
    writer = RWGltf_CafWriter(TCollection_AsciiString(str(path)), True)
    converter = RWMesh_CoordinateSystemConverter()
    converter.SetInputCoordinateSystem(RWMesh_CoordinateSystem.RWMesh_CoordinateSystem_Zup)
    converter.SetOutputCoordinateSystem(RWMesh_CoordinateSystem.RWMesh_CoordinateSystem_glTF)
    converter.SetInputLengthUnit(0.001)
    converter.SetOutputLengthUnit(1.0)
    writer.SetCoordinateSystemConverter(converter)
    info = IndexedDataMap_TCollection_AsciiString_TCollection_AsciiString()
    if not writer.Perform(doc, info, Message_ProgressRange()):
        raise ValueError('GLB export failed')
    share_meshes(path, styles)


def apply_styles(scene, styles):
    """Rebind authored RGBA and semantic material names after STEP translation."""
    materials = {}
    meshes = {}
    variants = []
    seen = set()
    for node in scene['nodes']:
        if 'mesh' not in node:
            continue
        name = node['name']
        if name in seen or name not in styles:
            raise ValueError(f'unknown or duplicate visual: {name}')
        seen.add(name)
        source = styles[name]
        color = tuple(source.get('color', [0.5, 0.5, 0.5, 1]))
        if len(color) != 4 or any(not 0 <= channel <= 1 for channel in color):
            raise ValueError(f'invalid color: {name}')
        tag = source.get('material_name') or ''
        material = materials.setdefault((tag, color), len(materials))
        key = node['mesh'], material
        if key not in meshes:
            mesh = scene['meshes'][node['mesh']]
            primitives = [dict(p, material=material) for p in mesh['primitives']]
            meshes[key] = len(variants)
            variants.append(dict(mesh, primitives=primitives))
        node['mesh'] = meshes[key]
    if seen != set(styles):
        raise ValueError('missing visual instances')
    scene['meshes'] = variants
    scene['materials'] = [
        dict(name=tag, pbrMetallicRoughness=dict(baseColorFactor=color, metallicFactor=0),
             doubleSided=True, alphaMode='BLEND' if color[3] < 1 else 'OPAQUE')
        for tag, color in materials
    ]


def share_meshes(path, styles=None):
    """OCCT reuses vertex buffers but emits a mesh record for each occurrence."""
    data = path.read_bytes()
    magic, version, size, length, kind = struct.unpack_from('<4sIIII', data)
    if (magic, version, size, kind) != (b'glTF', 2, len(data), 0x4e4f534a):
        raise ValueError('unexpected binary glTF layout')
    scene = json.loads(data[20:20+length])
    if styles:
        apply_styles(scene, styles)
    unique = {}
    remap = []
    meshes = []
    for mesh in scene['meshes']:
        key = json.dumps(mesh, sort_keys=True, separators=(',', ':'))
        if key not in unique:
            unique[key] = len(meshes)
            meshes.append(mesh)
        remap.append(unique[key])
    scene['meshes'] = meshes
    for node in scene['nodes']:
        if 'mesh' in node:
            node['mesh'] = remap[node['mesh']]
    chunk = json.dumps(scene, separators=(',', ':'), allow_nan=False).encode()
    chunk += b' ' * (-len(chunk) % 4)
    header = struct.pack('<4sIIII', magic, version, size - length + len(chunk), len(chunk), kind)
    path.write_bytes(header + chunk + data[20+length:])


def publish(links, root, frames=None):
    """Export only to a new staging area, with no overwrite of authored STEP."""
    target = root / 'assembly.step'
    cache = root / 'cache'
    if target.exists() or any((cache / name).exists() for name in LEVELS):
        raise FileExistsError(root)
    with tempfile.TemporaryDirectory(dir=root) as folder:
        step = Path(folder) / 'assembly.step'
        doc = assembly(links, frames if frames is not None else {key: {} for key in links})
        writer = STEPCAFControl_Writer()
        if not writer.Transfer(doc) or writer.Write(str(step)) != IFSelect_RetDone:
            raise ValueError('STEP export failed')
        display_levels(read_step(step), Path(folder), links)
        cache.mkdir(exist_ok=True)
        target.hardlink_to(step)
        for name in LEVELS:
            (cache / name).hardlink_to(Path(folder) / name)
