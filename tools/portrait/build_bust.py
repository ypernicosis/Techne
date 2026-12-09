"""Build a bust from the 3DDFA face shell + skull + hair + neck/shoulders.

    blender -b -P tools/portrait/build_bust.py -- <dir>

`<dir>` must contain `face.obj` (3DDFA, XZ face shell, front at -Y) and
`face_texture.jpg`. The script writes `bust.obj`, `bust.glb`, `bust.blend` and
renders `bust_front.png`, `bust_three.png`, `bust_side.png`, `bust_turn.png`.
"""
import bpy, bmesh, math, os, random, sys
from mathutils import Vector

ROOT = sys.argv[-1] if sys.argv[-1].startswith('/') else '/tmp/portrait'
FACE = os.path.join(ROOT, 'face.obj')
TEX = os.path.join(ROOT, 'face_texture.jpg')
random.seed(7)

bpy.ops.wm.read_factory_settings(use_empty=True)

# ── materials ────────────────────────────────────────────────────────────
def mat(name, color, rough=0.55, metal=0.0):
    m = bpy.data.materials.new(name); m.use_nodes = True
    b = m.node_tree.nodes['Principled BSDF']
    b.inputs['Base Color'].default_value = (*color, 1)
    b.inputs['Roughness'].default_value = rough
    b.inputs['Metallic'].default_value = metal
    return m

skin = mat('skin', (0.33, 0.24, 0.18), 0.58)
hair = mat('hair', (0.015, 0.011, 0.008), 0.68)
shirt = mat('shirt', (0.88, 0.88, 0.85), 0.78)
metal = mat('metal', (0.78, 0.78, 0.80), 0.24, 1.0)

# ── face shell + texture ─────────────────────────────────────────────────
bpy.ops.wm.obj_import(filepath=FACE, forward_axis='NEGATIVE_Y', up_axis='Z')
face = [o for o in bpy.context.selected_objects if o.type == 'MESH'][0]
face.rotation_euler = (0, 0, 0)
me = face.data
fm = bpy.data.materials.new('face'); fm.use_nodes = True
nt = fm.node_tree; bsdf = nt.nodes['Principled BSDF']
tex = nt.nodes.new('ShaderNodeTexImage'); tex.image = bpy.data.images.load(TEX)
tex.image.colorspace_settings.name = 'sRGB'
mix = nt.nodes.new('ShaderNodeMixRGB'); mix.blend_type = 'MULTIPLY'
mix.inputs['Fac'].default_value = 0.18
mix.inputs['Color2'].default_value = (1.0, 0.94, 0.88, 1)
nt.links.new(tex.outputs['Color'], mix.inputs['Color1'])
nt.links.new(mix.outputs['Color'], bsdf.inputs['Base Color'])
bsdf.inputs['Roughness'].default_value = 0.52
me.materials.clear(); me.materials.append(fm); me.materials.append(skin)
for p in me.polygons:
    p.use_smooth = True
    p.material_index = 0

# Fit the face's planar UV mapping (x,z -> u,v) so the loft can continue the
# photo texture past the mask boundary instead of switching to flat skin.
import numpy as np
uvl = me.uv_layers.active.data
samples = {}
for poly in me.polygons:
    for li, vi in zip(poly.loop_indices, poly.vertices):
        if vi not in samples:
            co = me.vertices[vi].co
            samples[vi] = (co.x, co.z, uvl[li].uv[0], uvl[li].uv[1])
A = np.array([[x, z, 1.0] for (x, z, u, v) in samples.values()])
Bu = np.array([u for (x, z, u, v) in samples.values()])
Bv = np.array([v for (x, z, u, v) in samples.values()])
cu, _, _, _ = np.linalg.lstsq(A, Bu, rcond=None)
cv, _, _, _ = np.linalg.lstsq(A, Bv, rcond=None)

# Close the mouth hole (the 3DMM leaves it open).
bm = bmesh.new(); bm.from_mesh(me)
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

