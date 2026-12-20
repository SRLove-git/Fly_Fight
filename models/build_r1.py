"""Rebuild the editable R-series approximation in a clean Blender process.

Run from repository root with blender -b --factory-startup -P models/build_r1.py.
Dimensions in this file are millimetres. Exported geometry is in metres.
"""
import math
from math import cos, sin, pi, radians
from pathlib import Path
import bpy
import bmesh
from mathutils import Matrix, Vector

OUT = Path(__file__).resolve().parent
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.unit_settings.system = 'METRIC'
scene.unit_settings.length_unit = 'MILLIMETERS'
scene.render.resolution_x = 640
scene.render.resolution_y = 480
scene.render.resolution_percentage = 100
bpy.context.preferences.filepaths.save_version = 0

AXLE_MM = 220
TRACK_MM = 178
AXLE_OFFSET = 41.5   # the tail projects further than the nose
WHEEL_RADIUS = 36
KIT_HEIGHT = 150
CAMERA_PITCH = 12
MATERIALS = []


def paint(name, rgb, metal=0, rough=.52):
    m = bpy.data.materials.new(name)
    rgb = [int(rgb[k:k+2], 16) / 255 for k in (0, 2, 4)]
    rgba = (*[(v / 12.92 if v <= .04045 else ((v + .055)/1.055)**2.4) for v in rgb], 1)
    m.diffuse_color = rgba
    m.use_nodes = True
    mat = m.node_tree.nodes.get("Principled BSDF")
    mat.inputs["Base Color"].default_value = rgba
    mat.inputs["Metallic"].default_value = metal
    mat.inputs["Roughness"].default_value = rough
    MATERIALS.append(m)
    return len(MATERIALS) - 1


RUBBER = paint("Tyre rubber", "1d2024", 0, .88)
KNOB = paint("Tread blocks", "30333a", 0, .81)
ABS = paint("Black ABS", "252932", .05, .52)
BLACK = paint("Graphite composite", "171b21", .18, .44)
DECK = paint("Brushed alloy deck", "9badb4", .68, .43)
RIM = paint("Anodized red", "d32236", .47, .32)
STRIPE = paint("Scarlet", "ff353f", .18, .36)
GUN = paint("Dark chrome", "4b515c", .67, .31)
ALLOY = paint("Polished steel", "bcc6cf", .82, .28)
BRASS = paint("Brass", "f2b447", .57, .34)
PVC = paint("Amber insulation", "f77516")
PCB = paint("TC carrier PCB", "127c75", .24, .4)
SILK = paint("Silkscreen", "e5edeb", .08, .6)
LENS = paint("Coated lens", "2468a1", .75, .13)
MID = paint("Black webbing", "363c42", 0, .9)
WHITE = paint("Ceramic antenna", "e7d7b4", .13, .48)
TEAL = paint("Aqua", "44e5c1", .2, .3)
Z = Vector((0,0,1))
X = Vector((1,0,0))
Y = Vector((0,1,0))
ident = Matrix.Identity(3)


def rot(a, axis):
    return Matrix.Rotation(a, 3, axis)


def world(v):
    return (Vector(v) + Vector((AXLE_OFFSET, 0, 0))) * .001


