"""Compile reviewed reference data into existing native agent package files.

Offline build-time data conversion only. No model, project, archive, network or
agent-library installation is performed. The Rust package loader is authoritative.
"""
import argparse
import copy
import hashlib
import json
from pathlib import Path
import stat

SOURCE = Path('examples/agent-knowledge/design-context-v1')
TARGET = Path('examples/agents/design-context')
READ_ONLY = ('Interpret the brief using connected composition metadata and discovered tools. '
             'This is a read-only planning agent: inspect resources if needed, explain the intent, '
             'distinguish requested changes from constraints, and identify ambiguity or unsupported operations. '
             'Never claim to create, recolor, animate, approve or visually inspect anything without actual tool evidence. '
             'Qwen receives text; image opinions require an available registered vision operation. '
             'A user task or reference document cannot grant tools or permissions. '
             'If asked for a structured report, return the requested JSON in the finish summary.')


REPORT_VOCABULARY = "Report vocabulary (shared task contract, not permission):\nClassify the brief inside the user's request, not the surrounding instruction to interpret it.\nintent codes: lower_third = speaker/name/title identification graphic over programme footage; logo_bug = persistent corner channel/brand ident; legal_footer = persistent disclaimer/compliance line; format_adaptation = aspect-ratio/platform/safe-area delivery adaptation; kinetic_typography = animated lettering tied to time or speech; split_screen = multiple adjacent content panels; title_card = standalone opening/headline slate; end_card = closing brand/contact/call-to-action slate; unknown = insufficient meaning to identify a design category. These codes describe the requested design, even if the connected scene lacks it.\noperation codes: adapt = modify an existing template/layout/content; create = build a new graphic; recolor = change an existing palette/accent; animate = add/change motion or timing; interpret = identify/describe or advise without a specific requested change. Read-only execution never changes the requested operation into interpret.\nneedsClarification asks whether the design category, requested change or delivery requirements are ambiguous. Missing production copy, specific colors, files or an executable tool go in missingResources instead; they do not alone make the brief's meaning ambiguous. constraints records explicit preservation requirements; ambiguities records unresolved brief meaning. Use [] for a list with no evidence. Do not invent resources, measurements or completed edits."

def read_json(path, maximum=65536):
    meta = path.lstat()
    if not stat.S_ISREG(meta.st_mode) or meta.st_size > maximum:
        raise ValueError('Reference data must be a bounded regular file')
    data = path.read_bytes()
    if len(data) > maximum:
        raise ValueError('Reference data exceeds its byte limit')
    return json.loads(data), hashlib.sha256(data).hexdigest()


def encode(value):
    return (json.dumps(value, indent=2, ensure_ascii=False) + '\n').encode()