# ── loft the outer face boundary back into a skull ──────────────────────
# Rings go back and slightly inward, so the new surface is hidden behind the
# face silhouette; a bridge to an outward skull reads as a collar, this reads
# as a head.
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
if loops:
    outer = loops[0]
    start_e = outer[0]
    v_start = start_e.verts[0]
    loop = [v_start]
    prev_e = start_e
    cur = start_e.other_vert(v_start)
    guard = 0
    while cur is not v_start and guard < 10000:
        loop.append(cur)
        nxt = None
        for e in adj.get(cur, []):
            if e is not prev_e:
                nxt = e
                break
        if nxt is None:
            break
        prev_e = nxt
        cur = nxt.other_vert(cur)
        guard += 1
    rings = [loop]
    for k in range(1, 6):
        t = k / 6.0
        ring = []
        for v in loop:
            x = v.co.x * (1.0 - 0.10 * t)
            z = 0.45 + (v.co.z - 0.45) * (1.0 - 0.05 * t)
            y = v.co.y + (0.74 - v.co.y) * t
            ring.append(bm.verts.new((x, y, z)))
        rings.append(ring)
    new_faces = []
    for k in range(len(rings) - 1):
        for i in range(len(loop)):
            j = (i + 1) % len(loop)
            f = bm.faces.new((rings[k][i], rings[k][j], rings[k + 1][j], rings[k + 1][i]))
            f.material_index = 1
            new_faces.append(f)
    center = bm.verts.new((0.0, 0.76, 0.45))
    last = rings[-1]
    for i in range(len(loop)):
        j = (i + 1) % len(loop)
        f = bm.faces.new((last[i], last[j], center))
        f.material_index = 1
        new_faces.append(f)
    bmesh.ops.recalc_face_normals(bm, faces=new_faces)
    print('loft', len(new_faces), 'faces')

bm.to_mesh(me); bm.free()

# ── neck ─────────────────────────────────────────────────────────────────
bpy.ops.mesh.primitive_cylinder_add(vertices=48, radius=0.145, depth=0.55, location=(0, 0.50, -0.22))
neck = bpy.context.active_object; neck.name = 'neck'
neck.data.materials.append(skin)
for p in neck.data.polygons:
    p.use_smooth = True

# ── shoulders / tank top ─────────────────────────────────────────────────
bpy.ops.mesh.primitive_uv_sphere_add(segments=48, ring_count=24, radius=1.0, location=(0, 0.46, -0.46))
torso = bpy.context.active_object; torso.name = 'tank'
torso.scale = (0.60, 0.26, 0.20)
bpy.ops.object.transform_apply(scale=True)
torso.data.materials.append(shirt)
for p in torso.data.polygons:
    p.use_smooth = True

# V-neck: a small skin wedge in front of the top of the torso.
# ── ears + hoops ─────────────────────────────────────────────────────────
for side in (-1, 1):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=24, ring_count=16, radius=1.0, location=(side * 0.395, 0.48, 0.46))
    ear = bpy.context.active_object; ear.name = 'ear'
    ear.scale = (0.045, 0.075, 0.115)
    bpy.ops.object.transform_apply(scale=True)
    ear.data.materials.append(skin)
    for p in ear.data.polygons:
        p.use_smooth = True
    bpy.ops.mesh.primitive_torus_add(major_radius=0.032, minor_radius=0.004, major_segments=24, minor_segments=8,
                                     location=(side * 0.415, 0.49, 0.37), rotation=(math.radians(90), 0, 0))
    hoop = bpy.context.active_object; hoop.name = 'hoop'
    hoop.data.materials.append(metal)

# ── chain ────────────────────────────────────────────────────────────────
bpy.ops.mesh.primitive_torus_add(major_radius=0.175, minor_radius=0.0035, major_segments=64, minor_segments=8,
                                 location=(0, 0.50, -0.24), rotation=(math.radians(90), 0, 0))
chain = bpy.context.active_object; chain.name = 'chain'
chain.data.materials.append(metal)

# ── hair cap ─────────────────────────────────────────────────────────────
bpy.ops.mesh.primitive_uv_sphere_add(segments=64, ring_count=32, radius=1.0, location=(0, 0.46, 0.48))
cap = bpy.context.active_object; cap.name = 'hair_cap'
cap.scale = (0.47, 0.30, 0.55)
bpy.ops.object.transform_apply(scale=True)
cap.data.materials.append(hair)
for p in cap.data.polygons:
    p.use_smooth = True
