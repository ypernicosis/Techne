"""Low-poly portrait: the techne head cage fitted to the 3DDFA face and
textured with the front photo. This is the tutorial's low-poly route with the
measured shell as the shrinkwrap target.

    blender -b -P tools/portrait/build_lowpoly_portrait.py -- <dir>
"""
import bpy, bmesh, math, os, sys
import numpy as np
from mathutils import Vector

ROOT = sys.argv[-1] if sys.argv[-1].startswith('/') else '/tmp/portrait'
BASE = os.path.join(ROOT, 'head_base.obj')
FACE = os.path.join(ROOT, 'face.obj')
TEX = os.path.join(ROOT, 'face_texture.jpg')
HAIR = os.path.join(ROOT, 'hair_front.png')

bpy.ops.wm.read_factory_settings(use_empty=True)

def mat(name, color, rough=0.55, metal=0.0):
    m = bpy.data.materials.new(name); m.use_nodes = True
    b = m.node_tree.nodes['Principled BSDF']
    b.inputs['Base Color'].default_value = (*color, 1)
    b.inputs['Roughness'].default_value = rough
    b.inputs['Metallic'].default_value = metal
    return m

skin = mat('skin', (0.33, 0.24, 0.18), 0.58)
hair = mat('hair', (0.012, 0.010, 0.009), 0.62)
shirt = mat('shirt', (0.88, 0.88, 0.85), 0.78)
metal = mat('metal', (0.78, 0.78, 0.80), 0.24, 1.0)
face_mat = bpy.data.materials.new('face'); face_mat.use_nodes = True
nt = face_mat.node_tree; bsdf = nt.nodes['Principled BSDF']
tex = nt.nodes.new('ShaderNodeTexImage'); tex.image = bpy.data.images.load(TEX)
tex.image.colorspace_settings.name = 'sRGB'
mix = nt.nodes.new('ShaderNodeMixRGB'); mix.blend_type = 'MULTIPLY'
mix.inputs['Fac'].default_value = 0.18
mix.inputs['Color2'].default_value = (1.0, 0.94, 0.88, 1)
nt.links.new(tex.outputs['Color'], mix.inputs['Color1'])
nt.links.new(mix.outputs['Color'], bsdf.inputs['Base Color'])
bsdf.inputs['Roughness'].default_value = 0.52

# ── face source (texture + UV fit + shrinkwrap target) ───────────────────
bpy.ops.wm.obj_import(filepath=FACE, forward_axis='NEGATIVE_Y', up_axis='Z')
face = [o for o in bpy.context.selected_objects if o.type == 'MESH'][0]
face.rotation_euler = (0, 0, 0)
face.name = 'face_src'
face.data.materials.clear(); face.data.materials.append(face_mat)

# fit x,z -> u,v from the face's UVs
uvl = face.data.uv_layers.active.data
samples = {}
for poly in face.data.polygons:
    for li, vi in zip(poly.loop_indices, poly.vertices):
        if vi not in samples:
            co = face.data.vertices[vi].co
            samples[vi] = (co.x, co.z, uvl[li].uv[0], uvl[li].uv[1])
A = np.array([[x, z, 1.0] for (x, z, u, v) in samples.values()])
Bu = np.array([u for (x, z, u, v) in samples.values()])
Bv = np.array([v for (x, z, u, v) in samples.values()])
cu, _, _, _ = np.linalg.lstsq(A, Bu, rcond=None)
cv, _, _, _ = np.linalg.lstsq(A, Bv, rcond=None)

# ── low-poly head, transformed to the face bounds ────────────────────────
bpy.ops.wm.obj_import(filepath=BASE, forward_axis='NEGATIVE_Y', up_axis='Z')
head = [o for o in bpy.context.selected_objects if o.type == 'MESH'][0]
head.rotation_euler = (0, 0, 0)
head.name = 'head'
head.scale = (1.078, 0.50, 0.940)
head.location = (0.0, 0.605, -0.020)
bpy.ops.object.transform_apply(location=True, scale=True, rotation=True)
print('head bounds', [round(v, 3) for v in head.dimensions])

