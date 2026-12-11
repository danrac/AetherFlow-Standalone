//! Clean-system acceptance through production Runtime Manager/job APIs.
//! Copy this executable into a test app's Contents/MacOS before signing, next
//! to the shipping Resources/generation adapters. No source/development roots
//! or system Python are used. This is a CLI API harness, not live UI acceptance.
use aetherflow_headless::{app_profile, generation, language, runtime_locations as runtime};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
const MAX_JSON: usize = 1_048_576;
const PHRASE: &str = "Hello world. This is our shared story. Thank you for watching.";
static PROGRESS_EVENTS: AtomicUsize = AtomicUsize::new(0);
type R<T> = Result<T, String>;

fn emit(value: &Value) -> R<()> {
    let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_JSON {
        return Err("Acceptance JSON event exceeds 1 MiB".into());
    }
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(&bytes)
        .and_then(|_| stdout.write_all(b"\n"))
        .map_err(|e| e.to_string())
}
fn progress(value: Value) {
    if PROGRESS_EVENTS.fetch_add(1, Ordering::Relaxed) < 400 {
        let _ = emit(&json!({"event":"progress","data":value}));
    }
}
fn digest(bytes: &[u8]) -> String {
    aetherflow_headless::particle_bake::sha256(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
fn bounded_bytes(path: &Path, limit: usize) -> R<Vec<u8>> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Acceptance artifact must be a regular file".into());
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err(format!(
            "Acceptance artifact exceeds bounded read limit: {}",
            path.display()
        ));
    }
    Ok(bytes)
}
fn hash(path: &Path) -> R<String> {
    Ok(digest(&bounded_bytes(path, 256 * 1024 * 1024)?))
}
fn receipt_summary() -> R<Value> {
    let root = runtime::default_models_root()?;
    let path = root
        .parent()
        .ok_or("Missing application data parent")?
        .join("runtime-locations.json");
    if !path.exists() {
        return Ok(json!({"path":path,"exists":false}));
    }
    let receipt_bytes = bounded_bytes(&path, 8 * 1024 * 1024)?;
    let receipt: Value = serde_json::from_slice(&receipt_bytes).map_err(|e| e.to_string())?;
    let components=receipt.get("verification_receipts").and_then(Value::as_object).map(|entries| entries.iter().map(|(id,r)| {
        json!({"id":id,"path":r["path"],"component_digest":r["component_digest"],"file_stamp_count":r["file_stamps"].as_array().map(Vec::len),"caption_components":r["caption_components"]})
    }).collect::<Vec<_>>()).unwrap_or_default();
    Ok(json!({"path":path,"sha256":digest(&receipt_bytes),"components":components}))
}
fn snapshot() -> R<Value> {
    let state = runtime::snapshot()?;
    let default = runtime::default_models_root()?;
    if state.models_root.as_ref() != Some(&default) {
        return Err("Clean-system harness refuses a custom model library".into());
    }
    for component in &state.components {
        if component
            .path
            .as_ref()
            .is_some_and(|path| !path.starts_with(&default))
        {
            return Err(format!(
                "Component {:?} is outside the default per-user library",
                component.id
            ));
        }
    }
    Ok(
        json!({"snapshot":state,"default_models_root":default,"library_exists":default.is_dir(),"receipts":receipt_summary()?}),
    )
}
fn environment() -> R<Value> {
    let forbidden = [
        "AETHERFLOW_GENERATION_DEVELOPMENT_ROOT",
        "AETHERFLOW_LANGUAGE_DEVELOPMENT_ROOT",
        "AETHERFLOW_ROTO_DEVELOPMENT_ROOT",
        "PYTHONHOME",
        "PYTHONPATH",
        "VIRTUAL_ENV",
        "CONDA_PREFIX",
        "PYTORCH_ENABLE_MPS_FALLBACK",
        "DYLD_INSERT_LIBRARIES",
        "DYLD_LIBRARY_PATH",
        "DYLD_FRAMEWORK_PATH",
    ];
    let extra = std::env::vars_os()
        .filter_map(|(name, _)| name.into_string().ok())
        .filter(|name| name.starts_with("AETHERFLOW_") && name != "AETHERFLOW_LOCAL_TEST_PROFILE")
        .collect::<Vec<_>>();
    if !extra.is_empty() {
        return Err(format!(
            "Only the marked profile AETHERFLOW environment variable is allowed: {extra:?}"
        ));
    }
    let present = forbidden
        .into_iter()
        .filter(|name| std::env::var_os(name).is_some())
        .collect::<Vec<_>>();
    if !present.is_empty() {
        return Err(format!(
            "Development/fallback environment is forbidden: {present:?}"
        ));
    }
    app_profile::validate_startup()?;
    std::env::set_var("PATH", "/usr/bin:/bin:/usr/sbin:/sbin");
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    let os = Command::new("/usr/bin/sw_vers")
        .args(["-productVersion"])
        .output()
        .map_err(|e| e.to_string())?;
    Ok(
        json!({"executable":executable,"executable_sha256":hash(&executable)?,"app_version":include_str!("../APP_VERSION").trim(),"os":String::from_utf8_lossy(&os.stdout).trim(),"architecture":std::env::consts::ARCH,"storage_mode":if std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE").is_some(){"marked-test-profile"}else{"normal-per-user-application-support"},"harness_invokes_system_python_or_pip":false,"development_fallback_allowed":false}),
    )
}
fn install(
    id: runtime::ComponentId,
    timeout: Duration,
    cancel_after: Option<Duration>,
) -> R<Value> {
    if id == runtime::ComponentId::Flux2KleinModel {
        bundled_flux_worker()?;
    }
    let before = snapshot()?;
    let cancelled = Arc::new(AtomicBool::new(false));
    let timer = cancelled.clone();
    std::thread::spawn(move || {
        std::thread::sleep(cancel_after.unwrap_or(timeout));
        timer.store(true, Ordering::Release);
    });
    let last = Mutex::new((Instant::now() - Duration::from_secs(3), String::new()));
    let start = Instant::now();
    let result = runtime::install_model_with_progress(id, cancelled.clone(), |p| {
        let mut state = last.lock().unwrap();
        if state.1 != p.phase
            || state.0.elapsed() >= Duration::from_secs(2)
            || p.bytes_total == Some(p.bytes_done)
        {
            progress(
                json!({"component":id,"phase":p.phase,"bytes_done":p.bytes_done,"bytes_total":p.bytes_total}),
            );
            *state = (Instant::now(), p.phase);
        }
    });
    let after = snapshot()?;
    let success = result.is_ok();
    let error = result.as_ref().err().cloned();
    let state = result.ok();
    Ok(
        json!({"ok":success,"component":id,"elapsed_seconds":start.elapsed().as_secs_f64(),"cancel_requested":cancelled.load(Ordering::Acquire),"before":before,"after":after,"installed_snapshot":state,"error":error,"inference_acceptance_claimed":false}),
    )
}
fn wait_language(job: &mut language::Job, timeout: Duration) -> R<Value> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if let Some(event) = job.poll() {
            if let Some(error) = event.get("error") {
                return Err(format!("Caption worker: {error}"));
            }
            if let Some(result) = event.get("result") {
                return Ok(result.clone());
            }
            progress(event);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err("Caption job timed out; dropping the production job terminates its process group".into())
}
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}
fn edit_distance(a: &[String], b: &[String]) -> usize {
    let mut row = (0..=b.len()).collect::<Vec<_>>();
    for (i, left) in a.iter().enumerate() {
        let mut next = vec![i + 1; b.len() + 1];
        for (j, right) in b.iter().enumerate() {
            next[j + 1] = (row[j + 1] + 1)
                .min(next[j] + 1)
                .min(row[j] + usize::from(left != right));
        }
        row = next;
    }
    row[b.len()]
}
fn captions(audio: &Path, timeout: Duration) -> R<Value> {
    let audio = audio.canonicalize().map_err(|e| e.to_string())?;
    let metadata = fs::metadata(&audio).map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() > 64 * 1024 * 1024 {
        return Err("Fixture must be a local audio file <=64 MiB".into());
    }
    let root = runtime::default_models_root()?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let (worker, models) = language::location()?;
    if !worker
        .canonicalize()
        .map_err(|e| e.to_string())?
        .starts_with(&root)
        || !models
            .canonicalize()
            .map_err(|e| e.to_string())?
            .starts_with(&root)
    {
        return Err("Caption job refused a worker/model outside the managed library".into());
    }
    let mut job = language::Job::start(
        &json!({"version":1,"operation":"transcribe","path":audio,"start_ms":0,"end_ms":7000,"destination_ms":500,"language":"en"}),
    )?;
    let transcription = wait_language(&mut job, timeout)?;
    drop(job);
    let parsed: language::ResultData =
        serde_json::from_value(transcription.clone()).map_err(|e| e.to_string())?;
    parsed.validate()?;
    let text = parsed
        .cues
        .iter()
        .map(|cue| cue.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let expected = words(PHRASE);
    let distance = edit_distance(&expected, &words(&text));
    let wer = distance as f64 / expected.len() as f64;
    let timings = !parsed.words.is_empty()
        && parsed.words.iter().all(|word| {
            word.start_ms >= 500 && word.end_ms <= 7500 && word.end_ms >= word.start_ms
        });
    let mut job = language::Job::start(
        &json!({"version":1,"operation":"translate","language":"en","cues":parsed.cues}),
    )?;
    let translated = wait_language(&mut job, timeout)?;
    drop(job);
    let target: language::ResultData =
        serde_json::from_value(translated.clone()).map_err(|e| e.to_string())?;
    target.validate()?;
    let preserved = parsed.cues.len() == target.cues.len()
        && parsed
            .cues
            .iter()
            .zip(&target.cues)
            .all(|(a, b)| a.id == b.id && a.start_ms == b.start_ms && a.end_ms == b.end_ms);
    let spanish = target
        .cues
        .iter()
        .map(|cue| cue.text.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    let ok = wer <= 0.15
        && timings
        && preserved
        && parsed.language == "en"
        && target.language == "es"
        && spanish.contains("historia")
        && spanish.contains("gracias");
    Ok(
        json!({"ok":ok,"fixture":audio,"fixture_sha256":hash(&audio)?,"expected_phrase":PHRASE,"word_error_rate":wer,"word_times_in_requested_range":timings,"cue_identity_and_times_preserved":preserved,"worker":worker,"worker_sha256":hash(&worker)?,"models":models,"configured_backend":"ctranslate2-cpu-int8","backend_observation":"enrolled worker configuration and its reported progress; no GPU caption claim","transcription":transcription,"translation":translated,"after":snapshot()?}),
    )
}
fn bundled_flux_worker() -> R<PathBuf> {
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    executable.parent().ok_or("Executable has no parent")?.join("../Resources/generation/flux_node_worker.py").canonicalize().map_err(|_|"Harness must run beside shipping Resources/generation adapters; no development fallback is allowed".into())
}
fn flux(directory: &Path, timeout: Duration) -> R<Value> {
    let worker = bundled_flux_worker()?;
    let root = runtime::default_models_root()?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let provider = runtime::resolve_image_provider()?;
    let provider_paths = match provider {
        runtime::ResolvedImageProvider::Flux2Klein {
            model_root,
            venv_root,
            python,
        } => {
            if [&model_root, &venv_root, &python]
                .iter()
                .any(|p| !p.starts_with(&root))
            {
                return Err("FLUX resolved outside the managed library".into());
            }
            json!({"model_root":model_root,"runtime_root":venv_root,"launcher":python})
        }
        _ => return Err("FLUX is not the selected qualified provider".into()),
    };
    if directory.exists() || !directory.is_absolute() {
        return Err("Choose a new absolute FLUX evidence directory".into());
    }
    fs::create_dir(directory).map_err(|e| e.to_string())?;
    let mut results = Vec::new();
    for expected in runtime::FLUX_NODE_QUALIFICATIONS {
        let out = directory.join(format!("image-{}", expected.width));
        let settings = generation::Settings {
            prompt: expected.prompt.into(),
            seed: expected.seed as u32,
            width: expected.width,
            height: expected.height,
            ..Default::default()
        };
        let mut job = generation::start("image_generate", &settings, &out)?;
        let start = Instant::now();
        let result = loop {
            if start.elapsed() > timeout {
                return Err("FLUX production job timed out".into());
            }
            if let Some(event) = job.poll() {
                if let Some(error) = event.get("error") {
                    return Err(format!("FLUX production job: {error}"));
                }
                if let Some(result) = event.get("result") {
                    break result.clone();
                }
                progress(event);
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        drop(job);
        if result["file"] != "result.png" {
            return Err("FLUX returned an unexpected artifact path".into());
        }
        let png = out.join("result.png");
        let sha = hash(&png)?;
        let dimensions = image::image_dimensions(&png).map_err(|e| e.to_string())?;
        let ok = sha == expected.output_sha256
            && dimensions == (expected.width, expected.height)
            && result["backend"] == "mlx-metal"
            && result["cpu_image_conversion_forbidden"] == true
            && result["image_util_to_pil_calls"] == 1
            && result["steps"] == expected.steps;
        results.push(json!({"ok":ok,"file":png,"sha256":sha,"expected_sha256":expected.output_sha256,"width":dimensions.0,"height":dimensions.1,"elapsed_seconds":start.elapsed().as_secs_f64(),"worker_result":result}));
    }
    Ok(
        json!({"ok":results.iter().all(|r|r["ok"]==true),"bundled_worker":worker,"bundled_worker_sha256":hash(&worker)?,"provider_paths":provider_paths,"jobs":results,"after":snapshot()?}),
    )
}
fn step(name: &str, operation: impl FnOnce() -> R<Value>) -> Value {
    let result = match operation() {
        Ok(value) => json!({"step":name,"ok":value["ok"]!=false,"result":value}),
        Err(error) => json!({"step":name,"ok":false,"error":error}),
    };
    let _ = emit(&json!({"event":"step","data":result}));
    result
}
fn run() -> R<Value> {
    let mut args = std::env::args().skip(1).peekable();
    let mut timeout = Duration::from_secs(1800);
    let mut cancel_after = None;
    while args.peek().is_some_and(|arg| arg.starts_with("--")) {
        let flag = args.next().unwrap();
        let value = args.next().ok_or("Flag value is missing")?;
        match flag.as_str() {
            "--profile" => std::env::set_var("AETHERFLOW_LOCAL_TEST_PROFILE", value),
            "--timeout-seconds" => {
                let n = value.parse::<u64>().map_err(|_| "Invalid timeout")?;
                if !(1..=3600).contains(&n) {
                    return Err("Timeout must be 1..3600 seconds".into());
                }
                timeout = Duration::from_secs(n);
            }
            "--cancel-after-ms" => {
                let n = value
                    .parse::<u64>()
                    .map_err(|_| "Invalid cancellation delay")?;
                if !(1..=60_000).contains(&n) {
                    return Err("Cancellation delay must be 1..60000 ms".into());
                }
                cancel_after = Some(Duration::from_millis(n));
            }
            _ => return Err(format!("Unknown flag {flag}")),
        }
    }
    let mode=args.next().ok_or("Usage: runtime_acceptance [--profile MARKED_PATH] [--timeout-seconds N] [--cancel-after-ms N] snapshot | install sam|flux|runtime|captions | captions AUDIO | flux NEW_DIRECTORY | all NEW_DIRECTORY AUDIO | captions-only AUDIO")?;
    let remaining = args.collect::<Vec<_>>();
    let environment = environment()?;
    emit(&json!({"event":"environment","data":environment}))?;
    snapshot()?;
    let result = match (mode.as_str(), remaining.as_slice()) {
        ("snapshot", []) => snapshot()?,
        ("install", [id]) => {
            let id = match id.as_str() {
                "sam" => runtime::ComponentId::RotoSamSmall,
                "flux" => runtime::ComponentId::Flux2KleinModel,
                "runtime" => runtime::ComponentId::MfluxRuntime,
                "captions" => runtime::ComponentId::CaptionPackage,
                _ => return Err("Unknown component".into()),
            };
            install(id, timeout, cancel_after)?
        }
        ("captions", [audio]) => captions(Path::new(audio), timeout)?,
        ("flux", [directory]) => flux(Path::new(directory), timeout)?,
        ("captions-only", [audio]) => {
            let steps = vec![
                step("install-captions", || {
                    install(runtime::ComponentId::CaptionPackage, timeout, cancel_after)
                }),
                step("caption-jobs", || captions(Path::new(audio), timeout)),
            ];
            json!({"ok":steps.iter().all(|s|s["ok"]==true),"steps":steps})
        }
        ("all", [directory, audio]) => {
            let directory = Path::new(directory);
            let steps = vec![
                step("install-sam", || {
                    install(runtime::ComponentId::RotoSamSmall, timeout, cancel_after)
                }),
                step("install-captions", || {
                    install(runtime::ComponentId::CaptionPackage, timeout, cancel_after)
                }),
                step("caption-jobs", || captions(Path::new(audio), timeout)),
                step("install-flux", || {
                    bundled_flux_worker()?;
                    install(runtime::ComponentId::Flux2KleinModel, timeout, cancel_after)
                }),
                step("flux-jobs", || flux(directory, timeout)),
            ];
            json!({"ok":steps.iter().all(|s|s["ok"]==true),"steps":steps})
        }
        _ => return Err("Wrong command arguments".into()),
    };
    Ok(json!({"ok":result["ok"]!=false,"command":mode,"environment":environment,"result":result}))
}
fn main() {
    let value = match run() {
        Ok(value) => value,
        Err(error) => json!({"ok":false,"error":error}),
    };
    let ok = value["ok"] == true;
    if let Err(error) = emit(&json!({"event":"complete","data":value})) {
        eprintln!("{error}");
        std::process::exit(2);
    }
    if !ok {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn word_error_metric_is_independent_of_punctuation_and_detects_changes() {
        let reference = words(PHRASE);
        assert_eq!(
            edit_distance(
                &reference,
                &words("hello world this is our shared story thank you for watching")
            ),
            0
        );
        assert_eq!(edit_distance(&words("a b c"), &words("a c")), 1);
        assert_eq!(edit_distance(&words("a b"), &words("a z")), 1);
    }
}