bm = bmesh.new(); bm.from_mesh(cap.data)
kill = []
for f in bm.faces:
    c = f.calc_center_median()
    # face opening: front and below the forehead
    if c.y < 0.38 and c.z < 0.82 and abs(c.x) < 0.36:
        kill.append(f)
    # neck opening
    elif c.z < 0.25:
        kill.append(f)
bmesh.ops.delete(bm, geom=kill, context='FACES')
bm.to_mesh(cap.data); bm.free()
bpy.context.view_layer.objects.active = cap
cap.select_set(True)
sol = cap.modifiers.new('thickness', 'SOLIDIFY'); sol.thickness = 0.018; sol.offset = 0
bpy.ops.object.modifier_apply(modifier=sol.name)

# ── photo hair card + dark back cap ─────────────────────────────────────
hm = bpy.data.materials.new('haircard'); hm.use_nodes = True
hnt = hm.node_tree; hb = hnt.nodes['Principled BSDF']
hi = hnt.nodes.new('ShaderNodeTexImage'); hi.image = bpy.data.images.load(os.path.join(ROOT, 'hair_front.png'))
hi.image.colorspace_settings.name = 'sRGB'; hi.image.alpha_mode = 'STRAIGHT'
hnt.links.new(hi.outputs['Color'], hb.inputs['Base Color'])
hnt.links.new(hi.outputs['Alpha'], hb.inputs['Alpha'])
hb.inputs['Roughness'].default_value = 0.55
if hasattr(hm, 'blend_method'): hm.blend_method = 'BLEND'
if hasattr(hm, 'surface_render_method'): hm.surface_render_method = 'BLENDED'
if hasattr(hm, 'show_transparent_back'): hm.show_transparent_back = True

bpy.ops.mesh.primitive_plane_add(size=1.0, location=(0, 0.36, 0.56))
card = bpy.context.active_object; card.name = 'hair_front_card'
card.rotation_euler = (math.radians(90), 0, 0)
card.scale = (1.02, 1.18, 1.0)
card.data.materials.append(hm)

# ── join the body pieces (keep the face separate for its texture) ────────
for ob in bpy.context.scene.objects:
    if ob.type == 'MESH' and ob.name not in ('face',):
        ob.select_set(False)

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

# backdrop plane
bpy.ops.mesh.primitive_plane_add(size=12, location=(0, 2.5, 0.3), rotation=(math.radians(90), 0, 0))
bg = bpy.context.active_object; bg.name = 'backdrop'
bg.data.materials.append(mat('backdrop', (0.55, 0.62, 0.64), 0.9))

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
sc.render.resolution_x = 800
sc.render.resolution_y = 1100
sc.render.film_transparent = False
try:
    sc.view_settings.view_transform = 'AgX'
    sc.view_settings.look = 'AgX - Medium High Contrast'
except Exception:
    pass

views = [('front', (0, -4.2, 0.52)), ('three', (-2.9, -3.1, 0.62)), ('side', (-4.2, 0.0, 0.52))]
for tag, loc in views:
    look(loc)
    sc.render.filepath = os.path.join(ROOT, 'bust_' + tag + '.png')
    bpy.ops.render.render(write_still=True)
    print('wrote', sc.render.filepath)

# turntable contact sheet
import mathutils
for i, ang in enumerate([-60, -30, 0, 30, 60]):
    a = math.radians(ang)
    look((math.sin(a) * 4.2, -math.cos(a) * 4.2, 0.52))
    sc.render.filepath = os.path.join(ROOT, 'turn_%d.png' % i)
    bpy.ops.render.render(write_still=True)

bpy.ops.wm.save_as_mainfile(filepath=os.path.join(ROOT, 'bust.blend'))
try:
    bpy.ops.export_scene.gltf(filepath=os.path.join(ROOT, 'bust.glb'), export_format='GLB')
except Exception as e:
    print('glb', e)
try:
    bpy.ops.wm.obj_export(filepath=os.path.join(ROOT, 'bust.obj'), export_materials=True, forward_axis='NEGATIVE_Y', up_axis='Z')
except Exception as e:
    print('obj', e)
print('done')