# front group: vertices with y < 0.42
vg = head.vertex_groups.new(name='front')
front_ids = [v.index for v in head.data.vertices if v.co.y < 0.42]
vg.add(front_ids, 1.0, 'REPLACE')

# shrinkwrap the front to the measured face
sw = head.modifiers.new('fit', 'SHRINKWRAP')
sw.target = face
sw.wrap_method = 'PROJECT'
sw.use_project_y = True
sw.use_negative_direction = True
sw.use_positive_direction = True
sw.vertex_group = 'front'
sw.wrap_mode = 'ABOVE_SURFACE'
bpy.context.view_layer.objects.active = head
bpy.ops.object.modifier_apply(modifier=sw.name)

# ── UVs: map x,z like the face, so the photo lands on the face ───────────
if not head.data.uv_layers:
    head.data.uv_layers.new(name='UVMap')
uvh = head.data.uv_layers.active.data
for poly in head.data.polygons:
    for li, vi in zip(poly.loop_indices, poly.vertices):
        co = head.data.vertices[vi].co
        uvh[li].uv = (cu[0] * co.x + cu[1] * co.z + cu[2],
                      cv[0] * co.x + cv[1] * co.z + cv[2])
head.data.materials.clear(); head.data.materials.append(face_mat); head.data.materials.append(skin)
for p in head.data.polygons:
    c = p.center
    if c.y < 0.43 and -0.03 < c.z < 0.92 and abs(c.x) < 0.40:
        p.material_index = 0
    else:
        p.material_index = 1
    p.use_smooth = True

# ── hair cap: duplicate the upper/back faces, offset outward, dark ───────
bm = bmesh.new(); bm.from_mesh(head.data)
cap_faces = []
for f in bm.faces:
    c = f.calc_center_median()
    if c.z > 0.52 and (c.y > 0.40 or c.z > 0.76):
        cap_faces.append(f)
cap = bmesh.ops.duplicate(bm, geom=cap_faces)
cap_verts = [g for g in cap['geom'] if isinstance(g, bmesh.types.BMVert)]
for v in cap_verts:
    v.co += v.normal * 0.012
cap_faces = [g for g in cap['geom'] if isinstance(g, bmesh.types.BMFace)]
for f in cap_faces:
    f.material_index = 2
bm.to_mesh(head.data); bm.free()
head.data.materials.append(hair)

# ── ears / neck / shoulders / chain ─────────────────────────────────────
for side in (-1, 1):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=24, ring_count=16, radius=1.0, location=(side * 0.40, 0.40, 0.46))
    ear = bpy.context.active_object; ear.name = 'ear'
    ear.scale = (0.045, 0.075, 0.115); bpy.ops.object.transform_apply(scale=True)
    ear.data.materials.append(skin)
    for p in ear.data.polygons: p.use_smooth = True
    bpy.ops.mesh.primitive_torus_add(major_radius=0.032, minor_radius=0.004, major_segments=24, minor_segments=8,
                                     location=(side * 0.425, 0.42, 0.37), rotation=(math.radians(90), 0, 0))
    h = bpy.context.active_object; h.name = 'hoop'; h.data.materials.append(metal)

bpy.ops.mesh.primitive_uv_sphere_add(segments=48, ring_count=24, radius=1.0, location=(0, 0.46, -0.46))
torso = bpy.context.active_object; torso.name = 'tank'
torso.scale = (0.62, 0.26, 0.20); bpy.ops.object.transform_apply(scale=True)
torso.data.materials.append(shirt)
for p in torso.data.polygons: p.use_smooth = True

bpy.ops.mesh.primitive_torus_add(major_radius=0.175, minor_radius=0.0035, major_segments=64, minor_segments=8,
                                 location=(0, 0.44, -0.24), rotation=(math.radians(90), 0, 0))
chain = bpy.context.active_object; chain.name = 'chain'; chain.data.materials.append(metal)

