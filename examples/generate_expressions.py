"""Reproduce the original, asset-free expression demo with the Python standard library."""
import json
from pathlib import Path
root = Path(__file__).resolve().parent
project = json.loads((root / 'two-solids.json').read_text())
project['documentId'] = 'expression-demo'
project['requiredFeatures'] += ['scalar-expressions.v1', 'transform-2d.v1', 'project-items.v1']
comp = project['compositions'][0]
comp.update(name='Expression motion', width=640, height=360, duration={'num': 4, 'den': 1})
back, square = comp['layers']
back.update(name='Midnight', size=[640, 360], colorLinear=[0.015, 0.025, 0.065, 1], tracks=[])
square.update(name='Expression coral', size=[70, 70], position=[285, 145], colorLinear=[0.9, 0.22, 0.08, 1], tracks=[])
square['expressions'] = {name: {'version': 1, 'enabled': True, 'source': source} for name, source in {
    'positionX': 'value + 160 * sin(pi * time)',
    'positionY': 'value + 55 * cos(pi * time)',
    'rotation': '20 * sin(2 * pi * time)',
}.items()}
for layer in comp['layers']:
    item = {key: layer[key] for key in ['name', 'type', 'size', 'colorLinear']}
    item['id'] = layer['id'] + '-source'
    layer['source'] = item['id']
    project['assets'].append(item)
(root / 'expression-motion.afp').write_text('AETHERFLOW PROJECT 1\n' + json.dumps(project, indent=2) + '\n')
