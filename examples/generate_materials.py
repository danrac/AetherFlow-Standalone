"""Reproduce the native mesh material example from the bundled cube fixture."""
import copy, json
from pathlib import Path
root=Path(__file__).resolve().parent
p=json.loads((root/'timeline-playground.json').read_text())
p['assets']=[a for a in p['assets'] if a['id']=='cube']
c=p['compositions'][0]
p['compositions']=[c]
c.update(name='Mesh materials',width=640,height=360)
base=next(l for l in c['layers'] if l.get('source')=='cube')
base.pop('timing',None)
base['tracks']=[]
base['scene3d']=True
base['transform']={'rotation':0,'scale':[0.65,0.65],'anchor':[256,256]}
base['objectTransform']={'position':[0,0,0],'rotation':[20,35,0],'scale':[1,1,1]}
left=copy.deepcopy(base);right=copy.deepcopy(base)
left.update(id='copper-mesh',name='Warm material',position=[200,180])
right.update(id='blue-mesh',name='Cool material',position=[440,180])
c['layers']=[left,right];c['layerOrder']=[left['id'],right['id']]
p['extensions']={'org.aetherflow.surface-lighting':{'version':1,'materials':{
 'copper-mesh':{'enabled':True,'color':[0.7,0.2,0.04],'roughness':0.6,'specular':0.15,'emission':0},
 'blue-mesh':{'enabled':True,'color':[0.05,0.3,0.7],'roughness':0.25,'specular':0.6,'emission':0}},
 'lights':{c['id']:{'ambient':0.15,'intensity':1,'color':[1,1,1],'direction':[0.3,-0.5,0.8]}}}}
for feature in ['surface-lighting.v1','scene-3d.v1']:
 if feature not in p['requiredFeatures']:p['requiredFeatures'].append(feature)
(root/'mesh-materials.afp').write_text('AETHERFLOW PROJECT 1\n'+json.dumps(p,indent=2)+'\n')
