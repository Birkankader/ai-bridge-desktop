"""
The office admin's things, designed in Blender: a crown and a royal cape for the figure, a name
plate, a ban hammer and a goblet for the desk, and a server rack for the lounge.

This script is the source of `adminModels.json` next to it, which `../models.ts` turns into the
room's meshes. Change a model here, run the script, and commit both files.

Run it from the repository root with Blender 4.2 or newer (written with 5.2), no window needed:

    "C:\\Program Files\\Blender Foundation\\Blender 5.2\\blender.exe" --background --factory-startup \
        --python webview/src/pages/OfficePage/room/models/admin_models.py

Add `-- --previews <folder>` to also render a picture of every model, and of the crown and cape on a
stand-in figure in its chair, into that folder (keep them out of the repository).

Units are metres. Blender is Z up with a thing's front at -Y; the room is Y up with the front at +Z,
so a point (x, y, z) is baked as (x, z, -y). Every model is built as the room expects it:

    crown        its band's foot at the origin; the figure wears it on its head
    cape         the ermine collar and its brooch, in the figure's body space (hips at the origin)
    capeMantle   the red cloth, hanging down from the origin; the figure hangs it from its shoulders
    nameplate, banhammer, goblet   their foot on the desk top at the origin
    serverrack   its feet on the floor at the origin

The baked file holds, per model and per material name, `positions`, `normals` and `indices` of a
triangle mesh. `../models.ts` gives each material name its look.
"""

import json
import math
import os
import sys
import warnings

import bmesh
import bpy
from mathutils import Matrix, Vector

# Blender 5 warns that `use_nodes` goes away in 6; it is still what turns nodes on in 4.
warnings.simplefilter("ignore", DeprecationWarning)

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "adminModels.json")

# Colours for the preview pictures only: (colour, metallic, roughness, emission strength).
# The room's own materials are in ../models.ts.
MATERIALS = {
    "gold": ("#f2c14e", 0.85, 0.3, 0.0),
    "steel": ("#c9ccd2", 0.8, 0.35, 0.0),
    "velvet": ("#b01e2f", 0.0, 0.85, 0.0),
    "ermine": ("#f7f2e6", 0.0, 0.9, 0.0),
    "ermineSpot": ("#2a2522", 0.0, 0.9, 0.0),
    "pearl": ("#fbf7ee", 0.2, 0.3, 0.0),
    "ruby": ("#e0284a", 0.1, 0.2, 0.6),
    "sapphire": ("#2f7fe8", 0.1, 0.2, 0.6),
    "emerald": ("#2fbf7a", 0.1, 0.2, 0.6),
    "wood": ("#5b3a24", 0.0, 0.7, 0.0),
    "ink": ("#1c1e23", 0.0, 0.7, 0.0),
    "banRed": ("#c8323a", 0.0, 0.6, 0.0),
    "wine": ("#6a1026", 0.0, 0.25, 0.0),
    "darkMetal": ("#2c3038", 0.4, 0.5, 0.0),
    "rackFace": ("#14171c", 0.0, 0.8, 0.0),
    "unit": ("#4a515e", 0.3, 0.55, 0.0),
    "screen": ("#3ee0c0", 0.0, 0.5, 2.0),
    "ledA": ("#3ee07a", 0.0, 0.5, 3.0),
    "ledB": ("#3ee07a", 0.0, 0.5, 3.0),
    "ledC": ("#ffb23e", 0.0, 0.5, 3.0),
    "ledD": ("#4aa8ff", 0.0, 0.5, 3.0),
    "ledE": ("#ff4d4d", 0.0, 0.5, 3.0),
    # The stand-in figure of the previews, never baked.
    "skin": ("#e8b48f", 0.0, 0.85, 0.0),
    "hair": ("#3a2a20", 0.0, 0.85, 0.0),
    "shirt": ("#4c7be8", 0.0, 0.85, 0.0),
    "chair": ("#5d6b7a", 0.0, 0.85, 0.0),
}


def linear(hex_colour):
    def channel(at):
        value = int(hex_colour[at:at + 2], 16) / 255
        return value / 12.92 if value <= 0.04045 else ((value + 0.055) / 1.055) ** 2.4
    return (channel(1), channel(3), channel(5), 1.0)


def make_materials():
    for name, (colour, metallic, roughness, emission) in MATERIALS.items():
        material = bpy.data.materials.new(name)
        material.use_nodes = True
        # As the room draws: a face seen from behind is not drawn, so one turned the wrong way shows as a hole.
        material.use_backface_culling = True
        shader = material.node_tree.nodes.get("Principled BSDF")
        shader.inputs["Base Color"].default_value = linear(colour)
        shader.inputs["Metallic"].default_value = metallic
        shader.inputs["Roughness"].default_value = roughness
        if emission:
            shader.inputs["Emission Color"].default_value = linear(colour)
            shader.inputs["Emission Strength"].default_value = emission


def T(x, y, z):
    return Matrix.Translation((x, y, z))


def R(axis, degrees):
    return Matrix.Rotation(math.radians(degrees), 4, axis)


