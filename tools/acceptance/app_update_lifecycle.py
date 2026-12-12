#!/usr/bin/env python3
"""Build two private real-SDK fixtures; exercise Windows disposable lifecycle.

Mac packages are exported for the owned macOS26 VM shell harness. No GPU, live
feed, signing credentials or existing installed applications are required.
"""
from pathlib import Path
import argparse
import hashlib
import importlib.util
import json
import os
import plistlib
import shutil
import subprocess
import sys
import time
import types

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("package_app_updates", ROOT / "tools/package_app_updates.py")
pack = importlib.util.module_from_spec(spec)
spec.loader.exec_module(pack)


def wait_json(path, timeout=120):
    deadline=time.monotonic()+timeout
    while time.monotonic()<deadline:
        if path.exists():
            try:return json.loads(path.read_text(encoding="utf-8"))
            except json.JSONDecodeError:pass
        time.sleep(.2)
    raise TimeoutError("Expected native SDK receipt did not arrive: "+str(path))


def prepare(binary, tool, work, rid):
    if work.exists():raise ValueError("Preserving existing fixture; choose new work path")
    work.mkdir(parents=True)
    (work/"OWNED-UPDATE-FIXTURE").write_text("Disposable SDK acceptance only\n",encoding="utf-8")
    name="software_update_acceptance"+(".exe" if rid=="win-x64" else "")
    receipts=[]
    for label,version in [("first","1.2.36"),("second","1.2.37")]:
        payload=work/(label+"-payload")
        if rid=="osx-arm64":
            payload=payload/"AetherFlow.app";files=payload/"Contents/MacOS";files.mkdir(parents=True)
            (payload/"Contents/Resources").mkdir()
            info={"CFBundleIdentifier":pack.BUNDLE_ID,"CFBundleName":"AetherFlow",
                  "CFBundleExecutable":name,"CFBundlePackageType":"APPL",
                  "CFBundleVersion":version,"CFBundleShortVersionString":version,
                  "LSMinimumSystemVersion":"26.0"}
            (payload/"Contents/Info.plist").write_bytes(plistlib.dumps(info))
        else:payload.mkdir();files=payload
        shutil.copy2(binary,files/name)
        if rid=="osx-arm64":
            (payload/"Contents/Resources/acceptance-version.txt").write_text(version+"\n",encoding="utf-8")
            (files/"acceptance-version.txt").symlink_to("../Resources/acceptance-version.txt")
        else:
            (files/"acceptance-version.txt").write_text(version+"\n",encoding="utf-8")
        args=types.SimpleNamespace(platform=rid,track="preview",version=version,input=payload,
            output=work/label,tool=tool,main_exe=name,allow_unsigned_test=True,
            allow_unsigned_preview=False,mac_identity=None,notary_profile=None,
            mac_installer_identity=None,windows_sign_script=None)
        receipts.append(pack.build(args))
    export=work/"vm-fixture";export.mkdir()
    first=work/"first/Releases";second=work/"second/Releases"
    shutil.copy2(next(first.glob("*-Portable.zip")),export/"first-portable.zip")
    feed=export/"second-feed";feed.mkdir()
    shutil.copy2(next(second.glob("*-full.nupkg")),feed)
    shutil.copy2(second/f"releases.{pack.channel(rid,'preview')}.json",feed)
    if rid=="osx-arm64":shutil.copy2(Path(__file__).with_name("app_updates_macos.sh"),export)
    pack.write_json(work/"PREPARATION.json",{"status":"prepared_not_accepted","platform":rid,
        "fixture_only":True,"packages":receipts,"VM_bundle":str(export),
        "no_GPU_or_public_feed_claim":True})
    return receipts


