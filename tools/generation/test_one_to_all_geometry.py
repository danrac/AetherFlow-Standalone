"""Ten canonical CPU geometry contracts against the authenticated production core ZIP.

All fixture coordinates are synthetic; no private guide, source media, model
weights, GPU, or diagnostics geometry imports are required.
"""
import ast,copy,hashlib,json,math,unittest
import importlib.util
from pathlib import Path
import sys
import tempfile
sys.dont_write_bytecode=True
import numpy as np

ROOT=Path(__file__).resolve().parents[2]
GENERATION=ROOT/'tools/generation'
m=None


def setUpModule():
    """Authenticate/extract production sources; never import host diagnostics."""
    global m
    temporary=tempfile.TemporaryDirectory(prefix='one-to-all-geometry-contract-')
    unittest.addModuleCleanup(temporary.cleanup)
    owned=Path(temporary.name).resolve()
    spec=importlib.util.spec_from_file_location('production_one_to_all_worker_under_test',GENERATION/'one_to_all_worker.py')
    worker=importlib.util.module_from_spec(spec)
    spec.loader.exec_module(worker)
    worker.extract_core(GENERATION/'one_to_all_core.zip',owned)
    core=owned/'core'
    sys.path.insert(0,str(core))
    unittest.addModuleCleanup(lambda:sys.path.remove(str(core)))
    geometry=core/'motion_alignment.py'
    spec=importlib.util.spec_from_file_location('authenticated_one_to_all_geometry_under_test',geometry)
    m=importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    if (Path(m.__file__).resolve()!=geometry or m.PINNED_RETARGET.resolve()!=core/'reference-packet/pinned-retarget_pose.py'
            or hashlib.sha256(geometry.read_bytes()).hexdigest()!=worker.CORE_FILES['motion_alignment.py']
            or hashlib.sha256(m.PINNED_RETARGET.read_bytes()).hexdigest()!=worker.CORE_FILES['reference-packet/pinned-retarget_pose.py']):
        raise RuntimeError('Geometry or CPU oracle resolved outside authenticated production archive')


def fixture():
    p=m._empty_pose()
    points={1:(.5,.3),2:(.4,.3),3:(.35,.45),4:(.3,.6),5:(.6,.3),6:(.65,.45),7:(.7,.6),8:(.45,.62),9:(.44,.76),10:(.43,.9),11:(.55,.62),12:(.56,.76),13:(.57,.9)}
    for i,xy in points.items():p['bodies']['candidate'][i]=xy;p['bodies']['subset'][0,i]=i;p['bodies']['score'][0,i]=.95
    for hand,wrist in [(0,4),(1,7)]:
        p['hands'][hand]=np.array(points[wrist])+np.array([np.linspace(0,.03,21),np.linspace(0,.02,21)]).T;p['hands_score'][hand]=.9
    body=[{'position':[0.,0.],'visible':False,'confidence':0.} for _ in range(18)]
    for i,xy in points.items():body[i]={'position':(np.array([.55,.4])+(np.array(xy)-[.5,.3])*.7).tolist(),'visible':True,'confidence':1.}
    return p,{'reference_image_sha256':'a'*64,'body':body}


def run(p,ref):return m.align_manual_body18([p],ref,source_size=(800,1000),reference_size=(800,1000),subject_bbox=[0,0,1,1],actual_reference_sha256='a'*64)


