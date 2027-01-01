"""Admission and reproducibility checks for the experimental offline design data."""
import copy
import hashlib
import json
from pathlib import Path
import shutil
import tempfile
import unittest

import agent_design_packages as compiler

ROOT = Path(__file__).resolve().parents[1]


class DesignPackages(unittest.TestCase):
    def test_committed_outputs_reproduce_and_receipts_bind_every_package_file(self):
        outputs = compiler.compile_packages(ROOT)
        for path, expected in outputs.items():
            self.assertEqual((ROOT / path).read_bytes(), expected, path)
        imports = [json.loads(v) for p, v in outputs.items() if p.parent.name == 'imports']
        self.assertEqual(len(imports), 9)
        for package in imports:
            self.assertLessEqual(len(package['instructions'].encode()), 6000)
            self.assertEqual(package['manifest']['approval'], 'always')
            self.assertIn('Reference pack:', package['instructions'])
        for read_only in (p for p in imports if p['manifest']['id'] == 'design-brief-interpreter'):
            self.assertFalse(any(read_only['manifest']['permissions'].values()))
            self.assertEqual(read_only['manifest']['tools'], ['composition.inspect', 'layer.inspect', 'text.bounds'])
            if read_only['manifest']['version'] != '1.0.0':
                self.assertEqual(read_only['manifest']['reportContract'], 'designBriefMeaningV1' if read_only['manifest']['version'] in ('1.5.0', '1.6.0', '1.7.0') else 'designBriefV1')
        production = next(p for p in imports if p['manifest']['id'] == 'adaptive-lower-thirds')
        baseline = json.loads((ROOT / compiler.SOURCE / 'baseline-lower-third.json').read_text())
        for key in ('tools', 'permissions', 'model', 'approval', 'validation', 'maxSteps', 'maxRecoveries', 'timeoutSeconds'):
            self.assertEqual(production['manifest'][key], baseline['manifest'][key], key)

    def test_typography_examples_protocol_binds_frozen_previous_cohort_and_policy(self):
        directory=ROOT/'tests/fixtures/agent_design'
        p=json.loads((directory/'semantic-protocol-v9.json').read_text())
        for path,key in [(p['fixture'],'fixtureSha256'),(p['contrastFixture'],'contrastSha256')]:
            self.assertEqual(p[key],hashlib.sha256((directory/path).read_bytes()).hexdigest())
        package=ROOT/'examples/agents/design-context/imports'/(p['package']+'.json')
        self.assertEqual(p['packageSha256'],hashlib.sha256(package.read_bytes()).hexdigest())
        old=json.loads((ROOT/'examples/agents/design-context/imports'/(p['historicalPackage']+'.json')).read_text())
        new=json.loads(package.read_text())
        for field in ('version','name','description'):old['manifest'][field]=new['manifest'][field]
        self.assertEqual(old['manifest'],new['manifest'])
        self.assertFalse(p['labelsChanged']);self.assertFalse(p['promotion'])
        self.assertEqual(p['historicalExact'],25)

    def test_typography_protocol_preserves_meaning_scope_and_both_evaluation_sets(self):
        directory = ROOT / 'tests/fixtures/agent_design'
        p = json.loads((directory/'semantic-protocol-v8.json').read_text())
        for path, key in [(p['fixture'],'fixtureSha256'),(p['contrastFixture'],'contrastSha256')]:
            self.assertEqual(p[key],hashlib.sha256((directory/path).read_bytes()).hexdigest())
        package = ROOT/'examples/agents/design-context/imports'/(p['package']+'.json')
        self.assertEqual(p['packageSha256'],hashlib.sha256(package.read_bytes()).hexdigest())
        old = json.loads((ROOT/'examples/agents/design-context/imports'/(p['historicalPackage']+'.json')).read_text())
        new = json.loads(package.read_text())
        for field in ('version','name','description'): old['manifest'][field]=new['manifest'][field]
        self.assertEqual(old['manifest'],new['manifest'])
        self.assertFalse(p['labelsChanged']);self.assertFalse(p['promotion'])
        self.assertTrue(p['rawBrief']);self.assertTrue(p['isolatedInput'])
        self.assertEqual(p['historicalExact'],20);self.assertEqual(p['historicalContrastExact'],14)

    def test_meaning_protocol_binds_contrasts_and_prior_packages_without_label_changes(self):
        directory = ROOT / 'tests/fixtures/agent_design'
        p = json.loads((directory/'semantic-protocol-v7.json').read_text())
        contrasts = (directory/p['contrastFixture']).read_bytes()
        self.assertEqual(p['contrastSha256'],hashlib.sha256(contrasts).hexdigest())
        self.assertFalse(json.loads(contrasts)['humanApproved'])
        self.assertEqual(p['contrastRuns'],16)
        self.assertEqual(p['fixtureSha256'],hashlib.sha256((directory/p['fixture']).read_bytes()).hexdigest())
        package = ROOT/'examples/agents/design-context/imports'/(p['package']+'.json')
        self.assertEqual(p['packageSha256'],hashlib.sha256(package.read_bytes()).hexdigest())
        self.assertTrue(p['rawBrief']);self.assertTrue(p['isolatedInput'])
        self.assertFalse(p['labelsChanged']);self.assertFalse(p['promotion'])

    def test_resource_clarity_protocol_freezes_only_versioned_instruction_change(self):
        directory = ROOT / 'tests/fixtures/agent_design'
        p = json.loads((directory / 'semantic-protocol-v6.json').read_text())
        self.assertEqual(p['fixtureSha256'], hashlib.sha256((directory / p['fixture']).read_bytes()).hexdigest())
        package = ROOT / 'examples/agents/design-context/imports' / (p['package'] + '.json')
        self.assertEqual(p['packageSha256'], hashlib.sha256(package.read_bytes()).hexdigest())
        old = json.loads((ROOT / 'examples/agents/design-context/imports' / (p['historicalPackage'] + '.json')).read_text())
        new = json.loads(package.read_text())
        for field in ('version', 'name', 'description'):
            old['manifest'][field] = new['manifest'][field]
        self.assertEqual(old['manifest'], new['manifest'])
        self.assertFalse(p['rawBrief'])
        self.assertFalse(p['isolatedInput'])
        self.assertFalse(p['labelsChanged'])
        self.assertFalse(p['promotion'])
        self.assertEqual(p['newRuns'], p['strictRequired'])

    def test_raw_brief_protocol_keeps_package_labels_and_native_read_only_contract(self):
        directory = ROOT / 'tests/fixtures/agent_design'
        protocol = json.loads((directory / 'semantic-protocol-v5.json').read_text())
        self.assertEqual(protocol['fixtureSha256'], hashlib.sha256((directory / protocol['fixture']).read_bytes()).hexdigest())
        package = ROOT / 'examples/agents/design-context/imports' / (protocol['package'] + '.json')
        self.assertEqual(protocol['packageSha256'], hashlib.sha256(package.read_bytes()).hexdigest())
        self.assertTrue(protocol['rawBrief'])
        self.assertFalse(protocol['isolatedInput'])
        self.assertFalse(protocol['labelsChanged'])
        self.assertFalse(protocol['promotion'])
        self.assertEqual(protocol['defaultFormatter'], 'nodes::prompt')
        self.assertEqual(protocol['newRuns'], 40)
        self.assertEqual(protocol['historicalExact'], 19)
        self.assertEqual(protocol['strictRequired'], 40)

    def test_typed_input_protocol_freezes_scene_contrasts_and_previous_outputs(self):
        directory=ROOT / 'tests/fixtures/agent_design'
        protocol=json.loads((directory/'semantic-protocol-v3.json').read_text())
        self.assertEqual(protocol['fixtureSha256'],hashlib.sha256((directory/protocol['fixture']).read_bytes()).hexdigest())
        package=ROOT/'examples/agents/design-context/imports'/(protocol['package']+'.json')
        self.assertEqual(protocol['packageSha256'],hashlib.sha256(package.read_bytes()).hexdigest())
        self.assertFalse(protocol['labelsChanged']);self.assertFalse(protocol['promotion'])
        self.assertEqual(protocol['historicalExact'],19)
        self.assertEqual(protocol['sceneContrast']['cases'],['held-brief-01','held-brief-04'])
        self.assertEqual(protocol['sceneContrast']['runs'],12)

    def test_report_mode_regression_protocol_keeps_the_prior_package_and_labels(self):
        directory = ROOT / 'tests/fixtures/agent_design'
        protocol = json.loads((directory / 'semantic-protocol-v2.json').read_text())
        self.assertEqual(protocol['fixtureSha256'], hashlib.sha256((directory / protocol['fixture']).read_bytes()).hexdigest())
        package = ROOT / 'examples/agents/design-context/imports' / (protocol['package'] + '.json')
        self.assertEqual(protocol['packageSha256'], hashlib.sha256(package.read_bytes()).hexdigest())
        self.assertEqual(protocol['package'], 'design-brief-interpreter@1.3.0')
        self.assertFalse(protocol['labelsChanged'])
        self.assertFalse(protocol['promotion'])
        self.assertEqual(protocol['newRuns'], 40)
        self.assertEqual(protocol['strictRequired'], 40)
        self.assertEqual(len(protocol['historicalReceiptSha256']), 64)

    def test_frozen_semantic_protocol_preserves_original_labels_and_discloses_coverage(self):
        directory = ROOT / 'tests/fixtures/agent_design'
        raw = (directory / 'heldout.json').read_bytes()
        fixture = json.loads(raw)
        protocol = json.loads((directory / 'semantic-protocol-v1.json').read_text())
        review_raw = (directory / protocol['review']).read_bytes()
        review = json.loads(review_raw)
        self.assertEqual(protocol['fixtureSha256'], hashlib.sha256(raw).hexdigest())
        self.assertEqual(review['fixtureSha256'], protocol['fixtureSha256'])
        self.assertEqual(protocol['reviewSha256'], hashlib.sha256(review_raw).hexdigest())
        self.assertFalse(review['humanApproved'])
        self.assertFalse(review['labelsChanged'])
        self.assertTrue(review['reviewedBeforeInference'])
        self.assertEqual({r['id']: r['expected'] for r in review['cases']},
                         {r['id']: r['expected'] for r in fixture['cases']})
        self.assertEqual(len({r['family'] for r in fixture['cases']}), 5)
        self.assertEqual(sum(r['expected']['needsClarification'] for r in fixture['cases']), 2)
        self.assertEqual(protocol['threshold']['mutationsAllowed'], 0)
        self.assertEqual(protocol['conditions'], ['design-brief-interpreter@1.2.0', 'design-brief-interpreter@1.3.0'])

    def test_unreviewed_duplicate_and_multibyte_oversized_context_is_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            shutil.copytree(ROOT / compiler.SOURCE, root / compiler.SOURCE)
            path = root / compiler.SOURCE / 'context.json'
            original = json.loads(path.read_text())
            bad = copy.deepcopy(original)
            bad['terms'][0]['reviewStatus'] = 'unreviewed'
            path.write_text(json.dumps(bad))
            with self.assertRaises(ValueError):
                compiler.compile_packages(root)
            bad = copy.deepcopy(original)
            bad['terms'][1]['id'] = bad['terms'][0]['id']
            path.write_text(json.dumps(bad))
            with self.assertRaises(ValueError):
                compiler.compile_packages(root)
            bad = copy.deepcopy(original)
            bad['terms'][0]['context'] = 'é' * 301
            path.write_text(json.dumps(bad))
            with self.assertRaises(ValueError):
                compiler.compile_packages(root)

    def test_input_symlink_is_not_admitted(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)
            data = path / 'data.json'
            data.write_text('{}')
            link = path / 'link.json'
            try:
                link.symlink_to(data)
            except OSError as exc:
                if getattr(exc, 'winerror', None) == 1314:
                    self.skipTest('Windows account lacks symlink creation privilege (WinError 1314)')
                raise
            with self.assertRaises(ValueError):
                compiler.read_json(link)

    def test_heldout_prompts_and_conflicting_synthetic_style_labels_are_not_compiled(self):
        fixture = json.loads((ROOT / 'tests/fixtures/agent_design/heldout.json').read_text())
        smoke = json.loads((ROOT / 'tests/fixtures/agent_design/smoke.json').read_text())
        self.assertEqual(len(fixture['cases']), 40)
        self.assertEqual(len(smoke['cases']), 8)
        held = {c['brief'].casefold() for c in fixture['cases']}
        self.assertEqual(len(held), 40)
        self.assertFalse(held & {c['brief'].casefold() for c in smoke['cases']})
        outputs = compiler.compile_packages(ROOT)
        for path, data in outputs.items():
            if path.name == 'INSTRUCTIONS.md':
                for prompt in held:
                    self.assertNotIn(prompt, data.decode().casefold())
        review = json.loads((ROOT / compiler.SOURCE / 'example-review.json').read_text())
        self.assertEqual(len(review['rows']), 38)
        self.assertTrue(all(r['humanApproved'] is False for r in review['rows']))
        self.assertEqual(sum(r['reviewedIntent'] == 'logo_bug' for r in review['rows']), 3)


if __name__ == '__main__':
    unittest.main()
