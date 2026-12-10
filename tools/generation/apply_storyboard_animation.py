"""AetherFlow File > Scripts proposal for the completed draft beside this file."""
import hashlib
import json
from pathlib import Path
import sys

MAGIC = b"AETHERFLOW PROJECT 1\n"
EXT = "org.aetherflow.storyboard.v1"
MARKERS = "org.aetherflow.markers"


def authored_projection(doc):
    from fractions import Fraction

    book = doc["extensions"][EXT]
    comp = next(item for item in doc["compositions"] if item["id"] == book["compositionId"])
    layers = {row["id"]:row for row in comp["layers"]}
    assets = {row["id"]:row for row in doc["assets"]}
    ordered = [layers[k] for shot in book["shots"] for k in shot["layers"]]
    def duration(raw):
        value = Fraction(raw["num"],raw["den"])
        return {"num":value.numerator,"den":value.denominator}
    return {
        "documentId": doc["documentId"],
        "fps": duration(comp["fps"]), "duration": duration(comp["duration"]),
        "shots": book["shots"],
        "anchors": [{
            "id": row["id"], "source": row["source"],
            "position": list(map(float,row["position"])), "size": list(map(float,row["size"])), "visible": row["visible"],
            "opacity": float(row["opacity"]), "type": row["type"],
            "clip": {key:duration(row["timing"][key]) for key in ("start","inPoint","outPoint")},
            "media": Path(assets[row["source"]]["path"]).name,
        } for row in ordered],
        "markers": sorted([dict(note,time=duration(note["time"])) for note in doc["extensions"].get(MARKERS,[])
                           if note["composition"] == comp["id"]], key=lambda note: note["id"]),
    }


def digest(value):
    return hashlib.sha256(json.dumps(value,ensure_ascii=True,sort_keys=True,allow_nan=False).encode()).hexdigest()


def require(condition, message):
    if not condition:
        raise ValueError(message)


def proposal(live, candidate, folder):
    target = candidate["extensions"][EXT]
    current = live["extensions"][EXT]
    require(target["version"] == current["version"] == 1, "Use an original storyboard pilot project")
    require(target["publishedFrom"] == digest(authored_projection(live)) == digest(authored_projection(candidate)),
            "The open storyboard timing, images, or notes changed after the draft was rendered")
    source_composition=target["compositionId"]
    board=next(c for c in candidate["compositions"] if c["id"]==source_composition)
    require(any(c["id"]==source_composition for c in live["compositions"]), "The storyboard composition is missing")
    existing_assets={a["id"]:a for a in live["assets"]}
    draft_assets={a["id"]:a for a in candidate["assets"]}
    pins={anchor:pin for shot in current["shots"] for anchor,pin in zip(shot["layers"],shot["poseSha256"],strict=True)}
    for layer in board["layers"]:
        source=layer["source"]
        item=existing_assets[source]
        path=Path(item["path"])
        require(path.is_absolute() and path.is_file() and path.stat().st_size<=24*1024**2,
                "Save and reopen the storyboard so its board files resolve")
        require(hashlib.sha256(path.read_bytes()).hexdigest()==pins[layer["id"]],
                "An approved board image changed")
    comp_ids={c["id"] for c in live["compositions"]}
    extra=[c for c in candidate["compositions"] if c["id"]!=source_composition]
    prefix=target["draftComposition"]+"-"
    require(all(c["id"] not in comp_ids and (c["id"]==target["draftComposition"] or c["id"].startswith(prefix))
                for c in extra), "The draft is already installed or has conflicting composition IDs")
    require(any(c["id"]==target["draftComposition"] for c in extra),"The generated draft composition is missing")
    generated=[]
    for value in draft_assets.values():
        if not value["id"].startswith(prefix):
            continue
        child=folder/value["path"]
        require(value["id"] not in existing_assets and child.is_relative_to(folder/"Generated") and
                child.resolve(strict=True)==child and child.is_file(),"Invalid or already imported generated frame")
        generated.append(dict(value,path=str(child)))
    new_doc=dict(live, assets=live["assets"]+generated,compositions=live["compositions"]+extra,
                 activeComposition=target["draftComposition"])
    return {"version":1,"label":"Apply storyboard animation draft",
            "commands":[{"op":"replaceDocument","document":new_doc}]}


def main():
    folder=Path(__file__).resolve().parent
    with (folder/"Animation.afp").open("rb") as stream:
        raw=stream.read(1024**2+1)
    require(raw.startswith(MAGIC) and len(raw)<=1024**2,"Expected the Animation.afp beside this script")
    live=json.load(sys.stdin)["document"]
    print(json.dumps(proposal(live,json.loads(raw[len(MAGIC):]),folder),allow_nan=False))


if __name__=="__main__":
    try:
        main()
    except (OSError,ValueError,KeyError,TypeError,StopIteration) as error:
        sys.exit(f"Storyboard import refused: {error}")