def S(x, y, z):
    return Matrix.Diagonal((x, y, z, 1.0))


def lerp(a, b, share):
    return a + (b - a) * share


class Model:
    """One model: a collection of finished objects, each of one material."""

    def __init__(self, name):
        self.name = name
        self.collection = bpy.data.collections.new(name)
        bpy.context.scene.collection.children.link(self.collection)

    def add(self, bm, material, smooth=None, matrix=None, bevel=None, solidify=None, recalc=True):
        """A bmesh as an object of the model. `recalc` turns the faces of a closed shape outward."""
        if recalc:
            bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
        mesh = bpy.data.meshes.new(self.name)
        bm.to_mesh(mesh)
        bm.free()
        return self.add_mesh(mesh, material, smooth, matrix, bevel, solidify)

    def add_mesh(self, mesh, material, smooth=None, matrix=None, bevel=None, solidify=None):
        """
        A mesh as an object of the model: moved by `matrix`, bevelled (width, segments) or given a
        thickness, its modifiers applied, triangulated, and flat (`smooth` None) or smooth up to an
        angle in degrees.
        """
        if matrix is not None:
            mesh.transform(matrix)
            if matrix.determinant() < 0:
                mesh.flip_normals()
        obj = bpy.data.objects.new(self.name, mesh)
        self.collection.objects.link(obj)
        if bevel:
            modifier = obj.modifiers.new("bevel", "BEVEL")
            modifier.width = bevel[0]
            modifier.segments = bevel[1]
            modifier.limit_method = "ANGLE"
            modifier.angle_limit = math.radians(40)
        if solidify:
            modifier = obj.modifiers.new("solidify", "SOLIDIFY")
            modifier.thickness = solidify
            modifier.offset = 0
        bpy.context.view_layer.update()
        graph = bpy.context.evaluated_depsgraph_get()
        final = bpy.data.meshes.new_from_object(obj.evaluated_get(graph))
        obj.modifiers.clear()
        obj.data = final
        bpy.data.meshes.remove(mesh)
        triangles = bmesh.new()
        triangles.from_mesh(final)
        bmesh.ops.triangulate(triangles, faces=triangles.faces[:])
        triangles.to_mesh(final)
        triangles.free()
        final.materials.clear()
        final.materials.append(bpy.data.materials[material])
        if smooth is None:
            final.shade_flat()
        else:
            final.shade_smooth()
            final.set_sharp_from_angle(angle=math.radians(smooth))
        return obj


# --- Shapes -----------------------------------------------------------------------------------

def box(sx, sy, sz):
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1.0)
    bmesh.ops.scale(bm, vec=(sx, sy, sz), verts=bm.verts[:])
    return bm


def cylinder(r1, r2, height, segments=12):
    bm = bmesh.new()
    bmesh.ops.create_cone(bm, cap_ends=True, cap_tris=False, segments=segments, radius1=r1, radius2=r2, depth=height)
    return bm


def gem(radius):
    """A faceted stone: an icosahedron, to be shaded flat."""
    bm = bmesh.new()
    bmesh.ops.create_icosphere(bm, subdivisions=1, radius=radius)
    return bm


def ball(radius, around=10, up=6):
    bm = bmesh.new()
    bmesh.ops.create_uvsphere(bm, u_segments=around, v_segments=up, radius=radius)
    return bm


def plate(width, height):
    """A flat rectangle standing up, facing the front (-Y): a light, a slot, a panel on a face."""
    bm = bmesh.new()
    corners = [(-width / 2, 0, -height / 2), (width / 2, 0, -height / 2), (width / 2, 0, height / 2), (-width / 2, 0, height / 2)]
    bm.faces.new([bm.verts.new(corner) for corner in corners])
    return bm


def lathe(profile, segments, closed=False):
    """
    A profile of (radius, z) points turned around Z. A radius of 0 is a point on the axis. Walk the
    profile with the outside on the right hand (up an outer wall, down an inner one) and the faces
    look outward; `closed` joins the last point to the first.
    """
    bm = bmesh.new()
    rings = []
    for radius, z in profile:
        if radius < 1e-9:
            rings.append([bm.verts.new((0, 0, z))])
        else:
            rings.append([
                bm.verts.new((radius * math.cos(2 * math.pi * k / segments), radius * math.sin(2 * math.pi * k / segments), z))
                for k in range(segments)
            ])
    pairs = list(zip(rings, rings[1:]))
    if closed:
        pairs.append((rings[-1], rings[0]))
    for low, high in pairs:
        for k in range(segments):
            n = (k + 1) % segments
            if len(low) == 1 and len(high) == 1:
                continue
            if len(low) == 1:
                bm.faces.new((low[0], high[n], high[k]))
            elif len(high) == 1:
                bm.faces.new((low[k], low[n], high[0]))
            else:
                bm.faces.new((low[k], low[n], high[n], high[k]))
    return bm


