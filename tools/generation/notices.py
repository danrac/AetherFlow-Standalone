"""Retain installed distribution license/notice files beside the local worker."""
from pathlib import Path
import importlib.metadata as metadata,json,shutil
root=Path(__file__).resolve().parents[2]/'out/generation-package'
records={}
for dist in metadata.distributions():
    name=dist.metadata.get('Name','unknown')
    selected=[]
    for file in dist.files or []:
        if not any(part.lower().startswith(('license','copying','notice')) for part in file.parts):continue
        source=Path(dist.locate_file(file))
        if not source.is_file():continue
        target=root/'notices'/name/str(file).replace('../','parent/')
        target.parent.mkdir(parents=True,exist_ok=True);shutil.copyfile(source,target)
        selected.append(str(target.relative_to(root)))
    records[name]={'version':dist.version,'files':selected}
(root/'notice-inventory.json').write_text(json.dumps(records,indent=2))
