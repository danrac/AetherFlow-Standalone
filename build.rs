use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

#[path = "native/updater/config.rs"]
mod sparkle_config;

fn main() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let meshopt=root.join("vendor/meshoptimizer");
    println!("cargo:rerun-if-changed={}",meshopt.display());
    cc::Build::new().cpp(true).file(meshopt.join("simplifier.cpp")).include(&meshopt)
        .flag_if_supported("-std=c++11").compile("meshoptimizer");
    let manifold=root.join("vendor/manifold");
    println!("cargo:rerun-if-changed={}",manifold.display());
    println!("cargo:rerun-if-changed={}",root.join("native/manifold").display());
    let mut build=cc::Build::new();
    build.cpp(true).std("c++17").define("MANIFOLD_PAR",Some("-1"))
        .include(manifold.join("include")).include(root.join("native/manifold"))
        .file(root.join("native/manifold/boolean_bridge.cpp"))
        .flag_if_supported("-ffp-contract=off").flag_if_supported("/fp:strict");
    for name in ["boolean3","boolean_result","constructors","csg_tree","edge_op","face_op","impl","manifold","polygon","properties","quickhull","sdf","smoothing","sort","subdivision","tree2d"]{
        build.file(manifold.join("src").join(format!("{name}.cpp")));
    }
    build.compile("afs_manifold");
    let registry = root.join("native/sandbox/workers.tsv");
    println!("cargo:rerun-if-changed={}", registry.display());
    let mut generated = String::from("&[\n");
    let mut seen = std::collections::BTreeSet::new();
    let text = fs::read_to_string(&registry).expect("read sandbox worker registry");
    for (line_number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = line.split('|').collect();
        assert_eq!(
            fields.len(),
            4,
            "bad worker registry row {}",
            line_number + 1
        );
        let [id, folder, script, argument] = [fields[0], fields[1], fields[2], fields[3]];
        assert!(seen.insert(id), "duplicate sandbox worker ID {id}");
        for path in [folder, script] {
            assert!(
                !path.is_empty() && !path.contains('/') && !path.contains(".."),
                "unsafe worker registry path {path}"
            );
        }
        let package = root.join("examples/plugins").join(folder);
        let manifest_path = package.join("aetherflow-effect.json");
        let script_path = package.join(script);
        println!("cargo:rerun-if-changed={}", manifest_path.display());
        println!("cargo:rerun-if-changed={}", script_path.display());
        let manifest_text = fs::read_to_string(&manifest_path).expect("read enrolled manifest");
        let manifest: Value =
            serde_json::from_str(&manifest_text).expect("parse enrolled manifest");
        assert_eq!(manifest["id"], id, "registry ID does not match {folder}");
        let implementation = &manifest["implementation"];
        assert_eq!(
            implementation["version"], 1,
            "unsupported worker version {id}"
        );
        assert!(
            implementation["kind"] == "worker.stdio.v1"
                || implementation["kind"] == "worker.stdio.persistent.v1",
            "non-frame implementation enrolled: {id}"
        );
        let args = implementation["args"].as_array().expect("worker args");
        assert_eq!(
            args.first().and_then(Value::as_str),
            Some(script),
            "script mismatch {id}"
        );
        assert_eq!(
            args.len(),
            if argument.is_empty() { 1 } else { 2 },
            "worker arg count mismatch {id}"
        );
        if !argument.is_empty() {
            assert_eq!(
                args[1].as_str(),
                Some(argument),
                "worker argument mismatch {id}"
            );
        }
        assert!(
            script_path.is_file(),
            "missing enrolled worker script {}",
            script_path.display()
        );
        let manifest_literal = format!("{}", manifest_path.display());
        let script_literal = format!("{}", script_path.display());
        generated.push_str(&format!(
            "    EnrolledFrameWorker {{ id: {id:?}, folder: {folder:?}, script_name: {script:?}, manifest: include_str!({manifest_literal:?}), script: include_str!({script_literal:?}) }},\n"
        ));
    }
    generated.push_str("]\n");
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    fs::write(output.join("enrolled_frame_workers.rs"), generated).expect("write enrollment table");
    generate_gpu_effect_enrollment(&root, &output, &seen);
    configure_sparkle(&root, &output);
}

