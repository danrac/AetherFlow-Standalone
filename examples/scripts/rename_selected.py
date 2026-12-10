"""File > Scripts: select layers, choose this file, Run & Preview, Apply Edit.
Standard library only. No media access, file writes, network or dependencies.
"""
import json
import sys
state = json.load(sys.stdin)
assert state['version'] == 1
selected = set(state['selection']['layers'])
commands = []
for comp in state['document']['compositions']:
    for layer in comp['layers']:
        if layer['id'] in selected:
            name = layer['name']
            if not name.startswith('Review · '):
                commands.append({'op': 'name', 'layer': layer['id'], 'value': 'Review · ' + name})
json.dump({'version': 1, 'label': 'Mark selected layers for review', 'commands': commands}, sys.stdout)