def loft(rings, closed_around=True, closed_along=False):
    """Rings of the same number of points, joined ring to ring into quads."""
    bm = bmesh.new()
    verts = [[bm.verts.new(point) for point in ring] for ring in rings]
    count = len(rings[0])
    along = len(rings) if closed_along else len(rings) - 1
    around = count if closed_around else count - 1
    for i in range(along):
        a = verts[i]
        b = verts[(i + 1) % len(rings)]
        for j in range(around):
            k = (j + 1) % count
            bm.faces.new((a[j], a[k], b[k], b[j]))
    return bm


def text_mesh(body, depth):
    """Letters as a mesh in the XY plane, facing +Z, centred on the origin and one unit wide."""
    curve = bpy.data.curves.new("text", type="FONT")
    curve.body = body
    curve.size = 1.0
    curve.extrude = 0.5
    curve.align_x = "CENTER"
    curve.align_y = "CENTER"
    curve.resolution_u = 2
    # A little fatter than the font: the letters are read from across a room.
    curve.offset = 0.022
    curve.space_character = 1.08
    obj = bpy.data.objects.new("text", curve)
    bpy.context.scene.collection.objects.link(obj)
    bpy.context.view_layer.update()
    graph = bpy.context.evaluated_depsgraph_get()
    mesh = bpy.data.meshes.new_from_object(obj.evaluated_get(graph))
    bpy.data.objects.remove(obj)
    bpy.data.curves.remove(curve)
    xs = [vertex.co.x for vertex in mesh.vertices]
    ys = [vertex.co.y for vertex in mesh.vertices]
    width = max(xs) - min(xs)
    centre = Vector(((max(xs) + min(xs)) / 2, (max(ys) + min(ys)) / 2, 0))
    mesh.transform(Matrix.Diagonal((1 / width, 1 / width, depth, 1.0)) @ Matrix.Translation(-centre))
    # Letters lie on something: their back is never seen.
    bm = bmesh.new()
    bm.from_mesh(mesh)
    bmesh.ops.delete(bm, geom=[face for face in bm.faces if face.normal.z < -0.5], context="FACES")
    bm.to_mesh(mesh)
    bm.free()
    return mesh


# --- The crown --------------------------------------------------------------------------------

CROWN_INNER = 0.155
CROWN_OUTER = 0.178
CROWN_BAND = 0.052


def crown_point(angle, half_width, height, flare, tip):
    """One point of the crown: a tooth that follows the band's curve and leans outward to its tip."""
    rows = [
        (CROWN_BAND - 0.004, half_width, CROWN_INNER + 0.002, CROWN_OUTER + 0.006),
        (CROWN_BAND + height * 0.5, half_width * 0.66, CROWN_INNER + 0.004 + flare * 0.45, CROWN_OUTER + 0.003 + flare * 0.45),
        (CROWN_BAND + height, tip, CROWN_INNER + 0.012 + flare, CROWN_OUTER - 0.006 + flare),
    ]
    bm = bmesh.new()
    grid = []
    for z, width, inner, outer in rows:
        ring = []
        for offset in (-width, 0.0, width):
            a = angle + offset
            ring.append((
                bm.verts.new((inner * math.cos(a), inner * math.sin(a), z)),
                bm.verts.new((outer * math.cos(a), outer * math.sin(a), z)),
            ))
        grid.append(ring)
    for i in range(len(rows) - 1):
        for j in range(2):
            a0, a1, b0, b1 = grid[i][j], grid[i][j + 1], grid[i + 1][j], grid[i + 1][j + 1]
            bm.faces.new((a0[1], a1[1], b1[1], b0[1]))
            bm.faces.new((a1[0], a0[0], b0[0], b1[0]))
        bm.faces.new((grid[i][0][0], grid[i][0][1], grid[i + 1][0][1], grid[i + 1][0][0]))
        bm.faces.new((grid[i][2][1], grid[i][2][0], grid[i + 1][2][0], grid[i + 1][2][1]))
    top, bottom = grid[-1], grid[0]
    bm.faces.new((top[0][1], top[1][1], top[2][1], top[2][0], top[1][0], top[0][0]))
    bm.faces.new((bottom[0][0], bottom[1][0], bottom[2][0], bottom[2][1], bottom[1][1], bottom[0][1]))
    return bm


def arch(direction, radius, base, height, width, thickness, steps=10):
    """A band over the crown's cap from one side to the other, through the top."""
    across = Vector((-direction.y, direction.x, 0))
    rings = []
    for i in range(steps + 1):
        phi = math.pi * i / steps
        centre = direction * (radius * math.cos(phi)) + Vector((0, 0, base + height * math.sin(phi)))
        outward = (direction * (math.cos(phi) * height) + Vector((0, 0, math.sin(phi) * radius))).normalized()
        rings.append([
            centre - across * (width / 2),
            centre + across * (width / 2),
            centre + across * (width / 2) + outward * thickness,
            centre - across * (width / 2) + outward * thickness,
        ])
    bm = loft(rings)
    bm.verts.ensure_lookup_table()
    bm.faces.new([bm.verts[i] for i in range(4)])
    bm.faces.new([bm.verts[len(bm.verts) - 4 + i] for i in range(4)])
    return bm


