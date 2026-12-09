"""Bust v4: boolean-union the 3DDFA face shell with a skull/neck/ears.

The face keeps its 3DMM geometry and photo UVs; the skull fills the back. A
boolean union makes one head object, so there is no floating mask or collar.
The solidify runs *inward* so the textured front stays in front; the new rim is
skin. Hair is the photo hair card + a dark back cap.

    blender -b -P tools/portrait/build_bust_boolean.py -- <dir>
"""
import bpy, bmesh, math, os, sys
from mathutils import Vector

ROOT = sys.argv[-1] if sys.argv[-1].startswith('/') else '/tmp/portrait'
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
shirt = mat('shirt', (0.88, 0.88, 0.85), 0.78)
metal = mat('metal', (0.78, 0.78, 0.80), 0.24, 1.0)
hair = mat('hair', (0.012, 0.010, 0.009), 0.62)

# ── face ─────────────────────────────────────────────────────────────────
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
    p.use_smooth = True; p.material_index = 0

# mouth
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
bm.to_mesh(me); bm.free()

# solidify inward: the outer textured face stays visible; the rim is skin
bpy.context.view_layer.objects.active = face
sol = face.modifiers.new('shell', 'SOLIDIFY')
sol.thickness = 0.012; sol.offset = 1.0
sol.material_offset = 1; sol.material_offset_rim = 1
sol.use_even_offset = True
bpy.ops.object.modifier_apply(modifier=sol.name)

# ── skull / neck / ears ──────────────────────────────────────────────────
def uv_sphere(name, loc, scale):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=64, ring_count=32, radius=1.0, location=loc)
    ob = bpy.context.active_object; ob.name = name
    ob.scale = scale; bpy.ops.object.transform_apply(scale=True)
    ob.data.materials.append(skin)
    for p in ob.data.polygons: p.use_smooth = True
    return ob

skull = uv_sphere('skull', (0, 0.60, 0.45), (0.39, 0.27, 0.51))
neck = uv_sphere('neck', (0, 0.46, -0.16), (0.145, 0.145, 0.20))
ears = []
for side in (-1, 1):
    ears.append(uv_sphere('ear', (side * 0.40, 0.44, 0.46), (0.045, 0.075, 0.115)))

# ── boolean union ────────────────────────────────────────────────────────
bpy.context.view_layer.objects.active = face
for part in [skull, neck] + ears:
    bpy.ops.object.select_all(action='DESELECT')
    face.select_set(True); part.select_set(True)
    bpy.context.view_layer.objects.active = face
    mod = face.modifiers.new('bool', 'BOOLEAN')
    mod.operation = 'UNION'; mod.solver = 'EXACT'; mod.object = part
    bpy.ops.object.modifier_apply(modifier=mod.name)
    bpy.data.objects.remove(part, do_unlink=True)
print('union head', len(face.data.vertices), 'verts', len(face.data.polygons), 'faces')

# ── shoulders / tank / chain / hoops ─────────────────────────────────────
bpy.ops.mesh.primitive_uv_sphere_add(segments=48, ring_count=24, radius=1.0, location=(0, 0.48, -0.46))
torso = bpy.context.active_object; torso.name = 'tank'
torso.scale = (0.62, 0.26, 0.20); bpy.ops.object.transform_apply(scale=True)
torso.data.materials.append(shirt)
for p in torso.data.polygons: p.use_smooth = True

bpy.ops.mesh.primitive_torus_add(major_radius=0.175, minor_radius=0.0035, major_segments=64, minor_segments=8,
                                 location=(0, 0.46, -0.24), rotation=(math.radians(90), 0, 0))
chain = bpy.context.active_object; chain.name = 'chain'; chain.data.materials.append(metal)
for side in (-1, 1):
    bpy.ops.mesh.primitive_torus_add(major_radius=0.032, minor_radius=0.004, major_segments=24, minor_segments=8,
                                     location=(side * 0.425, 0.44, 0.37), rotation=(math.radians(90), 0, 0))
    h = bpy.context.active_object; h.name = 'hoop'; h.data.materials.append(metal)

# ── hair: photo card + dark back cap ─────────────────────────────────────
hm = bpy.data.materials.new('haircard'); hm.use_nodes = True
hnt = hm.node_tree; hb = hnt.nodes['Principled BSDF']
hi = hnt.nodes.new('ShaderNodeTexImage'); hi.image = bpy.data.images.load(HAIR)
hi.image.colorspace_settings.name = 'sRGB'
hi.image.alpha_mode = 'STRAIGHT'
hnt.links.new(hi.outputs['Color'], hb.inputs['Base Color'])
hnt.links.new(hi.outputs['Alpha'], hb.inputs['Alpha'])
hb.inputs['Roughness'].default_value = 0.55
if hasattr(hm, 'blend_method'):
    hm.blend_method = 'BLEND'
if hasattr(hm, 'surface_render_method'):
    hm.surface_render_method = 'BLENDED'
if hasattr(hm, 'show_transparent_back'):
    hm.show_transparent_back = True

bpy.ops.mesh.primitive_plane_add(size=1.0, location=(0, 0.36, 0.56))
card = bpy.context.active_object; card.name = 'hair_front_card'
card.rotation_euler = (math.radians(90), 0, 0)
card.scale = (1.02, 1.18, 1.0)
card.data.materials.append(hm)

bpy.ops.mesh.primitive_uv_sphere_add(segments=48, ring_count=24, radius=1.0, location=(0, 0.52, 0.48))
cap = bpy.context.active_object; cap.name = 'hair_back'
cap.scale = (0.43, 0.27, 0.52); bpy.ops.object.transform_apply(scale=True)
cap.data.materials.append(hair)
for p in cap.data.polygons: p.use_smooth = True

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
    sc.render.filepath = os.path.join(ROOT, 'bool_' + tag + '.png')
    bpy.ops.render.render(write_still=True)
    print('wrote', sc.render.filepath)

bpy.ops.wm.save_as_mainfile(filepath=os.path.join(ROOT, 'bust_bool.blend'))
print('done')
