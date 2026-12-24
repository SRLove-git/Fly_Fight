"""Standalone, non-interactive export. Paths arrive as arguments after '--'."""
import bpy
import sys
from math import radians, tan
from mathutils import Matrix, Vector

source, output = sys.argv[sys.argv.index("--")+1:]
if "FINISHED" not in bpy.ops.wm.open_mainfile(filepath=source, load_ui=False, use_scripts=False):
    raise RuntimeError("Could not load the Blender project")


def prepare_r_photo():
    """Adapt the millimetre R_photo assembly in memory, leaving the source untouched."""
    scene = bpy.context.scene
    wheels = {
        "01 Front L": "FF_Wheel_FL",
        "01 Front R": "FF_Wheel_FR",
        "02 Rear L": "FF_Wheel_RL",
        "02 Rear R": "FF_Wheel_RR",
    }
    groups = {c.name: c for c in scene.collection.children_recursive}
    required = set(wheels) | {"08 Deck V7", "09 Electronics", "10 Camera", "11 Harness", "12 Studio"}
    if not required.issubset(groups) or abs(scene.unit_settings.scale_length - 0.001) > 1e-7:
        return

    # R_photo's real camera is geometry. The scene camera is a studio overview.
    studio = set(groups["12 Studio"].all_objects)
    lens = groups["10 Camera"].objects.get("Optics.003")
    lens_pos = None
    if lens:
        bounds = [lens.matrix_world @ Vector(corner) for corner in lens.bound_box]
        lens_pos = sum(bounds, Vector()) / len(bounds)
        lens_pos.x = max(p.x for p in bounds)

    # Bake evaluated geometry, including fonts, springs, FPC and cables.
    # Each wheel must be a single mesh with its origin on the axle.
    scale = scene.unit_settings.scale_length
    dg = bpy.context.evaluated_depsgraph_get()
    parts = {}
    pivots = {}
    for obj in list(scene.objects):
        if obj in studio or not obj.visible_get() or obj.type not in {"MESH", "FONT", "CURVE"}:
            continue
        group = next((c.name for c in obj.users_collection if c.name in groups), "")
        kit = group in {"09 Electronics", "10 Camera", "11 Harness"}
        key = wheels.get(group, "FF_Kit_Assembly" if kit else "FF_Chassis")
        if group in wheels and obj.name.startswith("Tyre "):
            pivots[key] = sum((obj.matrix_world @ Vector(v) for v in obj.bound_box), Vector()) / 8
        evaluated = obj.evaluated_get(dg)
        mesh = bpy.data.meshes.new_from_object(evaluated, depsgraph=dg)
        if not mesh.polygons:
            bpy.data.meshes.remove(mesh)
            continue
        mesh.transform(evaluated.matrix_world)
        parts.setdefault(key, []).append(mesh)

    for obj in list(bpy.context.view_layer.objects):
        obj.hide_set(True)
    scene.unit_settings.scale_length = 1
    for name, meshes in parts.items():
        bpy.ops.object.select_all(action="DESELECT")
        pivot = pivots.get(name, Vector())
        transform = Matrix.Scale(scale, 4) @ Matrix.Translation(-pivot)
        for mesh in meshes:
            mesh.transform(transform)
            part = bpy.data.objects.new("FF_Part", mesh)
            scene.collection.objects.link(part)
            part.select_set(True)
        bpy.context.view_layer.objects.active = part
        if len(meshes) > 1:
            bpy.ops.object.join()
        # An edited wheel with no tyre reference must not rotate around the world origin.
        part.name = name if name not in wheels.values() or name in pivots else "FF_Static_" + name
        part.location = pivot * scale
    if lens_pos is not None:
        data = bpy.data.cameras.new("FF_Camera")
        data.sensor_fit = "HORIZONTAL"
        data.sensor_width, data.lens = 36, 18
        data.clip_start = 0.005
        cam = bpy.data.objects.new("FF_Camera", data)
        scene.collection.objects.link(cam)
        cam.location = lens_pos * scale
        # Adjustable simulation defaults, not a measured optical calibration.
        cam.rotation_euler = Vector((1, 0, -tan(radians(12)))).to_track_quat("-Z", "Y").to_euler()
        scene.camera = cam
    bpy.context.view_layer.update()


prepare_r_photo()
result = bpy.ops.export_scene.gltf(
    filepath=output,
    export_format="GLB",
    use_visible=True,
    export_apply=True,
    export_yup=True,
    export_animations=False,
    export_skins=False,
    export_morph=False,
    export_materials="EXPORT",
    export_image_format="AUTO",
    export_lights=False,
    export_cameras=True,
)
if "FINISHED" not in result:
    raise RuntimeError("glTF export was cancelled")
