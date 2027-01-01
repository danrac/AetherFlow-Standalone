"""Turn a bounded local prompt into native editable boards and revisioned motion drafts."""
import argparse
import copy
import fcntl
from fractions import Fraction
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import uuid

from lineart_pilot import ROOT, decode_png, dump, hash_file, ratio, read_file, require_store
from apply_storyboard_animation import authored_projection
from storyboard_prompt import plan
from storyboard_rife import interpolate, verify_runtime

EXT = "org.aetherflow.storyboard.v1"
MARKERS = "org.aetherflow.markers"
MAGIC = b"AETHERFLOW PROJECT 1\n"
FPS = 24
SIZE = [480,640]
MAX_FRAMES = 96
PROJECT = Path(__file__).resolve().parents[2]
RENDER = PROJECT / "target/release/afs"
PILOT = ROOT / "pilots/sugi-nawa"
PLATES = PILOT / "input-nawa_tall_toe_place_sneak_v001-native-png-1-24"
ACTIONS = {
    "nawa_still": {"description": "Nawa crouches, pauses, or watches. One locked drawing.", "poses": [4]},
    "nawa_tall_toe_place_sneak_v001": {
        "description": "Nawa makes a cautious high-knee sneak step with a toe-first landing. Three locked drawings.",
        "poses": [4,12,20],
    },
}
FEATURES = ["composition.v1","solid.v1","linear-tracks.v1","normal-over.v1","project-items.v1",
            "media-sources.v1","layer-timing.v1","composition-instances.v1"]
HOLD = re.compile(r"(?i)^hold ([0-9]{1,2}) frames?\b(?:[. ]|$)")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def read_json(path):
    return json.loads(read_file(path, 2*1024**2))


def write_json(path, value):
    path.write_text(json.dumps(value,ensure_ascii=False,indent=2)+"\n")


def read_project(path):
    data = read_file(path, 2*1024**2)
    require(data.startswith(MAGIC), "Expected a native .afp file")
    value = json.loads(data[len(MAGIC):])
    require(value.get("format")=="aetherflow.project" and value.get("schemaVersion")==1, "Unsupported project")
    return value


def write_project(path, doc):
    path.write_bytes(MAGIC+dump(doc).encode()+b"\n")


def digest(value):
    return hashlib.sha256(dump(value).encode()).hexdigest()


def seconds(frame):
    return ratio(Fraction(frame,FPS))


def ticks(value):
    result = Fraction(value["num"],value["den"])*FPS
    require(result.denominator==1,"Align board cuts to whole timeline frames")
    return result.numerator


def make_layer(identity, item, label, start, end):
    return {
        "id":identity,"source":item,"type":"solid","name":label,"size":SIZE,
        "position":[0,0],"colorLinear":[1,1,1,1],"opacity":1,"visible":True,"blend":"normal","tracks":[],
        "timing":{"start":seconds(start),"inPoint":seconds(start),"outPoint":seconds(end)},
    }


def composition(identity, name, frames, layers):
    return {
        "id":identity,"name":name,"width":SIZE[0],"height":SIZE[1],"fps":ratio(FPS),"duration":seconds(frames),
        "workingSpace":"linear-srgb","coverage":"pixel-center-point-v1",
        "layerOrder":[row["id"] for row in layers],"layers":layers,
    }


def asset(identity, path, name):
    return {"id":identity,"type":"image","name":name,"size":SIZE,"path":path,"colorLinear":[1,1,1,1]}


def copy_pose(folder, frame, pins):
    name = f"na-pose-{frame:04d}"
    target = f"Boards/{frame:04d}.png"
    path = folder / target
    if not path.exists():
        source = PLATES / "plates" / f"{frame:04d}.png"
        require(hash_file(source)==pins[frame],"Approved Nawa plate differs from its pinned source")
        shutil.copyfile(source,path)
    return asset(name,target,f"Nawa · approved pose {frame}")


