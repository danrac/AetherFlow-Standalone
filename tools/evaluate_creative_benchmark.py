"""Read-only benchmark artifact metrics. Native validation and human judgment stay separate.

Usage: python3 tools/evaluate_creative_benchmark.py manifest.json output.json
The manifest supplies project, transcript, frameDirectory, compositionId, expected
settings/minima and optional dataSeries [{layerId,value}] for proportional-height
charts. This is an evaluator, never a composition generator or security validator.
"""
import hashlib
import json
from pathlib import Path
import struct
import sys


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def records(path):
    raw = path.read_text()
    entries = json.loads(raw) if raw.lstrip().startswith('[') else [json.loads(line) for line in raw.splitlines() if line]
    calls, replies = [], []
    for entry in entries:
        if 'name' in entry and 'result' in entry:
            calls.append(entry)
            replies.append(entry['result'])
        elif entry.get('direction') == 'request' and entry['message'].get('method') == 'tools/call':
            calls.append(entry['message'])
        elif entry.get('direction') == 'response':
            replies.append(entry['message'])
    return calls, replies


def evaluate(manifest):
    project = Path(manifest['project'])
    raw = project.read_bytes()
    if raw.startswith(b'AETHERFLOW PROJECT 1\n'):
        raw = raw.split(b'\n', 1)[1]
    document = json.loads(raw)
    composition = next(c for c in document['compositions'] if c['id'] == manifest['compositionId'])
    layers = composition['layers']
    texts = document.get('extensions', {}).get('org.aetherflow.text', {})
    expected = manifest.get('expected', {})
    checks = {}
    for key in ['width', 'height', 'fps', 'duration']:
        if key in expected:
            checks[key] = composition[key] == expected[key]
    editable = sum(layer.get('source') in texts for layer in layers)
    tracks = sum(len(layer.get('tracks', [])) for layer in layers)
    checks['minimumEditableText'] = editable >= expected.get('minimumEditableText', 0)
    checks['minimumTracks'] = tracks >= expected.get('minimumTracks', 0)
    series = manifest.get('dataSeries', [])
    ratios = []
    for item in series:
        layer = next(layer for layer in layers if layer['id'] == item['layerId'])
        if item['value'] <= 0:
            raise ValueError('Height-ratio oracle requires strictly positive data')
        ratios.append(layer['size'][1] / item['value'])
    if ratios:
        checks['proportionalNativeHeights'] = max(ratios) - min(ratios) <= manifest.get('ratioTolerance', 1e-8)
    frames = []
    for path in sorted(Path(manifest['frameDirectory']).glob('*.png')):
        data = path.read_bytes()
        if not data.startswith(b'\x89PNG\r\n\x1a\n') or data[12:16] != b'IHDR':
            raise ValueError('Invalid PNG artifact header')
        width, height = struct.unpack('>II', data[16:24])
        frames.append(dict(file=str(path), width=width, height=height, sha256=sha(path)))
    checks['representativeFramesPresent'] = len(frames) >= expected.get('minimumFrames', 1)
    calls, replies = records(Path(manifest['transcript']))
    errors = []
    render_ms, encode_ms = {}, {}
    for response in replies:
        result = response.get('result', {})
        if response.get('error') or result.get('isError'):
            native = next((json.loads(c['text']) for c in result.get('content', []) if c.get('type') == 'text' and c.get('text', '').lstrip().startswith('{')), response.get('error'))
            errors.append(native)
        value = result.get('structuredContent', {})
        for frame in value.get('frames', []):
            if not isinstance(frame, dict):
                continue
            key = tuple(frame.get(k) for k in ['sessionId', 'revision', 'previewId', 'compositionId', 'frame', 'divisor'])
            if 'renderWallMs' in frame:
                render_ms[key] = frame['renderWallMs']
            if 'encodeWallMs' in frame:
                encode_ms[key] = frame['encodeWallMs']
    criteria = ['brief adherence', 'visual hierarchy', 'typography', 'composition', 'spacing', 'contrast', 'colour consistency', 'animation timing', 'motion quality', 'legibility', 'visual continuity']
    return dict(version=1, artifactChecks=checks, passedArtifactChecks=all(checks.values()),
        project=dict(path=str(project), sha256=sha(project), compositionId=composition['id'], layers=len(layers), editableTextSources=editable, tracks=tracks),
        frames=frames, metrics=dict(toolCalls=len(calls), failedResponses=len(errors), errors=errors,
            nativeRenderMs=sum(render_ms.values()) if render_ms else None,
            pngEncodeMs=sum(encode_ms.values()) if encode_ms else None,
            measuredSamples=len(render_ms), inferenceTime=None, contextConsumption=None,
            peakMemory=None, retries=manifest.get('retries'), humanInterventions=manifest.get('humanInterventions')),
        humanScores={criterion:None for criterion in criteria}, nativeValidation='Use actual MCP diagnostics/reopen evidence; this script does not run Rust validation.',
        temporalScope='Sampled artifacts only; continuous motion and subjective quality are not certified.',
        unknownMetrics='Null means unavailable/unmeasured, not zero. Artifact header checks do not prove GPU provenance; retain native render receipts.')


if __name__ == '__main__':
    result = evaluate(json.loads(Path(sys.argv[1]).read_text()))
    Path(sys.argv[2]).write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps(dict(passedArtifactChecks=result['passedArtifactChecks'], metrics=result['metrics']), indent=2))
    raise SystemExit(0 if result['passedArtifactChecks'] else 1)