class Part:
    def __init__(self, name, center=(0,0,0)):
        self.name = name
        self.center = Vector(center)
        self.vertices, self.faces, self.shaders = [], [], []

    def poly(self, pts, faces, mat):
        i = len(self.vertices)
        self.vertices.extend((Vector(p)-self.center)*.001 for p in pts)
        for face in faces:
            self.faces.append(tuple(i+k for k in face))
            self.shaders.append(mat)

    def solid(self, lower, upper, mat):
        n = len(lower)
        faces = [list(reversed(range(n))), list(range(n,2*n))]
        faces += [(i,(i+1)%n,(i+1)%n+n,i+n) for i in range(n)]
        self.poly(lower+upper, faces, mat)

    def box(self, c, size, mat, r=ident):
        a,b,h = (v*.5 for v in size)
        corn = [(-a,-b),(a,-b),(a,b),(-a,b)]
        def face(z):
            return [Vector(c) + r @ Vector((x,y,z)) for x,y in corn]
        self.solid(face(-h), face(h), mat)

    def slab(self, pts, bottom, top, mat):
        self.solid([(x,y,bottom) for x,y in pts],[(x,y,top) for x,y in pts],mat)

    def shaft(self, a, b, radius, mat, steps=16, end=None):
        a,b = Vector(a),Vector(b)
        d = (b-a).normalized()
        u = d.orthogonal().normalized()
        v = d.cross(u)
        ring = [u*cos(i*2*pi/steps)+v*sin(i*2*pi/steps) for i in range(steps)]
        self.solid([a+r*radius for r in ring],[b+r*(radius if end is None else end) for r in ring],mat)

    def tube(self, pts, radius, mat, steps=6):
        for a, b in zip(pts,pts[1:]):
            self.shaft(a,b,radius,mat,steps)

    def build(self, bevel=0):
        data = bpy.data.meshes.new(self.name)
        data.from_pydata(self.vertices, [], self.faces)
        indices = sorted(set(self.shaders))
        for k in indices:
            data.materials.append(MATERIALS[k])
        for f,m in zip(data.polygons, self.shaders):
            f.material_index = indices.index(m)
        bm = bmesh.new()
        bm.from_mesh(data)
        bmesh.ops.recalc_face_normals(bm, faces=list(bm.faces))
        if bevel:
            bmesh.ops.bevel(bm, geom=list(bm.edges), offset=bevel*.001, segments=2,
                            affect='EDGES', clamp_overlap=True)
        bm.to_mesh(data)
        bm.free()
        obj = bpy.data.objects.new(self.name, data)
        scene.collection.objects.link(obj)
        obj.location = world(self.center)
        return obj


def wheel(front, side):
    cx = AXLE_MM * (.5 if front else -.5)
    cy = TRACK_MM * side * .5
    c = Vector((cx, cy, WHEEL_RADIUS))
    p = Part("FF_Wheel_"+("F" if front else "R")+("L" if side == 1 else "R"), c)
    w = 12.5 if front else 15
    out = Y*side

    def spindle(a,b,r,m,end=None,n=40):
        p.shaft(c+a*out,c+b*out,r,m,n,end)

    spindle(-w+2,w-2,34.6,RUBBER)
    for sg in (-1,1):
        spindle((w-2)*sg,w*sg,34.6,RUBBER,31.2)
        spindle(w*sg,(w+.2)*sg,27.6,KNOB)
        spindle((w+.2)*sg,(w+.45)*sg,25.0,RIM)
        spindle((w+.45)*sg,(w+.65)*sg,22.6,BLACK)
    spindle(w+.64,w+.84,18.8,GUN)
    spindle(w+.84,w+1.0,17.7,ABS)
    for i in range(8):
        t = i*pi/4
        p.box(c+out*(w+.9)+rot(t,'Y')@(X*13),(21,2.0,4.8),RIM,rot(t,'Y'))
    spindle(w+1.55,w+2.6,9.6,RIM)
    spindle(w+2.6,w+3.2,6.6,BLACK)
    spindle(w+3.2,w+4.1,5.35,ALLOY,n=6)
    spindle(w+4.1,w+4.5,2.3,BLACK,n=10)
    for i in range(28):
        for j in (-1,0,1):
            a = 2*pi*(i+.42*(j==0))/28
            around = rot(a,'Y')
            u = around @ Vector((0,j*w*.57,35.1))
            p.box(c+u,(3.8,w*.66,1.68),KNOB,around@rot(.4*j,'Z'))
    p.build()


def corner(front, side):
    x = AXLE_MM * (.5 if front else -.5)
    sy = side
    d = 1 if front else -1
    p = Part(("Front" if front else "Rear")+" linkage "+("L" if sy==1 else "R"))
    for a in (-1,1):
        # Independent wishbones and the silver steering rod.
        p.shaft((x+a*18,19*sy,24),(x+a*7,75*sy,30),4,BLACK,8)
        p.shaft((x+a*12,21*sy,51),(x+a*4,73*sy,46),2.6,GUN,8)
    p.shaft((x,22*sy,36),(x,91*sy,36),2.75,ALLOY)
    p.shaft((x-16,17*sy,31),(x-10,67*sy,35),2,ALLOY)
    p.box((x,69*sy,36),(13,8,16),ABS)
    p.box((x,20*sy,41),(26,9,20),BLACK)
    a = Vector((x+5*d,62*sy,28))
    b = Vector((x+5*d,23*sy,85))
    diff = b-a
    e = diff.normalized()
    p.shaft(a,b,2.3,ALLOY)
    p.shaft(a+.19*diff,b,5.25,ABS)
    for t in (.16,.70,.76,.91):
        p.shaft(a+t*diff,a+(t+.045)*diff,7,RIM)
    p.shaft(b-X*5,b+X*5,4.1,ALLOY,10)
    # Continuous helical springs around the struts.
    spring = []
    for j in range(89):
        t = j/88
        theta = 2*pi*7*t
        spring.append(a+(.19+.51*t)*diff+(X*cos(theta)+e.cross(X)*sin(theta))*6.5)
    p.tube(spring,1.2,ALLOY)
    p.build()
    wheel(front,side)


