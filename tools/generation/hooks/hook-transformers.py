# Transformers 4.57 scans its source tree to construct lazy imports. Frozen
# __file__ must point at real .py files, not an absent PYZ __init__.pyc.
from PyInstaller.utils.hooks import copy_metadata
module_collection_mode = 'py'
datas = []
for name in ['transformers','torch','tqdm','regex','requests','packaging','filelock','numpy','tokenizers','huggingface-hub','safetensors','pyyaml','Pillow','accelerate','jinja2']:
    datas += copy_metadata(name)