def validate_plan(result):
    require(isinstance(result,dict) and set(result)=={"shots","unsupported"},"Planner returned an invalid plan")
    require(isinstance(result["unsupported"],list),"Planner returned invalid unsupported actions")
    if result["unsupported"]:
        raise ValueError("The approved pilot library cannot stage: "+str(result["unsupported"])[:512])
    shots=result["shots"]
    require(isinstance(shots,list) and 1<=len(shots)<=3,"Use one to three storyboard shots")
    total=0
    for shot in shots:
        require(isinstance(shot,dict) and set(shot)=={"title","action","frames","hold","note"},"Invalid shot plan")
        require(shot["action"] in ACTIONS,"Planner selected a motion outside the approved catalog")
        require(isinstance(shot["title"],str) and 1<=len(shot["title"])<=64 and shot["title"].isprintable(),
                "Invalid shot title")
        require(isinstance(shot["note"],str) and len(shot["note"].encode())<=360 and
                (not shot["note"] or shot["note"].isprintable()),"Invalid director note")
        n,hold=shot["frames"],shot["hold"]
        require(type(n) is int and 8<=n<=48 and type(hold) is int and 0<=hold<=n-5,"Invalid shot timing")
        if len(ACTIONS[shot["action"]]["poses"])==3:
            require(n-hold-1<=48,"Add a key pose or shorten the shot")
        total+=n
    require(total<=MAX_FRAMES,"Storyboard exceeds 96 frames")
    return shots,total