def build_crown(model, base=None, rich=True):
    """
    A golden crown: a band with a rolled rim, six tall points with a ball each and six short ones
    with a pearl, a stone under every tall point (a ruby at the front). `rich` adds what a king's
    has: a red velvet cap, two arches over it, and an orb with a cross.
    """
    base = base or Matrix.Identity(4)
    ri, ro, bh = CROWN_INNER, CROWN_OUTER, CROWN_BAND
    band = lathe([
        (ri, 0), (ro + 0.007, 0), (ro + 0.009, 0.009), (ro, 0.015),
        (ro, bh - 0.013), (ro + 0.009, bh - 0.007), (ro + 0.009, bh), (ri, bh),
    ], 24, closed=True)
    model.add(band, "gold", smooth=40, matrix=base, recalc=False)
    stones = ["ruby", "sapphire", "emerald", "ruby", "sapphire", "emerald"]
    for k in range(6):
        angle = math.radians(-90 + k * 60)
        height, flare = 0.072, 0.016
        model.add(crown_point(angle, math.radians(15), height, flare, math.radians(2.5)), "gold", smooth=40, matrix=base)
        tip = (ri + ro) / 2 + 0.003 + flare
        model.add(ball(0.016, 8, 5), "gold", smooth=60,
                  matrix=base @ T(tip * math.cos(angle), tip * math.sin(angle), bh + height + 0.012))
        size = 1.4 if k == 0 else 1.0
        model.add(gem(0.016 * size), stones[k],
                  matrix=base @ T((ro + 0.003) * math.cos(angle), (ro + 0.003) * math.sin(angle), bh / 2)
                  @ R("Z", math.degrees(angle)) @ S(0.5, 1.0, 1.15))
        between = angle + math.radians(30)
        model.add(crown_point(between, math.radians(9), 0.03, 0.006, math.radians(1.5)), "gold", smooth=40, matrix=base)
        pearl = (ri + ro) / 2 + 0.005
        model.add(gem(0.0105), "pearl", smooth=60,
                  matrix=base @ T(pearl * math.cos(between), pearl * math.sin(between), bh + 0.03 + 0.008))
    if not rich:
        return
    dome_r, dome_z, dome_h = ri + 0.004, bh - 0.004, 0.07
    profile = []
    for i in range(6):
        phi = (math.pi / 2) * i / 5
        profile.append((dome_r * math.cos(phi) if i < 5 else 0.0, dome_z + dome_h * math.sin(phi)))
    model.add(lathe(profile, 24), "velvet", smooth=60, matrix=base, recalc=False)
    for direction in (Vector((1, 0, 0)), Vector((0, 1, 0))):
        model.add(arch(direction, dome_r + 0.003, dome_z, dome_h + 0.003, 0.024, 0.008), "gold", smooth=40, matrix=base)
    top = dome_z + dome_h
    model.add(ball(0.02, 10, 6), "gold", smooth=60, matrix=base @ T(0, 0, top + 0.022))
    model.add(box(0.009, 0.009, 0.03), "gold", matrix=base @ T(0, 0, top + 0.052))
    model.add(box(0.026, 0.009, 0.009), "gold", matrix=base @ T(0, 0, top + 0.054))


# --- The cape ---------------------------------------------------------------------------------

# Where the figure hangs the mantle, in its body space: inside the collar, which hides its top edge.
MANTLE_TOP = 0.35

def collar_frame(a):
    """
    The ermine collar at angle `a` around the neck (0 at the front): the middle of its cross-section
    and the three directions it is drawn in: down its slope from the neck to the shoulder, along the
    collar, and out of its upper face.
    """
    def edges(angle):
        dip = 0.022 * max(0.0, math.cos(angle)) ** 2
        inner = Vector((0.106 * math.sin(angle), -0.098 * math.cos(angle), 0.434 - dip * 0.6))
        outer = Vector((0.274 * math.sin(angle), -0.198 * math.cos(angle), 0.338 - dip))
        return inner, outer
    inner, outer = edges(a)
    before, after = edges(a - 0.01), edges(a + 0.01)
    along = ((after[0] + after[1]) - (before[0] + before[1])).normalized()
    slope = (outer - inner).normalized()
    up = slope.cross(along)
    if up.z < 0:
        up = -up
    return (inner + outer) / 2, slope, along, up, (outer - inner).length / 2 + 0.014


