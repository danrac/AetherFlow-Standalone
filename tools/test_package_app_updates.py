"""Release identity/integrity/feed isolation tests; not native update acceptance."""
from pathlib import Path, PureWindowsPath
import hashlib
import importlib.util
import json
import os
import tempfile
import types
import unittest
from unittest.mock import patch
import zipfile

spec = importlib.util.spec_from_file_location("package_app_updates", Path(__file__).with_name("package_app_updates.py"))
pack = importlib.util.module_from_spec(spec)
spec.loader.exec_module(pack)


class Packaging(unittest.TestCase):
    def fixture(self, directory, rid="win-x64", track="preview", version="1.2.36"):
        channel = pack.channel(rid, track)
        full = directory / pack.package_name(version, channel)
        os_name, arch = pack.PLATFORMS[rid]
        fields = dict(id=pack.APP_ID, version=version, channel=channel, os=os_name, rid=rid, machineArchitecture=arch)
        xml = "<package><metadata>" + "".join(f"<{k}>{v}</{k}>" for k,v in fields.items()) + "</metadata></package>"
        with zipfile.ZipFile(full,"w") as z:
            z.writestr(pack.APP_ID+".nuspec",xml)
            z.writestr("lib/app/code.txt","metadata fixture, not executable")
        asset = dict(PackageId=pack.APP_ID,Version=version,Type="Full",FileName=full.name,
                     SHA256=pack.sha256(full).upper(),Size=full.stat().st_size)
        feed=directory/f"releases.{channel}.json"
        pack.write_json(feed,{"Assets":[asset]})
        return full,feed,asset

    def test_versions_channels_and_official_feed(self):
        self.assertEqual(pack.normalize_version("1.02.36"),"1.2.36")
        self.assertEqual(pack.feed_base("preview"),"https://github.com/danrac/AetherFlow-Standalone/releases/download/updates-preview")
        self.assertEqual(pack.package_name("1.02.36","win-x64-preview"),"AetherFlowStudio-1.2.36-win-x64-preview-full.nupkg")
        for bad in ("../preview","win-x86","https://evil.test"):
            with self.assertRaises(ValueError): pack.channel(bad,"preview")
        for bad in ("1.2","1.2.3/evil","1.2.3?x","1.2.3+url"):
            with self.assertRaises(ValueError): pack.normalize_version(bad)

    def test_real_platform_identity_and_uppercase_sha_contract(self):
        with tempfile.TemporaryDirectory() as d:
            for rid in pack.PLATFORMS:
                directory=Path(d)/rid;directory.mkdir()
                self.fixture(directory,rid)
                pack.verify_outputs(directory,rid,"preview","1.02.36")

    def test_foreign_feed_and_corrupt_package_refused(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);full,feed,asset=self.fixture(root)
            for key,value in [("PackageId","Other"),("FileName","../other.nupkg"),("Size",1),("SHA256","0"*64),("Type","Delta")]:
                changed=dict(asset);changed[key]=value;pack.write_json(feed,{"Assets":[changed]})
                with self.subTest(key=key),self.assertRaises(ValueError):pack.verify_outputs(root,"win-x64","preview","1.2.36")
            pack.write_json(feed,{"Assets":[asset]});full.write_bytes(b"corrupt")
            with self.assertRaises(ValueError):pack.verify_outputs(root,"win-x64","preview","1.2.36")

    def test_model_weights_and_escaping_archive_paths_refused(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);(root/"checkpoint.safetensors").write_bytes(b"test")
            with self.assertRaises(ValueError):pack.audit_payload(root)
        for path in ("../escape","/absolute","C:/drive","x:stream","a\\b"):
            with self.assertRaises(ValueError):pack.safe_member(path)

    def test_nested_archives_are_inspected_without_extracting_test_paths(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d); nested=root/"stdlib-fixture.zip"
            with zipfile.ZipFile(nested,"w") as archive:
                archive.writestr("a\\b\\c", "CPython archive-path fixture")
                archive.writestr("../example.txt", "never extracted")
            pack.audit_payload(root)
            self.assertFalse((root.parent/"example.txt").exists())
            for name in ("folder\\weights.safetensors", "../weights.gguf"):
                with zipfile.ZipFile(nested,"w") as archive:
                    archive.writestr(name,"model fixture")
                with self.subTest(name=name), self.assertRaises(ValueError):
                    pack.audit_payload(root)

    def test_install_root_is_disjoint_from_models_and_preferences(self):
        base=PureWindowsPath("C:/Users/disposable/AppData/Local")
        install=base/pack.APP_ID
        models=base/"AetherFlow/Models"
        preferences=base/"AetherFlow/preferences.json"
        self.assertFalse(models.is_relative_to(install))
        self.assertFalse(preferences.is_relative_to(install))
        self.assertNotEqual(pack.APP_ID,"AetherFlow")

    @unittest.skipIf(os.name == "nt", "Mac full-package symlink restoration")
    def test_symlink_records_restore_only_inside_mac_app(self):
        with tempfile.TemporaryDirectory() as d:
            app=Path(d)/"Fixture.app";app.mkdir();(app/"target").write_text("x",encoding="utf-8")
            (app/"link.__symlink").write_text("target/",encoding="utf-8")
            pack.restore_velopack_links(app)
            self.assertTrue((app/"link").is_symlink())
            self.assertEqual(os.readlink(app/"link"),"target")
            (app/"escape.__symlink").write_text("../../outside",encoding="utf-8")
            with self.assertRaises(ValueError):pack.restore_velopack_links(app)

    def test_unsigned_fixtures_cannot_publish(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);pack.write_json(root/"APP-UPDATE-MANIFEST.json",dict(testing_only=True,models_included=False,sdk_bootstrap_check_skipped=False))
            with self.assertRaises(ValueError),patch.object(pack,"run",side_effect=AssertionError("network reached")):
                pack.mirror(types.SimpleNamespace(packages=root,acceptance=root/"none",canonical_tag="v1.2.36"))

    def test_unsigned_preview_permission_cannot_reach_stable_or_mac(self):
        for rid,track in [("win-x64","stable"),("osx-arm64","preview")]:
            with self.assertRaises(ValueError):
                pack.build(types.SimpleNamespace(platform=rid,track=track,version="1.02.36",allow_unsigned_preview=True))

    def test_package_is_verified_before_own_feed_uploaded_and_other_feed_untouched(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);full,feed,_=self.fixture(root)
            manifest=dict(testing_only=False,unsigned_preview=True,models_included=False,sdk_bootstrap_check_skipped=False,
                          platform="win-x64",track="preview",channel="win-x64-preview",version="1.2.36")
            pack.write_json(root/"APP-UPDATE-MANIFEST.json",manifest)
            proof=dict(status="passed",full_package_sha256=pack.sha256(full),channel=manifest["channel"],version=manifest["version"],native_two_version_update=True,models_preserved=True,preferences_preserved=True,uninstall_preserved_models=True)
            pack.write_json(root/"acceptance.json",proof)
            remote={"releases.osx-arm64-preview.json":dict(name="releases.osx-arm64-preview.json",digest="sha256:other",size=20)}
            calls=[]
            def run(args,timeout=0):
                args=list(map(str,args));calls.append(args)
                if args[1:3]==["release","view"]:
                    if args[3]=="v1.02.36":return json.dumps(dict(isDraft=False,isPrerelease=True,assets=[dict(name=full.name,digest="sha256:"+pack.sha256(full))]))
                    return json.dumps(dict(isDraft=False,assets=list(remote.values())))
                if args[1:3]==["release","upload"]:
                    file=Path(args[4]);remote[file.name]=dict(name=file.name,digest="sha256:"+pack.sha256(file),size=file.stat().st_size);return ""
                raise AssertionError(args)
            with patch.object(pack,"run",side_effect=run):
                pack.mirror(types.SimpleNamespace(packages=root,acceptance=root/"acceptance.json",canonical_tag="v1.02.36"))
            uploads=[Path(c[4]).name for c in calls if c[1:3]==["release","upload"]]
            self.assertEqual(uploads,[full.name,feed.name])
            self.assertEqual(remote["releases.osx-arm64-preview.json"]["digest"],"sha256:other")


if __name__ == "__main__":unittest.main()