fn generate_gpu_effect_enrollment(
    root: &Path,
    output: &Path,
    frame_worker_ids: &std::collections::BTreeSet<&str>,
) {
    const MAX_GPU_SHADER_BYTES: u64 = 256 * 1024;
    let registry = root.join("native/gpu/effects.tsv");
    println!("cargo:rerun-if-changed={}", registry.display());
    let text = fs::read_to_string(&registry).expect("read GPU effect registry");
    let mut generated = String::from("&[\n");
    let mut seen = std::collections::BTreeSet::new();
    for (line_number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = line.split('|').collect();
        assert_eq!(
            fields.len(),
            3,
            "bad GPU effect registry row {}",
            line_number + 1
        );
        let [id, folder, shader] = [fields[0], fields[1], fields[2]];
        assert!(seen.insert(id), "duplicate GPU effect ID {id}");
        assert!(
            !frame_worker_ids.contains(id),
            "package ID cannot be enrolled as both a GPU effect and a process worker: {id}"
        );
        for value in [folder, shader] {
            assert!(
                !value.is_empty()
                    && !value.starts_with('.')
                    && !value.contains('/')
                    && !value.contains('\\')
                    && !value.contains(".."),
                "unsafe GPU effect resource name {value}"
            );
        }
        let package = root.join("examples/plugins").join(folder);
        assert!(
            fs::symlink_metadata(&package)
                .expect("inspect enrolled GPU package")
                .file_type()
                .is_dir(),
            "GPU package must be a plain directory: {}",
            package.display()
        );
        let manifest_path = package.join("aetherflow-effect.json");
        let shader_path = package.join(shader);
        println!("cargo:rerun-if-changed={}", manifest_path.display());
        println!("cargo:rerun-if-changed={}", shader_path.display());
        let manifest_text = fs::read_to_string(&manifest_path).expect("read enrolled GPU manifest");
        let manifest: Value =
            serde_json::from_str(&manifest_text).expect("parse enrolled GPU manifest");
        assert_eq!(
            manifest["id"], id,
            "GPU registry ID does not match {folder}"
        );
        let implementation = &manifest["implementation"];
        let kind = implementation["kind"]
            .as_str()
            .expect("GPU implementation kind");
        assert!(
            kind == "gpu.compute.wgsl.v1" || kind == "gpu.render.particles.v1",
            "unsupported GPU implementation kind {id}"
        );
        assert_eq!(
            implementation["version"], 1,
            "unsupported GPU ABI version {id}"
        );
        assert_eq!(
            implementation["command"], "",
            "GPU package must not declare a command {id}"
        );
        assert!(
            implementation["args"].as_array().is_some_and(Vec::is_empty),
            "GPU package must not declare process args {id}"
        );
        let descriptor = &manifest["gpu"];
        assert_eq!(
            descriptor["shaderPath"], shader,
            "shader path mismatch {id}"
        );
        if kind == "gpu.compute.wgsl.v1" {
            assert_eq!(
                descriptor["entryPoint"], "main",
                "unsupported GPU entry point {id}"
            );
            assert_eq!(
                descriptor["workgroupSize"],
                serde_json::json!([8, 8, 1]),
                "unsupported workgroup size {id}"
            );
            assert_eq!(
                descriptor["abi"], "rgba32f-effect.v1",
                "unsupported GPU ABI {id}"
            );
            assert!(
                descriptor["vertexEntryPoint"].is_null()
                    && descriptor["fragmentEntryPoint"].is_null(),
                "compute effect declares render entries {id}"
            );
            if let Some(passes) = descriptor["passes"].as_array() {
                assert!(
                    !passes.is_empty() && passes.len() <= 8,
                    "invalid GPU pass count {id}"
                );
                for pass in passes {
                    let pass = pass.as_str().expect("GPU pass name");
                    assert!(
                        !pass.is_empty()
                            && pass.len() <= 64
                            && pass.bytes().enumerate().all(|(index, byte)| {
                                if index == 0 {
                                    byte.is_ascii_alphabetic() || byte == b'_'
                                } else {
                                    byte.is_ascii_alphanumeric() || byte == b'_'
                                }
                            }),
                        "invalid GPU pass name {id}"
                    );
                }
            }
        } else {
            assert_eq!(
                id, "com.aetherflow.builtin.particles",
                "unapproved render effect {id}"
            );
            assert_eq!(
                descriptor["abi"], "rgba32f-particles.v1",
                "unsupported particle ABI {id}"
            );
            assert_eq!(
                descriptor["vertexEntryPoint"], "vs_main",
                "unsupported particle vertex entry {id}"
            );
            assert_eq!(
                descriptor["fragmentEntryPoint"], "fs_main",
                "unsupported particle fragment entry {id}"
            );
            assert!(
                descriptor["entryPoint"].is_null()
                    && descriptor["workgroupSize"].is_null()
                    && descriptor["passes"].is_null(),
                "particle render package declares compute fields {id}"
            );
        }
        let shader_metadata =
            fs::symlink_metadata(&shader_path).expect("inspect enrolled GPU shader");
        assert!(
            shader_metadata.file_type().is_file(),
            "GPU shader must be a plain file: {}",
            shader_path.display()
        );
        assert!(
            shader_metadata.len() <= MAX_GPU_SHADER_BYTES,
            "GPU shader exceeds the host source limit: {}",
            shader_path.display()
        );
        let manifest_literal = format!("{}", manifest_path.display());
        let shader_literal = format!("{}", shader_path.display());
        generated.push_str(&format!(
            "    EnrolledGpuEffect {{ id: {id:?}, folder: {folder:?}, shader_name: {shader:?}, manifest: include_str!({manifest_literal:?}), shader: include_str!({shader_literal:?}) }},\n"
        ));
    }
    generated.push_str("]\n");
    fs::write(output.join("enrolled_gpu_effects.rs"), generated)
        .expect("write GPU effect enrollment table");
}