def build_cape(model, base=None):
    """The cape's collar in the figure's body space: white ermine with its black tails, and a gold brooch with a ruby."""
    base = base or Matrix.Identity(4)
    around, section, thick = 24, 8, 0.027
    rings = []
    for i in range(around):
        centre, slope, _along, up, half = collar_frame(2 * math.pi * i / around)
        rings.append([
            centre + slope * (half * math.cos(2 * math.pi * j / section)) + up * (thick * math.sin(2 * math.pi * j / section))
            for j in range(section)
        ])
    model.add(loft(rings, closed_along=True), "ermine", smooth=70, matrix=base)
    # Ermine tails: small dark tufts on the fur, a row near the neck and a row near the edge.
    for k in range(13):
        a = 2 * math.pi * (k + 0.5) / 13
        # None under the brooch.
        if abs(math.atan2(math.sin(a), math.cos(a))) < 0.3:
            continue
        centre, slope, along, up, half = collar_frame(a)
        shift = half * (0.42 if k % 2 else -0.3)
        lift = thick * math.sqrt(max(0.0, 1 - (shift / half) ** 2)) * 0.97
        frame = Matrix((
            (slope.x, along.x, up.x, 0),
            (slope.y, along.y, up.y, 0),
            (slope.z, along.z, up.z, 0),
            (0, 0, 0, 1),
        ))
        model.add(gem(1.0), "ermineSpot", smooth=70,
                  matrix=base @ Matrix.Translation(centre + slope * shift + up * lift) @ frame @ S(0.021, 0.0095, 0.006))
    centre, slope, along, up, half = collar_frame(0.0)
    frame = Matrix((
        (along.x, slope.x, up.x, 0),
        (along.y, slope.y, up.y, 0),
        (along.z, slope.z, up.z, 0),
        (0, 0, 0, 1),
    ))
    if frame.determinant() < 0:
        frame = frame @ S(-1, 1, 1)
    at = centre + slope * (half * 0.15) + up * thick
    model.add(cylinder(0.036, 0.03, 0.012, 12), "gold", smooth=40, matrix=base @ Matrix.Translation(at + up * 0.004) @ frame)
    model.add(gem(0.019), "ruby", matrix=base @ Matrix.Translation(at + up * 0.012) @ frame @ S(1, 1, 0.6))


def build_mantle(model, base=None):
    """
    The cape's red cloth, hanging from the origin: over the shoulders at the top, down the back in
    soft folds, with an ermine hem. A sheet given its thickness by Solidify.
    """
    base = base or Matrix.Identity(4)
    across, down, length = 18, 7, 0.33

    def point(u, v):
        half = math.radians(lerp(100, 80, v))
        rx = lerp(0.25, 0.305, v ** 0.8)
        ry = lerp(0.148, 0.158, v ** 0.7)
        fold = 0.02 * v ** 1.3 * math.cos(u * math.pi * 3.5)
        theta = u * half
        return Vector((math.sin(theta) * (rx + fold), math.cos(theta) * (ry + fold), -length * v))

    rows = [[point(-1 + 2 * i / across, j / down) for i in range(across + 1)] for j in range(down + 1)]
    cloth = loft(rows, closed_around=False)
    model.add(cloth, "velvet", smooth=70, matrix=base, solidify=0.014, recalc=False)
    hem = []
    for i in range(across + 1):
        centre = point(-1 + 2 * i / across, 1.0)
        outward = Vector((centre.x, centre.y, 0)).normalized()
        hem.append([
            centre + outward * (0.013 * math.cos(2 * math.pi * j / 6)) + Vector((0, 0, 0.02 * math.sin(2 * math.pi * j / 6)))
            for j in range(6)
        ])
    trim = loft(hem)
    trim.verts.ensure_lookup_table()
    trim.faces.new([trim.verts[i] for i in range(6)])
    trim.faces.new([trim.verts[len(trim.verts) - 6 + i] for i in range(6)])
    model.add(trim, "ermine", smooth=70, matrix=base)


# --- The desk things ---------------------------------------------------------------------------

def build_nameplate(model):
    """A golden tent of a name plate that reads ADMIN on both sides: dark panels, raised golden letters."""
    width, half_depth, height, top = 0.3, 0.043, 0.078, 0.007
    bm = bmesh.new()
    section = [(-half_depth, 0), (half_depth, 0), (top, height), (-top, height)]
    left = [bm.verts.new((-width / 2, y, z)) for y, z in section]
    right = [bm.verts.new((width / 2, y, z)) for y, z in section]
    for i in range(4):
        n = (i + 1) % 4
        bm.faces.new((left[i], left[n], right[n], right[i]))
    bm.faces.new(left)
    bm.faces.new(list(reversed(right)))
    model.add(bm, "gold", smooth=30, bevel=(0.004, 2))
    run = half_depth - top
    face = math.hypot(height, run)
    tilt = math.degrees(math.atan2(height, run))
    normal = Vector((0, -height / face, run / face))
    centre = Vector((0, -(half_depth + top) / 2, height / 2))
    for turn in (0, 180):
        side = R("Z", turn)
        model.add(box(width - 0.03, face - 0.02, 0.003), "ink", matrix=side @ Matrix.Translation(centre + normal * 0.0012) @ R("X", tilt))
        model.add_mesh(text_mesh("ADMIN", 0.004), "gold",
                       matrix=side @ Matrix.Translation(centre + normal * 0.0045) @ R("X", tilt) @ S(0.2, 0.2, 1))
        for x in (-0.123, 0.123):
            model.add(gem(0.007), "ruby",
                      matrix=side @ Matrix.Translation(centre + Vector((x, 0, 0)) + normal * 0.004) @ R("X", tilt) @ S(1, 1, 0.6))