# ── photo hair card ──────────────────────────────────────────────────────
hm = bpy.data.materials.new('haircard'); hm.use_nodes = True
hnt = hm.node_tree; hb = hnt.nodes['Principled BSDF']
hi = hnt.nodes.new('ShaderNodeTexImage'); hi.image = bpy.data.images.load(HAIR)
hi.image.colorspace_settings.name = 'sRGB'; hi.image.alpha_mode = 'STRAIGHT'
hnt.links.new(hi.outputs['Color'], hb.inputs['Base Color'])
hnt.links.new(hi.outputs['Alpha'], hb.inputs['Alpha'])
hb.inputs['Roughness'].default_value = 0.55
if hasattr(hm, 'blend_method'): hm.blend_method = 'BLEND'
if hasattr(hm, 'surface_render_method'): hm.surface_render_method = 'BLENDED'
if hasattr(hm, 'show_transparent_back'): hm.show_transparent_back = True
bpy.ops.mesh.primitive_plane_add(size=1.0, location=(0, 0.34, 0.56))
card = bpy.context.active_object; card.name = 'hair_front_card'
card.rotation_euler = (math.radians(90), 0, 0)
card.scale = (1.02, 1.18, 1.0)
card.data.materials.append(hm)

# ── studio ───────────────────────────────────────────────────────────────
def area(name, loc, energy, size, color):
    d = bpy.data.lights.new(name, 'AREA'); d.energy = energy; d.size = size; d.color = color
    o = bpy.data.objects.new(name, d); bpy.context.scene.collection.objects.link(o)
    o.location = loc
    o.rotation_euler = (Vector((0, 0, 0.42)) - o.location).to_track_quat('-Z', 'Y').to_euler()
area('key', (-1.5, -2.5, 2.0), 320, 2.2, (1.0, 0.93, 0.86))
area('fill', (1.9, -1.4, 1.0), 95, 2.0, (0.86, 0.90, 1.0))
area('rim', (0.6, 2.2, 2.1), 260, 1.3, (0.62, 0.78, 1.0))

world = bpy.data.worlds.new('W'); world.use_nodes = True
world.node_tree.nodes['Background'].inputs[0].default_value = (0.55, 0.62, 0.64, 1)
world.node_tree.nodes['Background'].inputs[1].default_value = 0.6
bpy.context.scene.world = world
bpy.ops.mesh.primitive_plane_add(size=12, location=(0, 2.5, 0.3), rotation=(math.radians(90), 0, 0))
bg = bpy.context.active_object; bg.name = 'backdrop'; bg.data.materials.append(mat('backdrop', (0.55, 0.62, 0.64), 0.9))

cam_d = bpy.data.cameras.new('cam'); cam = bpy.data.objects.new('cam', cam_d)
bpy.context.scene.collection.objects.link(cam); bpy.context.scene.camera = cam
cam_d.lens = 85
TARGET = Vector((0, 0.05, 0.44))

def look(loc):
    cam.location = Vector(loc)
    cam.rotation_euler = (TARGET - cam.location).to_track_quat('-Z', 'Y').to_euler()

sc = bpy.context.scene
for eng in ('BLENDER_EEVEE_NEXT', 'BLENDER_EEVEE', 'CYCLES'):
    try:
        sc.render.engine = eng; break
    except Exception:
        pass
sc.render.resolution_x = 800; sc.render.resolution_y = 1100
try:
    sc.view_settings.view_transform = 'AgX'
    sc.view_settings.look = 'AgX - Medium High Contrast'
except Exception:
    pass

for tag, loc in [('front', (0, -4.2, 0.52)), ('three', (-2.9, -3.1, 0.62)), ('side', (-4.2, 0.0, 0.52))]:
    look(loc)
    sc.render.filepath = os.path.join(ROOT, 'lp_' + tag + '.png')
    bpy.ops.render.render(write_still=True)
    print('wrote', sc.render.filepath)

bpy.ops.wm.save_as_mainfile(filepath=os.path.join(ROOT, 'bust_lowpoly.blend'))
try:
    bpy.ops.wm.obj_export(filepath=os.path.join(ROOT, 'bust_lowpoly.obj'), export_materials=True, forward_axis='NEGATIVE_Y', up_axis='Z')
except Exception as e:
    print('obj', e)
print('done')