fn configure_sparkle(root: &Path, output: &Path) {
    const FRAMEWORK_ENV: &str = "AETHERFLOW_SPARKLE_FRAMEWORK_DIR";
    const FEED_ENV: &str = "AETHERFLOW_SPARKLE_FEED_URL";
    const KEY_ENV: &str = "AETHERFLOW_SPARKLE_PUBLIC_KEY";
    for variable in [FRAMEWORK_ENV, FEED_ENV, KEY_ENV] {
        println!("cargo:rerun-if-env-changed={variable}");
    }
    println!("cargo:rustc-check-cfg=cfg(afs_sparkle)");
    println!("cargo:rerun-if-changed=native/updater/config.rs");
    println!("cargo:rerun-if-changed=native/updater/sparkle_bridge.m");
    let framework_setting = env::var_os(FRAMEWORK_ENV);
    let read_setting = |name: &str| -> Option<String> {
        env::var_os(name).map(|value| {
            value
                .into_string()
                .unwrap_or_else(|_| panic!("{name} must contain valid Unicode"))
        })
    };
    let feed = read_setting(FEED_ENV);
    let public_key = read_setting(KEY_ENV);
    if framework_setting.is_none() && feed.is_none() && public_key.is_none() {
        fs::write(
            output.join("sparkle_build_config.rs"),
            "pub const FEED_URL: Option<&str> = None;\npub const PUBLIC_KEY: Option<&str> = None;\n",
        )
        .expect("write disabled Sparkle build configuration");
        return;
    }
    let framework_setting = framework_setting
        .expect("Sparkle configured: AETHERFLOW_SPARKLE_FRAMEWORK_DIR is required");
    let feed = feed.expect("Sparkle configured: AETHERFLOW_SPARKLE_FEED_URL is required");
    let public_key =
        public_key.expect("Sparkle configured: AETHERFLOW_SPARKLE_PUBLIC_KEY is required");
    assert!(
        env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos"),
        "Sparkle is only supported for macOS targets"
    );
    assert!(
        sparkle_config::valid_feed_url(&feed),
        "Sparkle feed must be a credential-free HTTPS URL with a host"
    );
    assert!(
        sparkle_config::valid_ed25519_public_key(&public_key),
        "Sparkle public key must be canonical base64 for exactly 32 bytes"
    );

    let configured_path = PathBuf::from(framework_setting);
    let framework = if configured_path
        .file_name()
        .is_some_and(|name| name == "Sparkle.framework")
    {
        configured_path
    } else {
        configured_path.join("Sparkle.framework")
    };
    let framework = framework
        .canonicalize()
        .expect("configured Sparkle.framework directory must exist");
    assert!(
        framework.join("Versions/B/Sparkle").is_file()
            && framework.join("Headers/Sparkle.h").is_file(),
        "configured path is not the pinned Sparkle.framework layout"
    );
    let archive_marker = framework
        .parent()
        .expect("Sparkle cache directory")
        .join("ARCHIVE-SHA256.txt");
    let marker = fs::read_to_string(&archive_marker).expect(
        "Sparkle cache must include verified ARCHIVE-SHA256.txt from tools/fetch_sparkle.py",
    );
    assert!(
        marker.starts_with(&format!(
            "{}  Sparkle-2.10.0.tar.xz",
            sparkle_config::SPARKLE_ARCHIVE_SHA256
        )),
        "Sparkle cache marker does not match the pinned archive"
    );
    let cache = framework.parent().expect("Sparkle cache directory");
    println!(
        "cargo:rerun-if-changed={}",
        cache.join("Sparkle-2.10.0.tar.xz").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        cache.join("TREE-INVENTORY.json").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        root.join("tools/fetch_sparkle.py").display()
    );
    let verification = Command::new("python3")
        .arg(root.join("tools/fetch_sparkle.py"))
        .arg("--verify-cache")
        .arg(cache)
        .current_dir(root)
        .status()
        .expect("verify configured Sparkle cache against the pinned archive");
    assert!(
        verification.success(),
        "configured Sparkle framework differs from the pinned archive"
    );
    assert_eq!(
        fs::read(root.join("native/updater/Sparkle-LICENSE.txt"))
            .expect("read bundled Sparkle license"),
        fs::read(cache.join("LICENSE")).expect("read pinned archive license"),
        "bundled Sparkle license differs from the pinned archive"
    );
    println!(
        "cargo:rerun-if-changed={}",
        root.join("native/updater/Sparkle-LICENSE.txt").display()
    );
    let version_plist = framework.join("Versions/B/Resources/Info.plist");
    let version = Command::new("/usr/libexec/PlistBuddy")
        .arg("-c")
        .arg("Print :CFBundleShortVersionString")
        .arg(&version_plist)
        .output()
        .expect("read Sparkle framework version");
    assert!(
        version.status.success() && String::from_utf8_lossy(&version.stdout).trim() == "2.10.0",
        "configured framework is not Sparkle 2.10.0"
    );
    let signature = Command::new("/usr/bin/codesign")
        .arg("--verify")
        .arg("--deep")
        .arg("--strict")
        .arg(&framework)
        .status()
        .expect("verify Sparkle framework signature");
    assert!(
        signature.success(),
        "Sparkle framework signature verification failed"
    );
    let license = root.join("native/updater/Sparkle-LICENSE.txt");
    assert!(license.is_file(), "Sparkle license file is missing");

    let object = output.join("sparkle_bridge.o");
    let library = output.join("libafs_sparkle_bridge.a");
    let modules_cache = output.join("clang-modules");
    fs::create_dir_all(&modules_cache).expect("create local Clang module cache");
    let framework_search = framework.parent().expect("framework parent");
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").expect("target arch");
    let target = format!("{target_arch}-apple-macos12.0");
    let status = Command::new("/usr/bin/clang")
        .args(["-fobjc-arc", "-fmodules", "-Werror", "-target", &target])
        .arg(format!("-fmodules-cache-path={}", modules_cache.display()))
        .arg(format!("-F{}", framework_search.display()))
        .arg(format!("-I{}", framework.join("Headers").display()))
        .args(["-c", "native/updater/sparkle_bridge.m", "-o"])
        .arg(&object)
        .current_dir(root)
        .status()
        .expect("run clang for the Sparkle bridge");
    assert!(status.success(), "failed to compile the Sparkle bridge");
    let status = Command::new("/usr/bin/ar")
        .arg("crs")
        .arg(&library)
        .arg(&object)
        .status()
        .expect("create Sparkle bridge archive");
    assert!(status.success(), "failed to archive the Sparkle bridge");

    println!("cargo:rustc-cfg=afs_sparkle");
    println!(
        "cargo:rerun-if-changed={}",
        framework.join("Versions/B/Sparkle").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        framework.join("Headers/Sparkle.h").display()
    );
    println!("cargo:rerun-if-changed={}", framework.display());
    println!("cargo:rerun-if-changed={}", archive_marker.display());
    println!(
        "cargo:rustc-link-arg-bin=aetherflow-studio=-L{}",
        output.display()
    );
    println!(
        "cargo:rustc-link-arg-bin=aetherflow-studio=-F{}",
        framework_search.display()
    );
    println!("cargo:rustc-link-arg-bin=aetherflow-studio=-lafs_sparkle_bridge");
    println!("cargo:rustc-link-arg-bin=aetherflow-studio=-framework");
    println!("cargo:rustc-link-arg-bin=aetherflow-studio=Sparkle");
    println!("cargo:rustc-link-arg-bin=aetherflow-studio=-framework");
    println!("cargo:rustc-link-arg-bin=aetherflow-studio=AppKit");
    println!(
        "cargo:rustc-link-arg-bin=aetherflow-studio=-Wl,-rpath,@executable_path/../Frameworks"
    );
    let feed_literal = format!("{feed:?}");
    let key_literal = format!("{public_key:?}");
    fs::write(
        output.join("sparkle_build_config.rs"),
        format!(
            "pub const FEED_URL: Option<&str> = Some({feed_literal});\npub const PUBLIC_KEY: Option<&str> = Some({key_literal});\n"
        ),
    )
    .expect("write enabled Sparkle build configuration");
}