def build_banhammer(model):
    """The ban hammer, standing on its handle in a small wooden stand: a red head between golden caps that says BAN."""
    plinth = 0.024
    model.add(box(0.17, 0.11, plinth), "wood", matrix=T(0, 0, plinth / 2), bevel=(0.005, 1))
    model.add(box(0.09, 0.004, 0.011), "gold", matrix=T(0, -0.055, plinth / 2))
    model.add(cylinder(0.022, 0.016, 0.022, 10), "gold", smooth=40, matrix=T(0, 0, plinth + 0.011))
    handle = 0.19
    model.add(cylinder(0.0115, 0.0115, handle, 8), "wood", smooth=50, matrix=T(0, 0, plinth + handle / 2))
    for z in (0.085, 0.103):
        model.add(cylinder(0.0148, 0.0148, 0.008, 8), "gold", smooth=50, matrix=T(0, 0, z))
    head_z = plinth + handle + 0.026
    length, side = 0.15, 0.076
    model.add(box(length, side, side), "banRed", matrix=T(0, 0, head_z), bevel=(0.008, 1))
    for x in (-1, 1):
        model.add(box(0.024, side + 0.014, side + 0.014), "gold", matrix=T(x * (length / 2 + 0.006), 0, head_z), bevel=(0.006, 1))
    for turn in (0, 180):
        model.add_mesh(text_mesh("BAN", 0.004), "gold",
                       matrix=R("Z", turn) @ T(0, -side / 2 - 0.0015, head_z) @ R("X", 90) @ S(0.105, 0.105, 1))


def build_goblet(model):
    """A golden goblet with stones around its cup and wine in it."""
    model.add(lathe([
        (0, 0), (0.04, 0), (0.043, 0.005), (0.04, 0.011), (0.02, 0.018), (0.011, 0.03), (0.0095, 0.05),
        (0.017, 0.057), (0.017, 0.064), (0.0095, 0.071), (0.011, 0.085), (0.03, 0.097), (0.047, 0.113),
        (0.051, 0.117), (0.049, 0.122), (0.053, 0.145), (0.056, 0.172), (0.051, 0.172), (0.049, 0.152),
    ], 14), "gold", smooth=50, recalc=False)
    model.add(lathe([(0.049, 0.152), (0, 0.152)], 14), "wine", smooth=50, recalc=False)
    stones = ["ruby", "emerald", "sapphire"]
    for k in range(6):
        angle = math.radians(-90 + k * 60)
        model.add(gem(0.0105), stones[k % 3],
                  matrix=T(0.0515 * math.cos(angle), 0.0515 * math.sin(angle), 0.136) @ R("Z", math.degrees(angle)) @ S(0.5, 1, 1.2))


# --- The server rack ----------------------------------------------------------------------------

