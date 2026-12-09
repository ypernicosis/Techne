"""Bust v2: fuse the 3DDFA face shell with a skull/neck/ears by voxel remesh,
transfer the photo UVs to the fused head, then add hair and render.

    blender -b -P tools/portrait/build_bust_remesh.py -- <dir>
"""
import bpy, bmesh, math, os, random, sys
from mathutils import Vector

ROOT = sys.argv[-1] if sys.argv[-1].startswith('/') else '/tmp/portrait'
FACE = os.path.join(ROOT, 'face.obj')
TEX = os.path.join(ROOT, 'face_texture.jpg')
random.seed(11)

bpy.ops.wm.read_factory_settings(use_empty=True)

def mat(name, color, rough=0.55, metal=0.0):
    m = bpy.data.materials.new(name); m.use_nodes = True
    b = m.node_tree.nodes['Principled BSDF']
    b.inputs['Base Color'].default_value = (*color, 1)
    b.inputs['Roughness'].default_value = rough
    b.inputs['Metallic'].default_value = metal
    return m

skin = mat('skin', (0.33, 0.24, 0.18), 0.58)
hair = mat('hair', (0.012, 0.010, 0.009), 0.42)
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

# ── face source ──────────────────────────────────────────────────────────
bpy.ops.wm.obj_import(filepath=FACE, forward_axis='NEGATIVE_Y', up_axis='Z')
face = [o for o in bpy.context.selected_objects if o.type == 'MESH'][0]
face.name = 'face_src'; face.rotation_euler = (0, 0, 0)
face.data.materials.clear(); face.data.materials.append(face_mat)
for p in face.data.polygons:
    p.use_smooth = True; p.material_index = 0

# fill the mouth
bm = bmesh.new(); bm.from_mesh(face.data)
bnd = [e for e in bm.edges if len(e.link_faces) == 1]
adj = {}
for e in bnd:
    for v in e.verts:
        adj.setdefault(v, []).append(e)
seen = set(); loops = []
for e in bnd:
    if e in seen:
        continue
    st = [e]; comp = []
    while st:
        x = st.pop()
        if x in seen:
            continue
        seen.add(x); comp.append(x)
        for v in x.verts:
            for n in adj.get(v, []):
                if n not in seen:
                    st.append(n)
    loops.append(comp)
loops.sort(key=len, reverse=True)
if len(loops) > 1:
    ret = bmesh.ops.holes_fill(bm, edges=loops[1])
    for f in ret['faces']:
        f.material_index = 0
bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
bm.to_mesh(face.data); bm.free()

# thin solid so the remesh has a volume to fuse
bpy.context.view_layer.objects.active = face
sol = face.modifiers.new('solid', 'SOLIDIFY'); sol.thickness = 0.012; sol.offset = 0
bpy.ops.object.modifier_apply(modifier=sol.name)
# Keep an untouched copy for the UV transfer after the remesh.
face_src = face.copy(); face_src.data = face.data.copy(); face_src.name = 'face_uvsrc'
bpy.context.scene.collection.objects.link(face_src)
face_src.hide_render = True
face.hide_render = True
face.hide_set(True)

# ── skull, neck, ears ────────────────────────────────────────────────────
parts = [face]
bpy.ops.mesh.primitive_uv_sphere_add(segments=64, ring_count=32, radius=1.0, location=(0, 0.62, 0.45))
skull = bpy.context.active_object; skull.name = 'skull'
skull.scale = (0.42, 0.27, 0.51); bpy.ops.object.transform_apply(scale=True)
skull.data.materials.append(skin)
for p in skull.data.polygons: p.use_smooth = True
parts.append(skull)

bpy.ops.mesh.primitive_cylinder_add(vertices=48, radius=0.135, depth=0.50, location=(0, 0.48, -0.20))
neck = bpy.context.active_object; neck.name = 'neck'
neck.data.materials.append(skin)
for p in neck.data.polygons: p.use_smooth = True
parts.append(neck)

for side in (-1, 1):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=24, ring_count=16, radius=1.0, location=(side * 0.40, 0.45, 0.46))
    ear = bpy.context.active_object; ear.name = 'ear'
    ear.scale = (0.045, 0.075, 0.115); bpy.ops.object.transform_apply(scale=True)
    ear.data.materials.append(skin)
    for p in ear.data.polygons: p.use_smooth = True
    parts.append(ear)