class GeometryTests(unittest.TestCase):
    def test_widescreen_crop_preserves_pixel_distance_and_roundtrip_bbox(self):
        g=m.reference_aspect_geometry((1920,1080),(800,1000));self.assertEqual(g['crop_pixels_xyxy'],[528,0,1392,1080])
        a=np.array([[.5,.5],[.5+100/1920,.5],[.5,.5+100/1080]])
        b=m.map_original_points(a,g)*[800,1000]
        self.assertAlmostEqual(np.linalg.norm(b[1]-b[0]),np.linalg.norm(b[2]-b[0]),places=10)
        self.assertAlmostEqual(np.linalg.norm(b[1]-b[0]),100*1000/1080,places=10)
        roi=m.subject_bbox_after_aspect_crop([0,0,1,1],g)
        self.assertEqual(roi['nn_roi_intersection'],[0,0,1,1]);self.assertTrue(roi['intersected_with_aspect_canvas'])
        with self.assertRaises(ValueError):m.subject_bbox_after_aspect_crop([0,0,.1,1],g)
        original=m.inverse_subject_bbox_points([[0,0],[1,1]],[.4,.28,.61,.83]);np.testing.assert_allclose(original,[[.4,.28],[.61,.83]])

    def test_uniform_reference_has_exact_analytic_joint_positions_and_real_hands(self):
        source,ref=fixture();poses,r,receipt=run(source,ref)
        for i in m.REQUIRED_MANUAL_BODY:np.testing.assert_allclose(poses[0]['bodies']['candidate'][i],ref['body'][i]['position'],atol=1e-14)
        self.assertEqual(receipt['absent_reference_body_indices'],[0,14,15,16,17])
        np.testing.assert_equal(poses[0]['faces_score'],0)
        expected=np.array(ref['body'][4]['position'])+(source['hands'][0]-source['bodies']['candidate'][4])*.7
        np.testing.assert_allclose(poses[0]['hands'][0],expected,atol=1e-14)
        np.testing.assert_equal(r['hands_score'],0)

    def test_source_root_translation_is_preserved_across_frames(self):
        source,ref=fixture();moved=copy.deepcopy(source);valid=moved['bodies']['subset'][0]>=0;moved['bodies']['candidate'][valid]+=[.03,.02];moved['hands']+=[.03,.02]
        out,_,_=m.align_manual_body18([source,moved],ref,source_size=(800,1000),reference_size=(800,1000),subject_bbox=[0,0,1,1],actual_reference_sha256='a'*64)
        np.testing.assert_allclose(out[1]['bodies']['candidate'][valid]-out[0]['bodies']['candidate'][valid],np.tile([.03,.02],(valid.sum(),1)),atol=1e-14)

    def test_real_saved_reference_sha_binding_and_missing_head(self):
        source,ref=fixture()
        with self.assertRaises(ValueError):m.align_manual_body18([source],ref,source_size=(800,1000),reference_size=(800,1000),subject_bbox=[0,0,1,1],actual_reference_sha256='b'*64)
        ref['body'][0]['position']=[.5,.2]
        with self.assertRaises(ValueError):run(source,ref)

    def test_uncertain_anchor_or_degenerate_limb_is_refused(self):
        source,ref=fixture();source['bodies']['score'][0,4]=.1
        with self.assertRaises(ValueError):run(source,ref)
        source,ref=fixture();source['bodies']['candidate'][4]=source['bodies']['candidate'][3]
        with self.assertRaises(ValueError):run(source,ref)

    def test_later_missing_joint_is_omitted_without_repair(self):
        source,ref=fixture();broken=copy.deepcopy(source);broken['bodies']['score'][0,3]=0;broken['bodies']['subset'][0,3]=-1;broken['bodies']['candidate'][3]=[-1,-1]
        out,_,_=m.align_manual_body18([source,broken],ref,source_size=(800,1000),reference_size=(800,1000),subject_bbox=[0,0,1,1],actual_reference_sha256='a'*64)
        self.assertEqual(out[1]['bodies']['subset'][0,3],-1);self.assertEqual(out[1]['bodies']['subset'][0,4],-1);np.testing.assert_equal(out[1]['hands_score'][0],0)

    def test_automatic_body13_keeps_raw_scores_and_omits_cartoon_head_by_policy(self):
        source,payload=fixture();reference=m.imported_reference_dwpose(payload,'a'*64)
        reference['bodies']['score'][0,2]=1.2
        reference['bodies']['candidate'][0]=[.5,.9] # A confidently wrong cartoon head must not influence geometry.
        reference['bodies']['subset'][0,0]=0;reference['bodies']['score'][0,0]=.99
        out,ref,receipt=m.align_automatic_body13([source],reference,source_size=(800,1000),reference_size=(800,1000),subject_bbox=[0,0,1,1],actual_reference_sha256='a'*64,reference_detector_provenance={'source':'named test fixture, no inference'})
        self.assertEqual(receipt['mode'],'automatic_body13_ankle_ground');self.assertFalse(receipt['manual_fallback'])
        self.assertEqual(ref['bodies']['score'][0,2],1.2);self.assertEqual(receipt['raw_reference_body18_scores'][2],1.2)
        self.assertEqual(receipt['reference_geometry_availability_weights'][2],1.)
        self.assertEqual(ref['bodies']['subset'][0,0],-1);self.assertEqual(out[0]['bodies']['subset'][0,0],-1)
        np.testing.assert_equal(out[0]['faces_score'],0)
        reference['bodies']['score'][0,4]=.2
        with self.assertRaisesRegex(ValueError,'No manual fallback'):m.align_automatic_body13([source],reference,source_size=(800,1000),reference_size=(800,1000),subject_bbox=[0,0,1,1],actual_reference_sha256='a'*64)

    def test_reference_anchor_prefers_upright_torso_and_longer_nonforeshortened_tie(self):
        upright,payload=fixture();reference=m.imported_reference_dwpose(payload,'a'*64)
        bent=copy.deepcopy(upright);bent['bodies']['candidate'][1]=[.6,.5]
        short=copy.deepcopy(upright);short['bodies']['candidate'][1]=[.5,.4]
        selected,details=m.choose_reference_anchor([bent,short,upright],reference,source_size=(800,1000),reference_size=(800,1000))
        self.assertEqual(selected,2);self.assertEqual(details['selected_direction_cosine'],1.)
        self.assertLess(details['candidates'][0]['direction_cosine'],details['candidates'][1]['direction_cosine'])
        self.assertGreater(details['candidates'][2]['projected_torso_pixels'],details['candidates'][1]['projected_torso_pixels'])
        out,_,receipt=m.align_manual_body18([bent,short,upright],payload,source_size=(800,1000),reference_size=(800,1000),subject_bbox=[0,0,1,1],actual_reference_sha256='a'*64,anchor_index=None)
        self.assertEqual(receipt['anchor_index'],2);self.assertEqual(receipt['anchor_selection']['selected_index'],2)
        for i in m.REQUIRED_MANUAL_BODY:np.testing.assert_allclose(out[2]['bodies']['candidate'][i],payload['body'][i]['position'],atol=1e-14)
        low=copy.deepcopy(upright);low['bodies']['score'][0,4]=.2
        with self.assertRaisesRegex(ValueError,'No observed driving frame'):m.choose_reference_anchor([low],reference,source_size=(800,1000),reference_size=(800,1000))
        _,_,automatic=m.align_automatic_body13([bent,short,upright],reference,source_size=(800,1000),reference_size=(800,1000),subject_bbox=[0,0,1,1],actual_reference_sha256='a'*64,anchor_index=None)
        self.assertEqual(automatic['anchor_index'],2);self.assertEqual(automatic['mode'],'automatic_body13_ankle_ground')

    def test_reference_length_envelope_caps_foreshortened_anchor_without_resymmetrizing(self):
        full,payload=fixture();anchor=copy.deepcopy(full)
        original=full['bodies']['candidate'];points=anchor['bodies']['candidate']
        points[3]=points[2]+(original[3]-original[2])*.5
        points[4]=points[3]+(original[4]-original[3])*.5
        translated=copy.deepcopy(full);present=translated['bodies']['subset'][0]>=0
        translated['bodies']['candidate'][present]+=[.02,.015];translated['hands']+=[.02,.015]
        args=dict(source_size=(800,1000),reference_size=(800,1000),subject_bbox=[0,0,1,1],actual_reference_sha256='a'*64)
        old,reference,_=m.align_manual_body18([anchor,full,translated],payload,**args)
        capped,_,receipt=m.align_manual_body18([anchor,full,translated],payload,preserve_reference_lengths=True,**args)
        ref=reference['bodies']['candidate']*[800,1000]
        expected_lengths={}
        for edge,(a,b) in enumerate(m.LIMBS):
            if reference['bodies']['subset'][0,a]<0 or reference['bodies']['subset'][0,b]<0:continue
            expected_lengths[edge]=np.linalg.norm(ref[b]-ref[a])
            for pose in capped:
                pixels=pose['bodies']['candidate']*[800,1000]
                self.assertLessEqual(np.linalg.norm(pixels[b]-pixels[a]),expected_lengths[edge]+1e-10)
        # Without caps native bilateral MAX overstretches the nonforeshortened arm.
        old_pixels=old[1]['bodies']['candidate']*[800,1000]
        self.assertGreater(np.linalg.norm(old_pixels[6]-old_pixels[5]),expected_lengths[4]*1.9)
        envelope=receipt['reference_length_envelope'];self.assertTrue(envelope['enabled']);self.assertFalse(envelope['resymmetrized_after_cap'])
        witnesses={v['edge_index']:v for v in envelope['edges']}
        self.assertEqual(witnesses[2]['max_observed_source_frame_index'],1)
        self.assertEqual(witnesses[2]['confident_sample_count'],3)
        self.assertAlmostEqual(witnesses[2]['used_ratio'],.7)
        np.testing.assert_allclose(capped[2]['bodies']['candidate'][present]-capped[1]['bodies']['candidate'][present],np.tile([.02,.015],(present.sum(),1)),atol=1e-14)
        # Same optional cap is forwarded through the explicit automatic BODY13 route.
        _,_,automatic=m.align_automatic_body13([anchor,full,translated],reference,preserve_reference_lengths=True,**args)
        self.assertTrue(automatic['reference_length_envelope']['enabled'])

    def test_geometry_matches_pinned_author_scaling_and_symmetrization(self):
        # Explicit CPU oracle executes only two scalar/vector geometry functions.
        tree=ast.parse(m.PINNED_RETARGET.read_text());tree.body=[n for n in tree.body if isinstance(n,ast.FunctionDef) and n.name in {'rescale_skeleton','rescale_shorten_skeleton'}]
        env={'np':np,'math':math,'limbSeq':[[a+1,b+1] for a,b in m.LIMBS]+[[14,19],[11,20]]};exec(compile(tree,str(m.PINNED_RETARGET),'exec'),env)
        p,ref=fixture();src=p['bodies']['candidate']*[800,1000];dst=m.imported_reference_dwpose(ref,'a'*64)['bodies']['candidate']*[800,1000];valid=p['bodies']['subset'][0]>=0
        # Make asymmetric reference lengths so max-pair symmetrization is exercised.
        dst[4]+=[-30,15];ratios=m._native_ratios(src,dst,valid);raw=[]
        for a,b in m.LIMBS:raw.append(float(np.linalg.norm(dst[b]-dst[a])/np.linalg.norm(src[b]-src[a])) if valid[a] and valid[b] else -1.)
        native=env['rescale_shorten_skeleton'](raw+[-1,-1],[1.]*19,[1.]*19)[0]
        np.testing.assert_allclose(ratios[np.isfinite(ratios)],np.asarray(native[:17])[np.isfinite(ratios)],atol=1e-14)
        points=[([*p['bodies']['candidate'][i],.95] if valid[i] else None) for i in range(18)]+[None,None]
        expected=env['rescale_skeleton'](1000,800,copy.deepcopy(points),native);actual,seen=m._scale_tree(src,valid,ratios)
        np.testing.assert_allclose(actual[seen],np.array([expected[i] for i in np.flatnonzero(seen)]),atol=1e-12)

if __name__=='__main__':unittest.main()