def build_serverrack(model):
    """
    A server cabinet for the lounge: rows of servers, a switch, disks and a power unit behind status
    lights, golden trim on top and a small crown on a cushion. The lights are five materials (`ledA` to
    `ledE`) so the room can blink each group in its own rhythm.
    """
    width, depth, height, foot = 0.62, 0.64, 1.7, 0.05
    front = -depth / 2
    model.add(box(width, depth, height), "darkMetal", matrix=T(0, 0, foot + height / 2), bevel=(0.012, 1))
    for sx in (-1, 1):
        for sy in (-1, 1):
            model.add(cylinder(0.032, 0.026, foot, 8), "ink", smooth=50,
                      matrix=T(sx * (width / 2 - 0.07), sy * (depth / 2 - 0.07), foot / 2))
    model.add(plate(width - 0.1, height - 0.12), "rackFace", matrix=T(0, front - 0.002, foot + height / 2), recalc=False)

    unit_width = 0.47
    face = front - 0.024
    decal = face - 0.0015
    state = [7]

    def led():
        """Which group the next light is in: mostly steady green, some blinking."""
        state[0] = (state[0] * 1103515245 + 12345) & 0x7FFFFFFF
        return ["ledA", "ledA", "ledB", "ledB", "ledC", "ledD", "ledD"][(state[0] >> 8) % 7]

    def mark(material, w, h, x, z):
        model.add(plate(w, h), material, matrix=T(x, decal, z), recalc=False)

    def unit(z, h, handles=True):
        model.add(box(unit_width, 0.022, h), "unit", matrix=T(0, front - 0.013, z))
        if handles:
            for sx in (-1, 1):
                model.add(box(0.012, 0.014, h * 0.62), "steel", matrix=T(sx * (unit_width / 2 - 0.014), face - 0.007, z))

    def switch(z, h):
        unit(z, h, handles=False)
        for i in range(10):
            x = -0.18 + i * 0.04
            mark(led(), 0.018, 0.016, x, z + h * 0.2)
            mark("rackFace", 0.024, 0.02, x, z - h * 0.18)

    def server(z, h):
        unit(z, h)
        for i, material in enumerate(("ledA", led(), led())):
            mark(material, 0.018, 0.018, -0.185 + i * 0.03, z + h * 0.18)
        mark("rackFace", 0.07, 0.016, -0.159, z - h * 0.2)
        for i in range(4):
            mark("rackFace", 0.23, 0.009, 0.075, z + (i - 1.5) * 0.019)

    def storage(z, h):
        unit(z, h)
        for row in (-1, 1):
            for column in range(5):
                x = (column - 2) * 0.082
                bay_z = z + row * h * 0.23
                mark("rackFace", 0.07, h * 0.36, x, bay_z)
                model.add(plate(0.018, 0.012), led(), matrix=T(x - 0.018, decal - 0.001, bay_z - h * 0.11), recalc=False)

    def vents(z, h):
        unit(z, h, handles=False)
        for i in range(5):
            mark("rackFace", 0.4, 0.01, 0, z + (i - 2) * 0.022)

    def power(z, h):
        unit(z, h)
        mark("screen", 0.15, 0.075, -0.1, z + 0.01)
        mark("ledA", 0.022, 0.022, 0.07, z + 0.02)
        mark("ledC", 0.022, 0.022, 0.11, z + 0.02)
        mark("ledE", 0.022, 0.022, 0.15, z + 0.02)
        mark("rackFace", 0.11, 0.012, 0.11, z - 0.04)

    rows = [(switch, 0.09), (server, 0.1), (server, 0.1), (server, 0.1), (storage, 0.19), (storage, 0.19),
            (server, 0.1), (server, 0.1), (vents, 0.13), (power, 0.2)]
    gap = 0.016
    z = foot + height - 0.075
    for build, h in rows:
        build(z - h / 2, h)
        z -= h + gap

    # Slots in both sides, near the top.
    for sx in (-1, 1):
        for i in range(6):
            model.add(plate(0.36, 0.012), "rackFace",
                      matrix=T(sx * (width / 2 + 0.0015), 0, foot + height - 0.2 - i * 0.034) @ R("Z", sx * 90), recalc=False)
    top = foot + height
    model.add(box(width + 0.02, depth + 0.02, 0.03), "gold", matrix=T(0, 0, top + 0.012), bevel=(0.006, 1))
    # The crown rests on a red cushion, or it would be gold on gold.
    model.add(box(0.36, 0.36, 0.05), "velvet", smooth=50, matrix=T(0, 0, top + 0.05), bevel=(0.018, 2))
    build_crown(model, base=T(0, 0, top + 0.072) @ Matrix.Scale(0.85, 4), rich=False)


# --- Baking -----------------------------------------------------------------------------------

def number(value, digits):
    rounded = round(value, digits) + 0.0
    return int(rounded) if rounded == int(rounded) else rounded


def bake(model):
    """
    Per material name, the model's triangles in the room's axes, vertices shared where position and
    normal agree. Blender does not hand back a modifier's faces in the same order at every run, so the
    triangles are written sorted: the same script then writes the same bytes.
    """
    triangles = {}
    for obj in model.collection.objects:
        mesh = obj.data
        normals = mesh.corner_normals
        for polygon in mesh.polygons:
            corners = []
            for loop in polygon.loop_indices:
                co = mesh.vertices[mesh.loops[loop].vertex_index].co
                normal = normals[loop].vector
                position = (number(co.x, 4), number(co.z, 4), number(-co.y, 4))
                direction = (number(normal.x, 2), number(normal.z, 2), number(-normal.y, 2))
                corners.append((position, direction))
            # Its least corner first, the winding kept.
            first = corners.index(min(corners))
            triangles.setdefault(mesh.materials[0].name, []).append(tuple(corners[first:] + corners[:first]))
    parts = {}
    for name in sorted(triangles):
        seen = {}
        part = parts[name] = {"positions": [], "normals": [], "indices": []}
        for triangle in sorted(triangles[name]):
            for key in triangle:
                index = seen.get(key)
                if index is None:
                    index = seen[key] = len(seen)
                    part["positions"].extend(key[0])
                    part["normals"].extend(key[1])
                part["indices"].append(index)
    return parts


def write(models):
    compact = lambda value: json.dumps(value, separators=(",", ":"))
    lines = ["{", '"about":"Baked by admin_models.py, the Blender source of these models. Do not edit by hand.",', '"models":{']
    for m, (name, parts) in enumerate(models.items()):
        lines.append(f"{compact(name)}:{{")
        for p, (material, part) in enumerate(parts.items()):
            lines.append(f"{compact(material)}:{compact(part)}{',' if p < len(parts) - 1 else ''}")
        lines.append("}" + ("," if m < len(models) - 1 else ""))
    lines += ["}", "}"]
    with open(OUT, "w", encoding="utf-8", newline="\n") as file:
        file.write("\n".join(lines) + "\n")


# --- Previews ---------------------------------------------------------------------------------