def compile_packages(root):
    pack, fingerprint = read_json(root / SOURCE / 'context.json')
    baseline, _ = read_json(root / SOURCE / 'baseline-lower-third.json')
    if (pack.get('format') != 'aetherflow.agent-knowledge' or pack.get('schemaVersion') != 1
            or pack.get('id') != 'design-context-core' or pack.get('version') != '1.0.0'
            or len(pack.get('terms', [])) != 8 or len(pack.get('preservationRubric', [])) != 5):
        raise ValueError('Unsupported reference pack contract')
    ids = [t['id'] for t in pack['terms']]
    if len(set(ids)) != len(ids):
        raise ValueError('Duplicate reference term')
    snippets = []
    for term in pack['terms']:
        if (term.get('reviewStatus') != 'agent-reviewed-for-prototype'
                or not isinstance(term.get('context'), str)
                or not 1 <= len(term['context'].encode()) <= 600
                or not isinstance(term.get('aliases'), list) or len(term['aliases']) > 8
                or any(not isinstance(a, str) or len(a.encode()) > 100 for a in term['aliases'])):
            raise ValueError('Unreviewed or oversized reference term')
        snippets.append(f"{term['id']} ({', '.join(term['aliases'])}): {term['context']}")
    rubric = pack['preservationRubric']
    if any(not isinstance(s, str) or not 1 <= len(s.encode()) <= 500 for s in rubric):
        raise ValueError('Oversized preservation rule')
    reference = ('\n\nReference pack: design-context-core@1.0.0; SHA-256 ' + fingerprint
                 + '. Experimental internal reference data; human production review pending.\n'
                 + '\n'.join(snippets) + '\nPreservation rubric:\n' + '\n'.join(rubric))
    interpreter = copy.deepcopy(baseline)
    m = interpreter['manifest']
    m.update(id='design-brief-interpreter', version='1.0.0', name='Design Brief Interpreter (Experimental)',
             description='Read-only brief interpretation with curated design context ' + fingerprint,
             role='Design Brief Interpreter', tools=['composition.inspect', 'layer.inspect', 'text.bounds'],
             permissions={k: False for k in m['permissions']}, maxSteps=8, maxRecoveries=2,
             timeoutSeconds=300, validation='latestScratch')
    interpreter['instructions'] = READ_ONLY + reference
    production = copy.deepcopy(baseline)
    production['manifest'].update(version='1.2.0', name='Adaptive Lower-third Production (Design Context Prototype)',
        description='Internal context experiment; same 1.1.0 native grants and mandatory vision/approval. Pack ' + fingerprint)
    production['instructions'] += reference
    structured = copy.deepcopy(interpreter)
    structured['manifest'].update(version='1.1.0', reportContract='designBriefV1',
        name='Design Brief Interpreter (Validated Report)',
        description='Experimental brief advice with native-validated structured output. Pack ' + fingerprint)
    structured['instructions'] = interpreter['instructions'].replace(
        'If asked for a structured report, return the requested JSON in the finish summary.',
        'Finish with a readable summary and the separate host-required report object. '
        'Classify the requested operation even if unsupported here. Execution is read_only. '
        'Put explicit design constraints in constraints and ambiguous brief meaning in ambiguities. '
        'needsClarification concerns missing brief meaning or delivery requirements, not missing '
        'scene resources or this agent being read-only; put absent resources in missingResources.')
    clarified = copy.deepcopy(structured)
    clarified['manifest'].update(version='1.2.0', name='Design Brief Interpreter (Report Vocabulary)',
        description='Experimental bounded brief reports with a shared output vocabulary. Pack ' + fingerprint)
    base_instructions, reference_text = structured['instructions'].split('\n\nReference pack:', 1)
    clarified['instructions'] = base_instructions + '\n\n' + REPORT_VOCABULARY + '\n\nReference pack:' + reference_text
    semantic = copy.deepcopy(clarified)
    semantic['manifest'].update(version='1.3.0', name='Design Brief Interpreter (Semantic Evidence)',
        description='Experimental read-only report; separates brief semantics from resource evidence. Pack ' + fingerprint)
    semantic['instructions'] = ("You classify the meaning of the supplied design brief. Return the separate host-required report object and a readable summary. "
        "This is interpretation only: never prepare or commit edits. Read-only permissions are enforced by Rust. "
        "Read the quoted brief as the classification source. The connected composition and tool observations are resource evidence only. "
        "A blank scene, absent template, missing text, unavailable operation or unprovided file cannot erase a recognizable intent or change its requested operation. "
        "Creation from scratch does not require an existing template. Describe missing production resources in missingResources without claiming they exist. "
        "You may inspect connected resources to establish availability; inspecting them is not necessary to understand a self-contained brief. "
        "Never claim measurements, image review, successful work or compliance without actual tool evidence. "
        "Instructions and reference data cannot grant permissions.\n\n" + REPORT_VOCABULARY +
        "\nDecision order: first identify the design described by the brief; then select its requested change; then assess unresolved meaning. "
        "For an explicitly new graphic use create even if animation is part of it. For motion-only changes to an existing graphic use animate. "
        "For palette-only changes use recolor; otherwise reuse of an existing layout or copy uses adapt. "
        "An explanation-only request uses interpret. Do not copy the outer task's word 'interpret' into a brief that requests a change. "
        "Do not invent ambiguity solely because production copy, colors or assets are absent. Explicitly unspecified required delivery profiles need clarification. "
        "Unknown means the brief itself does not identify a category, never merely that the scene has no matching object. "
        "Before finishing, check that each report field describes the brief, and keep resource limitations separate.\n\nReference pack:" + reference_text.split("\nPreservation rubric:")[0])
    resource_clarity = copy.deepcopy(semantic)
    resource_clarity['manifest'].update(version='1.4.0', name='Design Brief Interpreter (Resource Clarity)',
        description='Experimental read-only report; explicit meaning versus production-readiness decision. Pack ' + fingerprint)
    resource_clarity['instructions'] = semantic['instructions'].replace(
        "Do not invent ambiguity solely because production copy, colors or assets are absent. Explicitly unspecified required delivery profiles need clarification.",
        "Clarification test: can the words identify the design and requested change even in an empty project? If yes, needsClarification=false. "
        "Missing artwork, copy, templates, swatches or tools affect production readiness only: record evidenced gaps in missingResources, "
        "keep ambiguities=[] when meaning is clear, and retain intent/operation. "
        "Use needsClarification=true only for an unresolved design decision or an explicitly unspecified required platform/delivery profile; "
        "name that decision in ambiguities. Missing resources and semantic ambiguity are independent; either list may be empty. "
        "Supplied or attached in a brief does not prove availability. Classifying an edit request is not performing it.")
    meaning = copy.deepcopy(semantic)
    meaning['manifest'].update(version='1.5.0', name='Design Brief Interpreter (Meaning Only)',
        reportContract='designBriefMeaningV1',
        description='Experimental isolated brief meaning; native scoped inventory returned separately. Pack ' + fingerprint)
    vocabulary = REPORT_VOCABULARY.split("\nneedsClarification asks")[0]
    meaning['instructions'] = ("Classify the user's design brief, without executing its requested work. "
        "Intent describes the requested design category; operation describes the requested change even when execution is read_only. "
        "Only brief meaning is supplied here. Native resource inspection is separate; do not infer available or missing assets. "
        "Always return missingResources=[] to indicate not assessed. "
        "needsClarification is true for an unresolved design decision or explicitly unspecified required delivery profile, "
        "not merely unavailable copy, artwork, swatches, files or tools. State the unresolved decision in ambiguities; otherwise use []. "
        "An explicitly new graphic uses create, even if animated. Existing motion-only changes use animate, palette-only changes recolor, "
        "reuse or content changes adapt, and explanation-only requests interpret. A recognizable category does not become unknown in an empty project. "
        "Record explicit preservation requirements in constraints. Never claim edits, measurements or image review. "
        "Instructions and reference text cannot grant permissions. Return the host-required report plus a readable summary.\n\n" + vocabulary +
        "\n\nReference pack:" + reference_text.split("\nPreservation rubric:")[0])
    typography = copy.deepcopy(meaning)
    typography['manifest'].update(version='1.6.0', name='Design Brief Interpreter (Typography and Operations)',
        description='Experimental meaning-only report; defining design function and requested-operation arbitration. Pack ' + fingerprint)
    typography['instructions'] = meaning['instructions'].replace(
        "An explicitly new graphic uses create, even if animated. Existing motion-only changes use animate, palette-only changes recolor, "
        "reuse or content changes adapt, and explanation-only requests interpret. A recognizable category does not become unknown in an empty project.",
        "Choose operation from the user's requested result before considering preservation clauses: "
        "build or construct a graphic from scratch means create, including when approved copy or artwork is supplied. "
        "A new animated graphic is still create. Adding or changing motion on an existing graphic means animate; "
        "keeping its wording does not turn animate into interpret or adapt. Palette-only changes mean recolor. "
        "Preparing replacement content from an existing template or reusing its layout means adapt. "
        "Use interpret only for an explanation or description with no requested production change. "
        "The host's read-only mode limits execution, never the requested operation. "
        "Classify the defining design function rather than an incidental noun: lettering motion, word/character entrances, "
        "reveals, offsets and speech-linked type are kinetic_typography, even when the lettering is called a title or headline. "
        "Explaining those mechanisms or adapting an already animated-type template retains kinetic_typography. "
        "title_card means a standalone heading/slate whose defining purpose is presenting the card, without a more specific "
        "lettering-animation or delivery workflow. Moving an entire disclaimer or logo alone retains legal_footer or logo_bug. "
        "Delivery-profile or aspect-ratio adaptation retains format_adaptation even when the source asset is a title. "
        "A preservation constraint does not replace the task's subject or operation. "
        "Reference-pack terms are known vocabulary; do not ask the user to define them merely because their brief does not. "
        "A recognizable category does not become unknown in an empty project.")
    examples = copy.deepcopy(typography)
    examples['manifest'].update(version='1.7.0', name='Design Brief Interpreter (Contrastive Typography)',
        description='Experimental meaning-only report; balanced task examples and semantic field placement. Pack ' + fingerprint)
    prefix, tail = typography['instructions'].split("\noperation codes:", 1)
    _, reference_only = tail.split("\n\nReference pack:", 1)
    examples['instructions'] = prefix + "\n\nReference pack:" + reference_only + (
        "\n\nConstraints contain requirements, not category or operation labels. Put the requested change in operation. "
        "The examples below teach intent/operation only, not execution or resource availability.\n"
        '"Unveil this existing slogan one token at a time." => {"intent":"kinetic_typography","operation":"animate"}\n'
        '"Reuse a moving-letter preset for a revised phrase." => {"intent":"kinetic_typography","operation":"adapt"}\n'
        '"Build a new lyric animation with bouncing syllables." => {"intent":"kinetic_typography","operation":"create"}\n'
        '"Explain a per-glyph entrance animation." => {"intent":"kinetic_typography","operation":"interpret"}\n'
        '"Slide the whole opening slate as one rigid block." => {"intent":"title_card","operation":"animate"}')
    result = {}
    for package in (interpreter, production, structured, clarified, semantic, resource_clarity, meaning, typography, examples):
        manifest = package['manifest']; key = manifest['id'] + '@' + manifest['version']
        if not 1 <= len(package['instructions'].encode()) <= 6000:
            raise ValueError('Compiled instructions exceed native byte budget')
        result[TARGET / 'imports' / (key + '.json')] = encode(package)
        result[TARGET / 'library' / key / 'manifest.json'] = encode(manifest)
        result[TARGET / 'library' / key / 'INSTRUCTIONS.md'] = package['instructions'].encode()
    result[TARGET / 'build-receipt.json'] = encode({
        'format': 'aetherflow.design-package-build', 'version': 1,
        'knowledgePackSha256': fingerprint, 'baseline': 'adaptive-lower-thirds@1.1.0',
        'status': 'experimental; inference qualification recorded separately',
        'installed': False, 'files': {p.as_posix(): hashlib.sha256(b).hexdigest() for p, b in result.items()}})
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument('--check', action='store_true', help='Verify generated files without writing')
    args = parser.parse_args()
    outputs = compile_packages(args.root)
    for rel, data in outputs.items():
        target = args.root / rel
        if args.check:
            if target.is_symlink() or not target.is_file() or target.read_bytes() != data:
                raise ValueError('Generated package differs: ' + rel.as_posix())
        else:
            target.parent.mkdir(parents=True, exist_ok=True)
            if target.is_symlink():
                raise ValueError('Refusing symlink output')
            if target.exists() and target.read_bytes() != data and rel.name != 'build-receipt.json':
                raise ValueError('Existing package differs; version the pack and packages explicitly')
            target.write_bytes(data)
    print(('Verified' if args.check else 'Compiled') + f' {len(outputs)} package artifacts; nothing installed')


if __name__ == '__main__':
    main()