ch = Part("Chassis | lower tray")
plan = [(-120,-21),(-86,-49),(-68,-54),(68,-54),(94,-39),(120,-17)]
plan += [(x,-y) for x,y in reversed(plan)]
ch.slab(plan,18,21,DECK)
for s in (-1,1):
    ch.box((-4,s*50,25),(148,6,10),ABS)
    for k in (-1,1):
        ch.box((k*80,s*44,26),(30,7,10),ABS,rot(-k*s*.48,'Z'))
    ch.box((1,s*47,29),(138,1.9,1.8),GUN)
    ch.box((-1, s*2.3,24.6),(190,4,4),BLACK)
ch.box((130,0,28),(27,51,8),BLACK,rot(-.17,'Y'))
ch.box((142,0,31),(8,56,12),ABS)
ch.build(.9)

br = Part("Gearboxes and spine")
br.box((-1,0,50),(198,18,5),ABS)
br.box((1,0,53),(169,15,2),BLACK)
br.box((57,0,54.2),(27,1.5,1),RIM)
for side in (-1,1):
    for d in (-1,1):
        x = AXLE_MM * .5*d
        br.box((x,0,45),(27,38,23),BLACK)
        br.box((x,0,59),(23,32,5),ABS)
        br.box((x+5*d,0,77),(3,52,15),GUN)
        br.box((x+5*d,side*16,68),(4,7,25),GUN,rot(-side*.32,'X'))
        br.shaft((x-2,side*11,58),(x-2,side*11,64),2.3,ALLOY,8)
        br.shaft((x-5,side*10,84),(x+9,side*10,84),2.1,BLACK,8)
        br.box((x-d*13,side*16,43),(9,12,32),ABS)
        br.box((d*86,side*8,51.3),(18,5,4),ABS,rot(.55*d*side,'Z'))
        corner(d==1,side)
br.build(.7)

# Rear aerofoil and twin mounting struts.
tail = Part("Spoiler and mounting bracket")
for s in (-1,1):
    for x in (-103,-120):
        tail.shaft((x,13*s,69),(-167,13*s,99),3.2,BLACK,8)
    tail.box((-165,13*s,94),(46,4,5),GUN)
    tail.box((-185,73*s,107),(83,2.2,28),ABS,rot(.045,'Y'))
    tail.box((-202,36*s,107),(46,1.9,16),ABS,rot(.12,'Y'))
tail.box((-183,0,99),(64,146,3),ABS,rot(.094,'Y'))
tail.box((-219,0,107),(18,146,3),ABS,rot(.58,'Y'))
tail.box((-227.8,0,115),(2.4,146,7),BLACK)
for s in (-1,1):
    for y in (9,25):
        tail.box((-202,s*y,103),(12,2.4,.9),GUN,rot(.094,'Y'))
    for x in (-166,-182):
        tail.shaft((x,s*13,100),(x,s*13,102),2.1,ALLOY,8)
tail.build(.45)

drive = Part("Steering servo | motor | battery")
drive.box((-14,27,32),(111,30,22),ABS)
for x in (-48,23):
    drive.box((x,27,34),(13,32,25),MID)
drive.box((50,-27,35),(38,24,27),BLACK)
drive.box((50,-27,49),(41,25,2),ABS)
drive.shaft((61,-28,49),(61,-28,55),6.5,GUN)
drive.box((64,-19,56),(6,25,3),RIM,rot(-.3,'Z'))
drive.shaft((-85,-27,40),(-34,-27,40),17,ALLOY,36)
for x in (-86,-37):
    drive.shaft((x,-27,40),(x+4,-27,40),18,RIM,32)
for i in range(9):
    x = -80+i*4.8
    drive.shaft((x,-27,40),(x+1.6,-27,40),18.3,GUN,32)
for i,mat in enumerate([BRASS,PVC,STRIPE]):
    drive.tube([(64,-18-2*i,47),(21,-22-2*i,41),(-22,-31-2*i,35),(-33,-32-2*i,41)],.91,mat)
