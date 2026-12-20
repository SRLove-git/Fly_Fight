"""Standalone, non-interactive export. Paths arrive as arguments after '--'."""
import bpy
import sys

source, output = sys.argv[sys.argv.index("--")+1:]
if "FINISHED" not in bpy.ops.wm.open_mainfile(filepath=source, load_ui=False, use_scripts=False):
    raise RuntimeError("Could not load the Blender project")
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