# join the solid parts
bpy.ops.object.select_all(action='DESELECT')
for o in parts:
    o.select_set(True)
bpy.context.view_layer.objects.active = skull
bpy.ops.object.join()
head = bpy.context.active_object; head.name = 'head'

# voxel remesh: fuse the face shell with the skull/neck/ears
bpy.context.view_layer.objects.active = head
rm = head.modifiers.new('remesh', 'REMESH'); rm.mode = 'VOXEL'; rm.voxel_size = 0.0042; rm.use_smooth_shade = True
bpy.ops.object.modifier_apply(modifier=rm.name)
# a light smooth to remove voxel stair-steps
sm = head.modifiers.new('smooth', 'SMOOTH'); sm.factor = 0.5; sm.iterations = 4
bpy.ops.object.modifier_apply(modifier=sm.name)
print('head', len(head.data.vertices), 'verts', len(head.data.polygons), 'faces')

# ── transfer the face UVs to the fused head ──────────────────────────────
bpy.ops.object.select_all(action='DESELECT')
head.select_set(True)
face.select_set(True)
face_src.hide_set(False)
bpy.context.view_layer.objects.active = face_src
try:
    bpy.ops.object.data_transfer(data_type='UV', loop_mapping='NEAREST_POLYNOR', use_object_transform=True)
    print('UV transfer ok')
except Exception as e:
    print('UV transfer failed', e)
face_src.hide_set(True)

# materials: face texture in the front region, skin elsewhere
head.data.materials.clear(); head.data.materials.append(face_mat); head.data.materials.append(skin)
for p in head.data.polygons:
    c = p.center
    if c.y < 0.44 and -0.03 < c.z < 0.86 and abs(c.x) < 0.37:
        p.material_index = 0
    else:
        p.material_index = 1
    p.use_smooth = True

# ── hair cap + locks (same as the kitbash, placed on the fused head) ─────
CX, CY, CZ = 0.0, 0.58, 0.48
RX, RY, RZ = 0.455, 0.295, 0.545

bpy.ops.mesh.primitive_uv_sphere_add(segments=64, ring_count=32, radius=1.0, location=(CX, CY, CZ))
cap = bpy.context.active_object; cap.name = 'hair_cap'
cap.scale = (RX, RY, RZ); bpy.ops.object.transform_apply(scale=True)
cap.data.materials.append(hair)
for p in cap.data.polygons: p.use_smooth = True
bm = bmesh.new(); bm.from_mesh(cap.data)
kill = []
for f in bm.faces:
    c = f.calc_center_median()
    if c.y < 0.42 and c.z < 0.84 and abs(c.x) < 0.36:
        kill.append(f)
    elif c.z < 0.26:
        kill.append(f)
bmesh.ops.delete(bm, geom=kill, context='FACES')
bm.to_mesh(cap.data); bm.free()
bpy.context.view_layer.objects.active = cap
sol = cap.modifiers.new('thick', 'SOLIDIFY'); sol.thickness = 0.018; sol.offset = 0
bpy.ops.object.modifier_apply(modifier=sol.name)

def scalp(theta, phi):
    sp = math.sin(phi)
    return Vector((RX * sp * math.sin(theta), CY - RY * sp * math.cos(theta), CZ + RZ * math.cos(phi)))