for x in (-65,0,64):
    for s in (-1,1):
        drive.shaft((x,s*47,26),(x,s*47,31),1.75,ALLOY,8)
drive.build()

# Removable, illustrative electronics. No assumption about a specific team's PCB.
kit = Part("FF_Kit_Controller")
for x in (-57,45):
    for s in (-1,1):
        kit.shaft((x,s*37,21),(x,s*37,69),2.3,BRASS,6)
        kit.shaft((x,s*37,68),(x,s*37,71),2.4,ALLOY,10)
kit.box((-6,0,68),(115,83,1.7),PCB)
kit.box((2,0,73),(47,53,2),GUN)
kit.box((1,0,74.5),(45,51,1.5),BLACK)
kit.box((0,0,76.5),(21,21,2.5),ABS,rot(pi/4,'Z'))
kit.box((-39,9,74),(27,27,9),WHITE)
kit.box((-39,9,78.6),(22,22,1),BRASS)
kit.box((-39,9,79.2),(3,3,.6),GUN)
for j in (-1,1):
    kit.box((0,j*22,76),(42,3,3),ABS)
    kit.box((-8,j*31,69),(72,1.2,.5),SILK)
    for i in range(15):
        kit.box((-19+i*2.7,j*22,77.4),(1.2,1.4,2.6),BRASS)
        kit.box((-19+i*2.7,j*16,75.8),(1.6,2,.85),ALLOY)
    for i in range(6):
        kit.box((32+i*2.5,j*14,73),(1.5,9,8),SILK)
for i in range(5):
    kit.shaft((-46+i*7,-18,68),(-46+i*7,-18,81),3.1,GUN,12)
    kit.shaft((-46+i*7,-18,81),(-46+i*7,-18,82),2.55,ALLOY,12)
for i,m in enumerate((STRIPE,TEAL,BRASS)):
    kit.box((34,4-i*4,70),(4,2,2),m)
for s in (-1,1):
    kit.tube([(-90,s*28,40),(-75,s*37,55),(-69,s*34,69),(-60,s*26,79),(-51,s*24,72)],2,STRIPE if s<0 else BLACK)
kit.build()

mast = Part("FF_Kit_Camera")
for s in (-1,1):
    mast.shaft((97,s*9,50),(97,s*9,KIT_HEIGHT+5),2.8,BLACK,12)
    mast.shaft((97,s*9,96),(97,s*9,101),3.45,RIM,12)
    mast.shaft((68,s*13,52),(97,s*9,122),1.6,GUN,10)
    mast.box((100,s*10,KIT_HEIGHT),(9,4,12),ABS)
base = Vector((103,0,KIT_HEIGHT))
r = rot(radians(CAMERA_PITCH),'Y')
mast.box(base,(2,27,24),PCB,r)
mast.box(base+r@(X*5),(9,15,15),BLACK,r)
mast.shaft(base+r@(X*8),base+r@(X*15),6.1,ABS,24)
mast.shaft(base+r@(X*14),base+r@(X*15.5),5,RIM,24)
mast.shaft(base+r@(X*15.5),base+r@(X*16),3.9,LENS,24)
mast.tube([(54,10,70),(88,10,81),(96,5,132),(102,5,143)],1.45,BLACK)
mast.build()

camera = bpy.data.cameras.new("FF_Camera")
camera.lens = 18.0
camera.sensor_width = 36
camera.clip_start = .005
camera.clip_end = 500
cam = bpy.data.objects.new("FF_Camera",camera)
scene.collection.objects.link(cam)
cam.location = world(base+r@(X*18))
cam.rotation_euler = (r@X).to_track_quat('-Z','Y').to_euler()
scene.camera = cam
for a in bpy.context.screen.areas if bpy.context.screen else []:
    if a.type == 'VIEW_3D':
        a.spaces.active.region_3d.view_distance = .68
        a.spaces.active.clip_start = .001
        a.spaces.active.shading.color_type = 'MATERIAL'
bpy.context.view_layer.update()
bpy.ops.wm.save_as_mainfile(filepath=str(OUT/'r1.blend'), compress=True)
bpy.ops.export_scene.gltf(filepath=str(OUT/'r1.glb'), export_format='GLB', use_visible=True,
                          export_animations=False, export_cameras=True, export_apply=True,
                          export_skins=False, export_morph=False, export_yup=True)