def build_figure(model):
    """A stand-in for the room's figure in its chair, in body space, to judge how the crown and cape sit."""
    model.add(ball(1.0, 16, 10), "shirt", smooth=70, matrix=T(0, 0, 0.2) @ S(0.17, 0.136, 0.27))
    model.add(ball(0.2, 20, 14), "skin", smooth=70, matrix=T(0, 0, 0.6))
    cap = [(0.212 * math.sin(phi), 0.212 * math.cos(phi)) for phi in [0.42 * math.pi * i / 6 for i in range(7)]]
    cap[0] = (0.0, 0.212)
    model.add(lathe(list(reversed(cap)), 20), "hair", smooth=70, matrix=T(0, 0, 0.61) @ R("X", -20), recalc=False)
    for sx in (-1, 1):
        model.add(cylinder(0.058, 0.058, 0.26, 10), "shirt", smooth=70,
                  matrix=T(sx * 0.2, 0, 0.34) @ R("X", -35) @ T(0, 0, -0.11))
        model.add(ball(0.058, 10, 6), "shirt", smooth=70, matrix=T(sx * 0.2, 0, 0.31))
    model.add(box(0.5, 0.48, 0.08), "chair", matrix=T(0, 0, -0.08), bevel=(0.03, 2), smooth=40)
    model.add(box(0.48, 0.07, 0.46), "chair", matrix=T(0, 0.25, 0.24) @ R("X", -5.7), bevel=(0.03, 2), smooth=40)
    build_crown(model, base=T(0, 0, 0.44 + 0.29) @ R("X", -4))
    build_cape(model)
    build_mantle(model, base=T(0, 0, MANTLE_TOP))


def render_previews(folder, models, figure):
    os.makedirs(folder, exist_ok=True)
    scene = bpy.context.scene
    scene.render.engine = "BLENDER_EEVEE"
    scene.render.resolution_x = 800
    scene.render.resolution_y = 600
    scene.render.image_settings.file_format = "PNG"
    scene.view_settings.view_transform = "Standard"
    world = scene.world or bpy.data.worlds.new("World")
    scene.world = world
    world.use_nodes = True
    background = world.node_tree.nodes.get("Background")
    if background:
        background.inputs[0].default_value = (0.62, 0.66, 0.72, 1.0)
        background.inputs[1].default_value = 1.0
    sun_data = bpy.data.lights.new("sun", "SUN")
    sun_data.energy = 3.0
    sun = bpy.data.objects.new("sun", sun_data)
    sun.rotation_euler = (math.radians(50), 0, math.radians(30))
    scene.collection.objects.link(sun)
    camera_data = bpy.data.cameras.new("camera")
    camera_data.type = "ORTHO"
    camera = bpy.data.objects.new("camera", camera_data)
    scene.collection.objects.link(camera)
    scene.camera = camera

    everything = list(models) + [figure]

    def shot(model, name, direction):
        for other in everything:
            other.collection.hide_render = other is not model
        corners = [obj.matrix_world @ Vector(corner) for obj in model.collection.objects for corner in obj.bound_box]
        low = Vector((min(c.x for c in corners), min(c.y for c in corners), min(c.z for c in corners)))
        high = Vector((max(c.x for c in corners), max(c.y for c in corners), max(c.z for c in corners)))
        centre = (low + high) / 2
        towards = Vector(direction).normalized()
        camera.location = centre + towards * 10
        camera.rotation_euler = (-towards).to_track_quat("-Z", "Y").to_euler()
        camera_data.ortho_scale = (high - low).length * 1.5
        camera_data.clip_end = 50
        scene.render.filepath = os.path.join(folder, f"{name}.png")
        bpy.ops.render.render(write_still=True)

    # The direction the shop's own pictures are drawn from, and the other side.
    for model in models:
        shot(model, model.name, (0.9, -1.5, 0.85))
        shot(model, f"{model.name}_back", (-0.9, 1.5, 0.85))
    shot(figure, "figure_front", (0.7, -1.5, 0.55))
    shot(figure, "figure_back", (-0.8, 1.5, 0.7))
    shot(figure, "figure_side", (1.5, -0.25, 0.3))
    shot(figure, "figure_above", (0.5, -0.9, 1.5))


def main():
    arguments = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    previews = arguments[arguments.index("--previews") + 1] if "--previews" in arguments else None

    for obj in list(bpy.data.objects):
        bpy.data.objects.remove(obj)
    make_materials()

    builders = [
        ("crown", build_crown),
        ("cape", build_cape),
        ("capeMantle", build_mantle),
        ("nameplate", build_nameplate),
        ("banhammer", build_banhammer),
        ("goblet", build_goblet),
        ("serverrack", build_serverrack),
    ]
    models = []
    for name, build in builders:
        model = Model(name)
        build(model)
        models.append(model)
    baked = {model.name: bake(model) for model in models}
    write(baked)
    for name, parts in baked.items():
        triangles = sum(len(part["indices"]) for part in parts.values()) // 3
        vertices = sum(len(part["positions"]) for part in parts.values()) // 3
        print(f"BAKED {name}: {triangles} triangles, {vertices} vertices, {len(parts)} materials")
    print(f"WROTE {OUT} ({os.path.getsize(OUT)} bytes)")

    if previews:
        figure = Model("figure")
        build_figure(figure)
        render_previews(previews, models, figure)
        print(f"PREVIEWS {previews}")


main()