def build_board(folder,prompt,result,receipt):
    shots,total=validate_plan(result)
    provenance=read_json(PLATES/"library-provenance.json")
    require(provenance.get("motionEntry")=="nawa_tall_toe_place_sneak_v001","Unexpected approved source version")
    pins={row["frame"]:row["stagedSha256"] for row in provenance["plates"]}
    (folder/"Boards").mkdir()
    verified_reference = PLATES / "references/motion-pose-sheet.png"
    refs=provenance.get("references",{})
    if refs.get("motion-pose-sheet.png"):
        require(hash_file(verified_reference)==refs["motion-pose-sheet.png"],"Approved motion reference differs")
        shutil.copyfile(verified_reference,folder/"Boards/Motion Reference.png")
    poses={}
    layers=[]
    records=[]
    markers=[]
    begin=0
    for j,shot in enumerate(shots,1):
        identity = f"shot-{j:02d}"
        source_frames=ACTIONS[shot["action"]]["poses"]
        n,hold=shot["frames"],shot["hold"]
        end=begin+n
        times=[begin] if len(source_frames)==1 else [begin,begin+hold+(n-hold-1)//2,end-1]
        board_ids=[]
        for i,(frame,first,last) in enumerate(zip(source_frames,times,times[1:]+[end]),1):
            if frame not in poses:
                poses[frame]=copy_pose(folder,frame,pins)
            card=f"{identity}-pose-{i}"
            label=f"{j:02d} · {shot['title']} · pose {i}"
            layers.append(make_layer(card,poses[frame]["id"],label,first,last))
            board_ids.append(card)
        note = (f"Hold {hold} frames. " if hold else "") + shot["note"]
        markers.append({"id":j,"composition":"storyboard","layer":board_ids[0],"time":seconds(0),"label":note})
        records.append({"id":identity,"title":shot["title"],"action":shot["action"],"layers":board_ids,
                        "noteId":j,"poseSha256":[pins[frame] for frame in source_frames]})
        begin=end
    doc={
        "format":"aetherflow.project","schemaVersion":1,"documentId":f"nawa-{uuid.uuid4().hex[:12]}",
        "requiredFeatures":FEATURES,"activeComposition":"storyboard","assets":list(poses.values()),
        "compositions":[composition("storyboard","Nawa · Storyboard",total,layers)],
        "extensions":{EXT:{"version":1,"compositionId":"storyboard","shots":records,
                          "catalog":"nawa_tall_toe_place_sneak_v001"}, MARKERS:markers},
    }
    write_project(folder/"Storyboard.afp",doc)
    write_json(folder/"Plan.json",{"prompt":prompt,"planner":receipt,"plan":result,"fps":FPS,"source":provenance})
    return total


def make_plan(prompt,destination):
    require(prompt.strip() and len(prompt.encode())<=3000,"Supply a prompt of 1–3,000 bytes")
    require(not destination.exists() and not destination.is_symlink(),"Choose a new storyboard folder")
    require(destination.parent.resolve()==destination.parent and destination.parent.is_relative_to(PILOT)
            and destination.parent.stat().st_dev==PILOT.stat().st_dev,"Save the pilot under the configured local model library's Sugi & Nawa folder")
    with tempfile.TemporaryDirectory(prefix=".storyboard-",dir=destination.parent) as temp:
        stage=Path(temp)/"publish"
        stage.mkdir()
        result,receipt=plan(prompt,ACTIONS,ROOT,stage/"planner.log",Path(temp)/"runtime-home")
        length=build_board(stage,prompt,result,receipt)
        render(stage/"Storyboard.afp",stage/"check",[0,length-1])
        shutil.rmtree(stage/"check")
        stage.rename(destination)
    print(destination/"Storyboard.afp",flush=True)


def image_path(parent, media, expected=None):
    target=Path(media)
    if not target.is_absolute():
        target=parent/target
    require(target.resolve(strict=True)==target and target.is_relative_to(parent),
            "Keep the storyboard and its board images in the same folder")
    raw=read_file(target)
    if expected is not None:
        require(hashlib.sha256(raw).hexdigest()==expected,"The approved board drawing was replaced")
    image=decode_png(raw)
    require(image.size==tuple(SIZE) and image.getchannel("A").getextrema()==(255,255),
            "This pilot uses opaque 480 × 640 boards")
    return target


def storyboard(doc,parent):
    meta=doc.get("extensions",{}).get(EXT,{})
    require(meta.get("version")==1 and meta.get("compositionId")=="storyboard","Unrecognized storyboard document")
    boards=[c for c in doc["compositions"] if c["id"]=="storyboard"]
    require(len(boards)==1 and len(doc["compositions"])==1,"Open the authored Storyboard.afp or a saved storyboard-only copy")
    board=boards[0]
    require(board["fps"]==ratio(FPS) and [board["width"],board["height"]]==SIZE,"Keep the pilot storyboard at 480 × 640 and 24 fps")
    total=ticks(board["duration"])
    require(1<=total<=MAX_FRAMES,"Storyboard duration exceeds the pilot limit")
    all_assets={row["id"]:row for row in doc["assets"]}
    all_layers={row["id"]:row for row in board["layers"]}
    expected_layers=[identity for shot in meta["shots"] for identity in shot["layers"]]
    require(set(expected_layers)==set(all_layers) and len(expected_layers)==len(all_layers),
            "Restore the storyboard's original pose layers")
    cues={row["id"]:row for row in doc["extensions"].get(MARKERS,[]) if row["composition"]=="storyboard"}
    shots=[]
    previous=0
    for design in meta["shots"]:
        source_paths=[]
        times=[]
        require(design["action"] in ACTIONS and len(design["layers"])==len(ACTIONS[design["action"]]["poses"]),
                "Unknown or modified storyboard action")
        for layer_id,pin in zip(design["layers"],design["poseSha256"],strict=True):
            layer=all_layers[layer_id]
            require(layer["type"]=="solid" and layer.get("visible",True) and layer.get("opacity",1)==1
                    and layer["position"]==[0,0] and layer["size"]==SIZE and not layer.get("effects")
                    and not layer.get("tracks") and not layer.get("masks"),
                    "This pilot supports source plate timing and attached notes")
            life=layer["timing"]
            start,end=ticks(life["inPoint"]),ticks(life["outPoint"])
            require(start==previous and start<end<=total,
                    "Close storyboard gaps and overlaps by making adjacent pose clips meet")
            times.append(start)
            previous=end
            media=all_assets[layer["source"]]["path"]
            source_paths.append(image_path(parent,media,pin))
        cue=cues.get(design["noteId"])
        require(cue and cue.get("layer")==design["layers"][0] and ticks(cue["time"])==0,
                "Keep each directing note attached to its opening pose")
        note=cue["label"]
        match=HOLD.match(note)
        require(not note.lower().startswith("hold ") or match is not None,
                "Use ‘Hold N frames.’ at the start of a timing note")
        hold=int(match[1]) if match else 0
        if len(times)>1:
            require(0<=hold<times[1]-times[0],"Shorten the hold or move the middle pose later")
        elif hold:
            require(hold<=previous-times[0],"The hold exceeds the still shot length")
        data=dict(id=design["id"],title=design["title"],note=note,hold=hold,start=times[0],end=previous,
                  anchors=times,paths=source_paths,pins=design["poseSha256"])
        shots.append(data)
    require(previous==total,"The last board clip must reach the composition end")
    return shots,total


def render(project,output,times):
    output.mkdir()
    subprocess.run(["/usr/bin/sandbox-exec","-p","(version 1) (allow default) (deny network*)",
                    str(RENDER),"render",str(project),"--frames",",".join(map(str,times)),
                    "--output",str(output)],check=True,timeout=90,stdout=subprocess.DEVNULL)


def copy_frame(source, target):
    shutil.copyfile(source,target)


def shot_signature(shot,model):
    return digest([model,shot["pins"],[i-shot["start"] for i in shot["anchors"]],
                   shot["end"]-shot["start"],shot["hold"]])


def draft_frames(shot,directory):
    paths=shot["paths"]
    keys=shot["anchors"]
    begin=shot["start"]
    end=shot["end"]
    media={}
    if len(paths)==1:
        media.update({frame:paths[0] for frame in range(begin,end)})
    else:
        first_motion=begin+shot["hold"]
        media.update({frame:paths[0] for frame in range(begin,first_motion+1)})
        anchors=[first_motion]+keys[1:]
        for index,(a,b) in enumerate(zip(anchors,anchors[1:])):
            media[a]=paths[index]
            media[b]=paths[index+1]
            if b-a>1:
                with tempfile.TemporaryDirectory(prefix=".rife-",dir=directory) as temp:
                    paths_between=interpolate(paths[index],paths[index+1],b-a,Path(temp))
                    for tick,path in enumerate(paths_between,a+1):
                        copy_frame(path,directory/f"{tick-begin:04d}.png")
        media.update({n:paths[-1] for n in range(keys[-1],end)})
    for frame,path in media.items():
        copy_frame(path,directory/f"{frame-begin:04d}.png")


def reuse_frames(previous,directory,record,signature,count):
    require(record["signature"]==signature and len(record["frames"])==count,
            "An unselected shot changed. Run all shots or select that shot instead.")
    for i,pin in enumerate(record["frames"]):
        source=previous/"Generated"/directory.name/f"{i:04d}.png"
        image_path(previous,str(source),pin)
        copy_frame(source,directory/source.name)


def animate(project,selected,previous):
    source_bytes=read_file(project,2*1024**2)
    from_sha=hashlib.sha256(source_bytes).hexdigest()
    doc=read_project(project)
    parent=project.parent
    shots,total=storyboard(doc,parent)
    require((selected is None)==(previous is None),"Selective animation requires both --shot and --previous")
    require(selected is None or any(row["id"]==selected for row in shots),"Unknown shot ID")
    old={}
    if previous:
        receipt=read_json(previous/"Draft.json")
        require(receipt["documentId"]==doc["documentId"],"Previous draft is from a different storyboard")
        old={item["id"]:item for item in receipt["shots"]}
    model=verify_runtime()
    start=time.monotonic()
    identity=f"draft-{uuid.uuid4().hex[:10]}"
    with tempfile.TemporaryDirectory(prefix=".animation-",dir=parent) as temp:
        stage=Path(temp)/"publish"
        (stage/"Boards").mkdir(parents=True)
        (stage/"Generated").mkdir()
        draft=copy.deepcopy(doc)
        require(not any(row.get("path") is None for row in draft["assets"]),"Expected image-only storyboard assets")
        for row in draft["assets"]:
            source=image_path(parent,row["path"])
            target=stage/"Boards"/source.name
            if target.exists():
                require(hash_file(target)==hash_file(source),"Duplicate board filenames")
            else:
                copy_frame(source,target)
            row["path"]=target.relative_to(stage).as_posix()
        records=[]
        shot_layers=[]
        for shot in shots:
            folder=stage/"Generated"/shot["id"]
            folder.mkdir()
            count=shot["end"]-shot["start"]
            signature=shot_signature(shot,model)
            reuse = selected is not None and selected!=shot["id"]
            if reuse:
                require(shot["id"] in old,"Previous draft is missing an unselected shot")
                reuse_frames(previous,folder,old[shot["id"]],signature,count)
            else:
                draft_frames(shot,folder)
            frames=[]
            layers=[]
            name=f"{identity}-{shot['id']}"
            for n in range(count):
                path=folder/f"{n:04d}.png"
                image_path(stage,str(path))
                frames.append(hash_file(path))
                art=f"{name}-plate-{n}"
                draft["assets"].append(asset(art,path.relative_to(stage).as_posix(),f"{shot['title']} · frame {n+1}"))
                layers.append(make_layer(f"{name}-tick-{n}",art,f"Frame {n+1}",n,n+1))
            draft["compositions"].append(composition(name,shot["title"],count,layers))
            shot_layers.append(make_layer(f"{name}-instance",name,shot["title"],shot["start"],shot["end"]))
            records.append({k:v for k,v in shot.items() if k not in ("paths","pins")})
            records[-1].update(signature=signature,frames=frames,reused=reuse)
            print(f"{shot['id']} · {'reused' if reuse else 'rendered'} · {count} frames",flush=True)
        draft["compositions"].append(composition(identity,"Nawa · Animation draft",total,shot_layers))
        draft["activeComposition"]=identity
        draft["extensions"][EXT]["sourceSnapshotSha256"]=from_sha
        draft["extensions"][EXT]["publishedFrom"]=digest(authored_projection(doc))
        draft["extensions"][EXT]["draftComposition"]=identity
        shutil.copyfile(Path(__file__).with_name("apply_storyboard_animation.py"),stage/"Apply Animation.py")
        write_project(stage/"Animation.afp",draft)
        render(stage/"Animation.afp",stage/"check",[0,*sorted({k for shot in shots for k in shot["anchors"] if k>0})])
        shutil.rmtree(stage/"check")
        write_json(stage/"Draft.json",{"documentId":doc["documentId"],"sourceSnapshotSha256":from_sha,
                                      "modelWeights":model,"fps":FPS,"shots":records,"wallSeconds":time.monotonic()-start})
        require(hash_file(project)==from_sha,"Storyboard changed while animating. Save and rerun.")
        destination=parent/identity
        stage.rename(destination)
    print(destination/"Animation.afp",flush=True)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    commands=parser.add_subparsers(dest="command",required=True)
    author=commands.add_parser("plan")
    author.add_argument("destination",type=Path)
    author.add_argument("--prompt",required=True)
    job=commands.add_parser("animate")
    job.add_argument("project",type=Path)
    job.add_argument("--shot")
    job.add_argument("--previous",type=Path,help="Prior draft folder")
    args=parser.parse_args()
    require_store()
    os.umask(0o077)
    signal.signal(signal.SIGTERM,lambda *_: signal.raise_signal(signal.SIGINT))
    lock_path = ROOT / "cache/storyboard.lock"
    with os.fdopen(os.open(lock_path,os.O_RDWR|os.O_CREAT|os.O_NOFOLLOW|os.O_NONBLOCK,0o600),"r+b") as lock:
        fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
        if args.command=="plan":
            make_plan(args.prompt,args.destination.absolute())
        else:
            project=args.project.absolute()
            require(project.is_relative_to(PILOT) and project.resolve()==project,
                    "Choose a saved pilot storyboard on the configured local model library")
            previous=args.previous.absolute() if args.previous else None
            require(previous is None or (previous.parent==project.parent and previous.resolve()==previous),
                    "Choose a prior draft in the same storyboard folder")
            animate(project,args.shot,previous)


if __name__=="__main__":
    try:
        main()
    except KeyboardInterrupt:
        sys.exit("Storyboard job stopped")
    except (OSError,ValueError,RuntimeError,KeyError,TypeError,subprocess.SubprocessError) as error:
        sys.exit(f"Storyboard pilot: {error}")