def add_lock(root, direction, length, width, phase, segs=8):
    p = root.copy(); d = direction.normalized(); pts = []; widths = []
    for j in range(segs + 1):
        u = j / segs
        pts.append(p.copy())
        widths.append(width * (1.0 - u) ** 0.8 + 0.008)
        curl = Vector((math.sin(u * 8.0 + phase) * 0.026,
                       math.cos(u * 6.0 + phase * 1.7) * 0.016, -0.02))
        d = (d * 0.72 + Vector((0, 0, -1)) * 0.22 + curl).normalized()
        p = p + d * (length / segs)
    me2 = bpy.data.meshes.new('lock'); bm2 = bmesh.new(); vv = []
    for j, pt in enumerate(pts):
        radial = Vector((pt.x, pt.y - CY, 0.0))
        side = d.cross(Vector((0, 0, 1))).normalized()
        if side.length < 0.1: side = Vector((1, 0, 0))
        if radial.length > 1e-4: side = (side + radial.normalized() * 0.15).normalized()
        w = widths[j]
        vv.append((bm2.verts.new(pt + side * w), bm2.verts.new(pt - side * w)))
    for j in range(len(vv) - 1):
        a0, a1 = vv[j]; b0, b1 = vv[j + 1]
        bm2.faces.new((a0, b0, b1, a1))
    bm2.to_mesh(me2); bm2.free()
    ob = bpy.data.objects.new('lock', me2); bpy.context.scene.collection.objects.link(ob)
    ob.data.materials.append(hair)
    for f in ob.data.polygons: f.use_smooth = True

for i in range(120):
    theta = random.uniform(0, math.tau); phi = random.uniform(0.18, 1.22)
    root = scalp(theta, phi)
    if root.y < 0.36 and root.z < 0.80:
        continue
    normal = Vector((root.x / RX**2, (root.y - CY) / RY**2, (root.z - CZ) / RZ**2)).normalized()
    tangent = Vector((RX * math.cos(phi) * math.sin(theta), -RY * math.cos(phi) * math.cos(theta), -RZ * math.sin(phi))).normalized()
    d = (tangent * 0.85 + Vector((0, 0, -0.55))).normalized()
    add_lock(root + normal * 0.006, d, random.uniform(0.18, 0.32), random.uniform(0.08, 0.12), random.uniform(0, math.tau))

for i in range(24):
    theta = random.uniform(-0.5, 0.5)
    root = scalp(theta, random.uniform(1.0, 1.16))
    normal = Vector((root.x / RX**2, (root.y - CY) / RY**2, (root.z - CZ) / RZ**2)).normalized()
    d = (Vector((0, 0, -1)) * 0.8 + normal * 0.15 + Vector((0, -0.15, 0))).normalized()
    add_lock(root + normal * 0.006, d, random.uniform(0.10, 0.17), random.uniform(0.07, 0.10), random.uniform(0, math.tau))

locks = [o for o in bpy.context.scene.objects if o.name.startswith('lock')]
if locks:
    bpy.ops.object.select_all(action='DESELECT')
    for o in locks: o.select_set(True)
    bpy.context.view_layer.objects.active = locks[0]
    bpy.ops.object.join()
    joined = bpy.context.active_object; joined.name = 'hair_locks'
    sol = joined.modifiers.new('thick', 'SOLIDIFY'); sol.thickness = 0.002; sol.offset = 0
    bpy.ops.object.modifier_apply(modifier=sol.name)

# ── shoulders / tank top / chain ─────────────────────────────────────────
bpy.ops.mesh.primitive_uv_sphere_add(segments=48, ring_count=24, radius=1.0, location=(0, 0.44, -0.62))
torso = bpy.context.active_object; torso.name = 'tank'
torso.scale = (0.62, 0.26, 0.20); bpy.ops.object.transform_apply(scale=True)
torso.data.materials.append(shirt)
for p in torso.data.polygons: p.use_smooth = True

bpy.ops.mesh.primitive_torus_add(major_radius=0.175, minor_radius=0.0035, major_segments=64, minor_segments=8,
                                 location=(0, 0.50, -0.30), rotation=(math.radians(90), 0, 0))
chain = bpy.context.active_object; chain.name = 'chain'; chain.data.materials.append(metal)

# hoops
for side in (-1, 1):
    bpy.ops.mesh.primitive_torus_add(major_radius=0.032, minor_radius=0.004, major_segments=24, minor_segments=8,
                                     location=(side * 0.435, 0.45, 0.37), rotation=(math.radians(90), 0, 0))
    h = bpy.context.active_object; h.name = 'hoop'; h.data.materials.append(metal)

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
    sc.render.filepath = os.path.join(ROOT, 'rm_' + tag + '.png')
    bpy.ops.render.render(write_still=True)
    print('wrote', sc.render.filepath)

bpy.ops.wm.save_as_mainfile(filepath=os.path.join(ROOT, 'bust_remesh.blend'))
print('done')