def windows_lifecycle(work):
    if sys.platform!="win32" or os.environ.get("CI","").lower()!="true":
        raise ValueError("Install/uninstall fixture is restricted to a disposable Windows CI account")
    import winreg
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER,r"Software\Microsoft\Windows\CurrentVersion\Uninstall\AetherFlowStudio"):
            raise ValueError("An existing installation owns this appId; refusing to touch it")
    except FileNotFoundError:pass
    install=work/"user-data/AetherFlowStudio"
    data=work/"user-data/AetherFlow"
    if install.exists():raise ValueError("Fixture install root must be new")
    model=data/"Models/sentinel.bin";preferences=data/"preferences-sentinel.txt"
    model.parent.mkdir(parents=True);model.write_bytes(b"MODEL SENTINEL KEEP\n");preferences.write_bytes(b"PREFERENCES SENTINEL KEEP\n")
    hashes={str(p):pack.sha256(p) for p in (model,preferences)}
    first=work/"first/Releases";second=work/"second/Releases"
    setup=next(first.glob("*-Setup.exe"));initial=work/"installed-first.json"
    sentinel_args=["--model-sentinel",model,"--preference-sentinel",preferences]
    # Pinned Setup 1.2.161 declares forwarded arguments as Strings but reads
    # OsStrings (upstream #1039). Silent setup also deliberately skips launch.
    # Exercise the native installer, then start its installed executable.
    setup_log=work/"setup-native.log"
    with (work/"setup-console.log").open("w",encoding="utf-8") as output:
        try:
            subprocess.run(list(map(str,[setup,"--silent","--log",setup_log,
                "--installto",install])),stdout=output,stderr=subprocess.STDOUT,
                timeout=180,check=True)
        except (subprocess.TimeoutExpired,subprocess.CalledProcessError):
            script=("Get-CimInstance Win32_Process | Where-Object { "
                    "$_.Name -like '*AetherFlow*' -or $_.Name -eq 'software_update_acceptance.exe' -or $_.Name -eq 'Update.exe' } "
                    "| Select-Object ProcessId,ParentProcessId,Name,ExecutablePath,CommandLine | ConvertTo-Json -Depth 3")
            diagnostics=subprocess.run(["powershell","-NoProfile","-NonInteractive","-Command",script],
                stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,encoding="utf-8",errors="replace",timeout=30)
            (work/"setup-processes.log").write_text(diagnostics.stdout,encoding="utf-8")
            raise
    executable=install/"current"/"software_update_acceptance.exe"
    pack.run([executable,"--probe",initial,*sentinel_args],180)
    before=wait_json(initial)
    if before["installed_version"]!="1.2.36" or before["marker"]!="1.2.36":raise ValueError("Bootstrap installed wrong payload")
    executable=Path(before["executable"])
    if not executable.resolve().is_relative_to(install.resolve()):raise ValueError("Installed fixture escaped owned root")
    armed=work/"before-update.json";after_path=work/"after-update.json"
    pack.run([executable,"--update-from",second,"--receipt",armed,"--restart-receipt",after_path,*sentinel_args],180)
    after=wait_json(after_path)
    if after["installed_version"]!="1.2.37" or after["marker"]!="1.2.37":raise ValueError("SDK update/restart did not replace payload")
    if any(pack.sha256(Path(p))!=h for p,h in hashes.items()):raise ValueError("Update changed models/preferences")
    pack.run([install/"Update.exe","--silent","uninstall"],180)
    deadline=time.monotonic()+90
    while install.exists() and time.monotonic()<deadline:time.sleep(.25)
    if install.exists():raise ValueError("Native uninstall did not remove owned installation")
    if any(pack.sha256(Path(p))!=h for p,h in hashes.items()):raise ValueError("Uninstall changed models/preferences")
    second_manifest=json.loads((second/"APP-UPDATE-MANIFEST.json").read_text(encoding="utf-8"))
    receipt={"status":"passed","scope":"Real unsigned private SDK fixture; not production app/signature/GPU acceptance",
       "native_two_version_update":True,"models_preserved":True,"preferences_preserved":True,
       "uninstall_preserved_models":True,"version":"1.2.37","channel":"win-x64-preview",
       "full_package_sha256":second_manifest["full_package_sha256"],"first_probe":before,"second_probe":after,
       "fixture_testing_only":True,"live_feed_touched":False}
    pack.write_json(work/"LIFECYCLE-RECEIPT.json",receipt)
    return receipt


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary",type=Path,required=True)
    parser.add_argument("--tool",type=Path,required=True)
    parser.add_argument("--work",type=Path,required=True)
    parser.add_argument("--platform",choices=pack.PLATFORMS,required=True)
    parser.add_argument("--package-only",action="store_true")
    args=parser.parse_args();work=args.work.absolute()
    prepare(args.binary.resolve(strict=True),args.tool.resolve(strict=True),work,args.platform)
    if not args.package_only:
        if args.platform!="win-x64":raise ValueError("Use owned macOS26 VM shell harness for Mac lifecycle")
        windows_lifecycle(work)
    print(json.dumps({"prepared":str(work),"lifecycle_run":not args.package_only}))


if __name__=="__main__":main()
