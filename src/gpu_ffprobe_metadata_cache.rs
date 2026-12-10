//! Bounded cache for invariant ffprobe stream metadata.
//!
//! Cached payloads are the exact, size-bounded JSON response bytes. Per-frame
//! decode results and PTS are never cached: callers still run FFmpeg and parse
//! that request's `showinfo` output.

use crate::{error, Result};
use serde_json::Value;
#[cfg(test)]
use std::time::Instant;
use std::{
    path::Path,
    sync::{Arc, Mutex, OnceLock},
};

const MAX_ENTRIES: usize = 64;
const MAX_KEY_BYTES: usize = 128 * 1024;
const MAX_VALUE_BYTES: usize = 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 8 * 1024 * 1024;
const ALLOCATION_OVERHEAD_BYTES: usize = 64;
const QUERY_VERSION: &str = "ffprobe-stream-v1";

#[derive(Clone)]
struct Entry {
    key: Arc<str>,
    json: Arc<[u8]>,
    bytes: usize,
}

type Cache = Mutex<Vec<Entry>>;
static CACHE: OnceLock<Cache> = OnceLock::new();

/// Inputs and validity checks that define one metadata-cache lookup.
/// Grouping these together keeps the cache API small and makes it harder to
/// omit one of the source/tool/cancellation guards at a call site.
pub(crate) struct ProbeRequest<'a, G, S, E> {
    source_identity: &'a str,
    tool_identity: &'a str,
    generation: u64,
    generation_now: G,
    cancelled: &'a dyn Fn() -> bool,
    source_valid: S,
    executable_valid: E,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProbeOutcome {
    CacheHit,
    Probed,
    ConcurrentProbeReuse,
}

#[derive(Debug)]
pub(crate) struct ProbeLookup {
    pub(crate) value: Value,
    #[cfg(test)]
    pub(crate) outcome: ProbeOutcome,
    #[cfg(test)]
    pub(crate) probe_wall_ms: f64,
    #[cfg(test)]
    pub(crate) json_bytes: usize,
}

impl<'a, G, S, E> ProbeRequest<'a, G, S, E>
where
    G: Fn() -> u64,
    S: Fn() -> Result<()>,
    E: Fn() -> Result<()>,
{
    pub(crate) fn new(
        source_identity: &'a str,
        tool_identity: &'a str,
        generation: u64,
        generation_now: G,
        cancelled: &'a dyn Fn() -> bool,
        source_valid: S,
        executable_valid: E,
    ) -> Self {
        Self {
            source_identity,
            tool_identity,
            generation,
            generation_now,
            cancelled,
            source_valid,
            executable_valid,
        }
    }
}

/// Return an identity for the actual ffprobe executable selected by the
/// existing resolver. Canonicalizing after resolution avoids treating a bare
/// command name as a relative path and follows symlinks to the actual binary.
pub(crate) fn executable_identity(path: &Path) -> Result<String> {
    let path = std::fs::canonicalize(path).map_err(|io_error| {
        error(
            "MEDIA_ERROR",
            "media.ffprobe",
            &format!("cannot resolve ffprobe executable: {io_error}"),
        )
    })?;
    let metadata = std::fs::metadata(&path).map_err(|io_error| {
        error(
            "MEDIA_ERROR",
            "media.ffprobe",
            &format!("cannot inspect ffprobe executable: {io_error}"),
        )
    })?;
    if !metadata.is_file() {
        return Err(error(
            "MEDIA_ERROR",
            "media.ffprobe",
            "resolved ffprobe path is not a regular file",
        ));
    }
    #[cfg(unix)]
    let platform_identity = {
        use std::os::unix::fs::MetadataExt;
        format!(
            "{}:{}:{}:{}:{}",
            metadata.dev(),
            metadata.ino(),
            metadata.len(),
            metadata.ctime(),
            metadata.ctime_nsec()
        )
    };
    #[cfg(not(unix))]
    let platform_identity = format!("{}:{:?}", metadata.len(), metadata.modified().ok());
    Ok(format!("{}:{platform_identity}", path.display()))
}

/// Probe once per source/tool/query identity. `parse` validates the original
/// JSON/schema using the caller's existing error mapping before either
/// returning or caching it. Cache locking is limited to moving an Arc in/out;
/// the child process and JSON parsing run outside the lock.
pub(crate) fn get_or_probe_with_stats<P, V, G, S, E>(
    request: ProbeRequest<'_, G, S, E>,
    parse: V,
    probe: P,
) -> Result<ProbeLookup>
where
    P: FnOnce() -> Result<Vec<u8>>,
    V: Fn(&[u8]) -> Result<Value>,
    G: Fn() -> u64,
    S: Fn() -> Result<()>,
    E: Fn() -> Result<()>,
{
    get_or_probe_in_with_stats(
        CACHE.get_or_init(|| Mutex::new(Vec::with_capacity(MAX_ENTRIES))),
        request,
        parse,
        probe,
    )
}

#[cfg(test)]
fn get_or_probe_in<P, V, G, S, E>(
    cache: &Cache,
    request: ProbeRequest<'_, G, S, E>,
    parse: V,
    probe: P,
) -> Result<Value>
where
    P: FnOnce() -> Result<Vec<u8>>,
    V: Fn(&[u8]) -> Result<Value>,
    G: Fn() -> u64,
    S: Fn() -> Result<()>,
    E: Fn() -> Result<()>,
{
    get_or_probe_in_with_stats(cache, request, parse, probe).map(|lookup| lookup.value)
}

fn get_or_probe_in_with_stats<P, V, G, S, E>(
    cache: &Cache,
    request: ProbeRequest<'_, G, S, E>,
    parse: V,
    probe: P,
) -> Result<ProbeLookup>
where
    P: FnOnce() -> Result<Vec<u8>>,
    V: Fn(&[u8]) -> Result<Value>,
    G: Fn() -> u64,
    S: Fn() -> Result<()>,
    E: Fn() -> Result<()>,
{
    let ProbeRequest {
        source_identity,
        tool_identity,
        generation,
        generation_now,
        cancelled,
        source_valid,
        executable_valid,
    } = request;
    check_inputs(cancelled, &source_valid, &executable_valid)?;
    let key = format!("{QUERY_VERSION}\n{source_identity}\n{tool_identity}");
    if key.len() <= MAX_KEY_BYTES && generation_now() == generation {
        let cached = {
            let mut cache = cache.lock().map_err(|_| {
                error(
                    "MEDIA_ERROR",
                    "media.ffprobe",
                    "metadata cache lock poisoned",
                )
            })?;
            cache
                .iter()
                .position(|entry| entry.key.as_ref() == key)
                .map(|index| {
                    let entry = cache.remove(index);
                    let json = Arc::clone(&entry.json);
                    cache.push(entry);
                    json
                })
        };
        if let Some(json) = cached {
            check_inputs(cancelled, &source_valid, &executable_valid)?;
            let value = parse(&json)?;
            check_inputs(cancelled, &source_valid, &executable_valid)?;
            return Ok(ProbeLookup {
                value,
                #[cfg(test)]
                outcome: ProbeOutcome::CacheHit,
                #[cfg(test)]
                probe_wall_ms: 0.0,
                #[cfg(test)]
                json_bytes: json.len(),
            });
        }
    }

    #[cfg(test)]
    let probe_started = Instant::now();
    let json = probe()?;
    #[cfg(test)]
    let probe_wall_ms = probe_started.elapsed().as_secs_f64() * 1000.0;
    if json.len() > MAX_VALUE_BYTES {
        return Err(error(
            "LIMIT_EXCEEDED",
            "media.video",
            "ffprobe metadata exceeds limit",
        ));
    }
    let value = parse(&json)?;
    check_inputs(cancelled, &source_valid, &executable_valid)?;
    // Cache purge invalidates insertion but does not cancel valid frame work.
    if generation_now() != generation || key.len() > MAX_KEY_BYTES {
        return Ok(ProbeLookup {
            value,
            #[cfg(test)]
            outcome: ProbeOutcome::Probed,
            #[cfg(test)]
            probe_wall_ms,
            #[cfg(test)]
            json_bytes: json.len(),
        });
    }

    let retained_bytes = key
        .len()
        .saturating_add(json.len())
        .saturating_add(ALLOCATION_OVERHEAD_BYTES);
    if retained_bytes.saturating_add(cache_container_bytes(MAX_ENTRIES)) > MAX_TOTAL_BYTES {
        return Ok(ProbeLookup {
            value,
            #[cfg(test)]
            outcome: ProbeOutcome::Probed,
            #[cfg(test)]
            probe_wall_ms,
            #[cfg(test)]
            json_bytes: json.len(),
        });
    }
    let cache = cache.lock().map_err(|_| {
        error(
            "MEDIA_ERROR",
            "media.ffprobe",
            "metadata cache lock poisoned",
        )
    })?;
    if generation_now() != generation || cancelled() {
        if cancelled() {
            return Err(error("CANCELLED", "media.video", "frame decode cancelled"));
        }
        return Ok(ProbeLookup {
            value,
            #[cfg(test)]
            outcome: ProbeOutcome::Probed,
            #[cfg(test)]
            probe_wall_ms,
            #[cfg(test)]
            json_bytes: json.len(),
        });
    }
    source_valid()?;
    executable_valid()?;
    let mut cache = cache;
    if let Some(index) = cache.iter().position(|entry| entry.key.as_ref() == key) {
        let entry = cache.remove(index);
        let existing = Arc::clone(&entry.json);
        cache.push(entry);
        drop(cache);
        check_inputs(cancelled, &source_valid, &executable_valid)?;
        let cached_value = parse(&existing)?;
        check_inputs(cancelled, &source_valid, &executable_valid)?;
        return Ok(ProbeLookup {
            value: cached_value,
            #[cfg(test)]
            outcome: ProbeOutcome::ConcurrentProbeReuse,
            #[cfg(test)]
            probe_wall_ms,
            #[cfg(test)]
            json_bytes: existing.len(),
        });
    }
    while cache.len() >= MAX_ENTRIES
        || cache
            .iter()
            .map(|entry| entry.bytes)
            .sum::<usize>()
            .saturating_add(retained_bytes)
            .saturating_add(cache_container_bytes(cache.capacity().max(1)))
            > MAX_TOTAL_BYTES
    {
        if cache.is_empty() {
            break;
        }
        cache.remove(0);
    }
    let key: Arc<str> = Arc::from(key);
    #[cfg(test)]
    let json_bytes = json.len();
    let json: Arc<[u8]> = Arc::from(json);
    cache.push(Entry {
        key,
        json,
        bytes: retained_bytes,
    });
    Ok(ProbeLookup {
        value,
        #[cfg(test)]
        outcome: ProbeOutcome::Probed,
        #[cfg(test)]
        probe_wall_ms,
        #[cfg(test)]
        json_bytes,
    })
}

fn cache_container_bytes(capacity: usize) -> usize {
    capacity
        .min(MAX_ENTRIES)
        .saturating_mul(std::mem::size_of::<Entry>())
        .saturating_add(ALLOCATION_OVERHEAD_BYTES)
}

fn check_inputs<S, E>(
    cancelled: &dyn Fn() -> bool,
    source_valid: &S,
    executable_valid: &E,
) -> Result<()>
where
    S: Fn() -> Result<()>,
    E: Fn() -> Result<()>,
{
    if cancelled() {
        return Err(error("CANCELLED", "media.video", "frame decode cancelled"));
    }
    source_valid()?;
    executable_valid()
}

pub(crate) fn clear() {
    if let Some(cache) = CACHE.get() {
        if let Ok(mut cache) = cache.lock() {
            cache.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

    fn valid() -> Result<()> {
        Ok(())
    }

    fn parse_stream(bytes: &[u8]) -> Result<Value> {
        let value: Value = serde_json::from_slice(bytes)
            .map_err(|json_error| crate::error("TEST_PARSE", "ffprobe", &json_error.to_string()))?;
        if value["streams"]
            .as_array()
            .and_then(|streams| streams.first())
            .is_some()
        {
            Ok(value)
        } else {
            Err(crate::error("NO_STREAM", "ffprobe", "no video stream"))
        }
    }

    fn local_cache() -> Cache {
        Mutex::new(Vec::with_capacity(MAX_ENTRIES))
    }

    #[test]
    fn metadata_cache_hits_by_source_and_tool_identity() {
        let cache = local_cache();
        let generation = AtomicU64::new(100);
        let probes = AtomicUsize::new(0);
        let lookup = |source: &str, tool: &str| {
            get_or_probe_in(
                &cache,
                ProbeRequest::new(
                    source,
                    tool,
                    generation.load(Ordering::SeqCst),
                    || generation.load(Ordering::SeqCst),
                    &|| false,
                    valid,
                    valid,
                ),
                parse_stream,
                || {
                    probes.fetch_add(1, Ordering::SeqCst);
                    Ok(br#"{"streams":[{"width":1920}]}"#.to_vec())
                },
            )
            .unwrap()
        };
        assert_eq!(lookup("source-a", "tool-a"), lookup("source-a", "tool-a"));
        assert_eq!(probes.load(Ordering::SeqCst), 1);
        let cancelled_hit = get_or_probe_in(
            &cache,
            ProbeRequest::new(
                "source-a",
                "tool-a",
                generation.load(Ordering::SeqCst),
                || generation.load(Ordering::SeqCst),
                &|| true,
                valid,
                valid,
            ),
            parse_stream,
            || panic!("cancelled cache hit must not launch ffprobe"),
        );
        assert_eq!(cancelled_hit.unwrap_err().code, "CANCELLED");
        let _ = lookup("source-b", "tool-a");
        let _ = lookup("source-a", "tool-b");
        assert_eq!(probes.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn cache_lookup_reports_probe_and_hit_without_changing_metadata() {
        let cache = local_cache();
        let request =
            || ProbeRequest::new("telemetry-source", "tool", 0, || 0, &|| false, valid, valid);
        let mut probes = 0;
        let miss = get_or_probe_in_with_stats(&cache, request(), parse_stream, || {
            probes += 1;
            Ok(br#"{"streams":[{"width":17}] }"#.to_vec())
        })
        .unwrap();
        assert_eq!(miss.outcome, ProbeOutcome::Probed);
        assert_eq!(miss.value["streams"][0]["width"], 17);
        let hit = get_or_probe_in_with_stats(&cache, request(), parse_stream, || {
            probes += 1;
            Ok(Vec::new())
        })
        .unwrap();
        assert_eq!(hit.outcome, ProbeOutcome::CacheHit);
        assert_eq!(hit.probe_wall_ms, 0.0);
        assert_eq!(hit.json_bytes, miss.json_bytes);
        assert_eq!(hit.value, miss.value);
        assert_eq!(probes, 1);
    }

    #[test]
    fn cancellation_during_cached_json_parse_prevents_return() {
        let cache = local_cache();
        let cancelled = std::sync::atomic::AtomicBool::new(false);
        let probes = AtomicUsize::new(0);
        get_or_probe_in(
            &cache,
            ProbeRequest::new(
                "parse-cancel-source",
                "tool",
                0,
                || 0,
                &|| cancelled.load(Ordering::SeqCst),
                valid,
                valid,
            ),
            parse_stream,
            || {
                probes.fetch_add(1, Ordering::SeqCst);
                Ok(br#"{"streams":[{"width":1}]}"#.to_vec())
            },
        )
        .unwrap();
        let result = get_or_probe_in(
            &cache,
            ProbeRequest::new(
                "parse-cancel-source",
                "tool",
                0,
                || 0,
                &|| cancelled.load(Ordering::SeqCst),
                valid,
                valid,
            ),
            |bytes| {
                cancelled.store(true, Ordering::SeqCst);
                parse_stream(bytes)
            },
            || panic!("cache hit must not start a second probe"),
        );
        assert_eq!(result.unwrap_err().code, "CANCELLED");
        assert_eq!(probes.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn cancellation_during_concurrent_duplicate_parse_prevents_return() {
        use std::sync::{atomic::AtomicBool, Barrier};

        let cache = Arc::new(local_cache());
        let barrier = Arc::new(Barrier::new(2));
        let run = |cache: Arc<Cache>, barrier: Arc<Barrier>| {
            std::thread::spawn(move || {
                let cancelled = AtomicBool::new(false);
                let parse_calls = AtomicUsize::new(0);
                get_or_probe_in(
                    &cache,
                    ProbeRequest::new(
                        "concurrent-duplicate-source",
                        "tool",
                        0,
                        || 0,
                        &|| cancelled.load(Ordering::SeqCst),
                        valid,
                        valid,
                    ),
                    |bytes| {
                        let value = parse_stream(bytes)?;
                        if parse_calls.fetch_add(1, Ordering::SeqCst) == 1 {
                            cancelled.store(true, Ordering::SeqCst);
                        }
                        Ok(value)
                    },
                    || {
                        barrier.wait();
                        Ok(br#"{"streams":[{"width":1}]}"#.to_vec())
                    },
                )
            })
        };
        let first = run(Arc::clone(&cache), Arc::clone(&barrier));
        let second = run(cache, barrier);
        let outcomes = [first.join().unwrap(), second.join().unwrap()];
        assert_eq!(
            outcomes
                .iter()
                .filter(|outcome| outcome.as_ref().is_ok())
                .count(),
            1
        );
        assert_eq!(
            outcomes
                .iter()
                .filter_map(|outcome| outcome.as_ref().err())
                .filter(|failure| failure.code == "CANCELLED")
                .count(),
            1
        );
    }

    #[test]
    fn cache_is_lru_bounded_by_entries_and_exact_payload_budget() {
        let cache = local_cache();
        for index in 0..(MAX_ENTRIES + 1) {
            let source = format!("entry-{index}");
            get_or_probe_in(
                &cache,
                ProbeRequest::new(&source, "tool", 0, || 0, &|| false, valid, valid),
                parse_stream,
                || Ok(br#"{"streams":[{"width":1}]}"#.to_vec()),
            )
            .unwrap();
        }
        let cache = cache.lock().unwrap();
        assert_eq!(cache.len(), MAX_ENTRIES);
        assert!(cache_usage(&cache, MAX_ENTRIES) <= MAX_TOTAL_BYTES);

        let byte_limited_cache = local_cache();
        let large_identity = "s".repeat(131_000);
        for index in 0..MAX_ENTRIES {
            let source = format!("{large_identity}{index}");
            get_or_probe_in(
                &byte_limited_cache,
                ProbeRequest::new(&source, "tool", 0, || 0, &|| false, valid, valid),
                parse_stream,
                || Ok(br#"{"streams":[{"width":1}]}"#.to_vec()),
            )
            .unwrap();
        }
        let byte_limited_cache = byte_limited_cache.lock().unwrap();
        assert!(byte_limited_cache.len() < MAX_ENTRIES);
        assert!(cache_usage(&byte_limited_cache, MAX_ENTRIES) <= MAX_TOTAL_BYTES);

        let oversized_cache = local_cache();
        let large_identity = "s".repeat(MAX_KEY_BYTES);
        let probes = AtomicUsize::new(0);
        for _ in 0..2 {
            get_or_probe_in(
                &oversized_cache,
                ProbeRequest::new(&large_identity, "tool", 0, || 0, &|| false, valid, valid),
                parse_stream,
                || {
                    probes.fetch_add(1, Ordering::SeqCst);
                    Ok(br#"{"streams":[{"width":1}]}"#.to_vec())
                },
            )
            .unwrap();
        }
        assert_eq!(probes.load(Ordering::SeqCst), 2);
        assert!(oversized_cache.lock().unwrap().is_empty());
    }

    fn cache_usage(cache: &[Entry], capacity: usize) -> usize {
        cache_container_bytes(capacity)
            .saturating_add(cache.iter().map(|entry| entry.bytes).sum::<usize>())
    }

    #[test]
    fn cancellation_and_purge_during_probe_do_not_publish() {
        let cache = local_cache();
        let generation = AtomicU64::new(200);
        let probes = AtomicUsize::new(0);
        let cancelled = std::sync::atomic::AtomicBool::new(false);
        let result = get_or_probe_in(
            &cache,
            ProbeRequest::new(
                "cancel-after-probe",
                "tool",
                200,
                || generation.load(Ordering::SeqCst),
                &|| cancelled.load(Ordering::SeqCst),
                valid,
                valid,
            ),
            parse_stream,
            || {
                probes.fetch_add(1, Ordering::SeqCst);
                cancelled.store(true, Ordering::SeqCst);
                Ok(br#"{"streams":[{"width":1}]}"#.to_vec())
            },
        );
        assert_eq!(result.unwrap_err().code, "CANCELLED");
        assert!(cache.lock().unwrap().is_empty());

        cancelled.store(false, Ordering::SeqCst);
        let _ = get_or_probe_in(
            &cache,
            ProbeRequest::new(
                "purged-during-probe",
                "tool",
                200,
                || generation.load(Ordering::SeqCst),
                &|| false,
                valid,
                valid,
            ),
            parse_stream,
            || {
                probes.fetch_add(1, Ordering::SeqCst);
                generation.fetch_add(1, Ordering::SeqCst);
                Ok(br#"{"streams":[{"width":1}]}"#.to_vec())
            },
        )
        .unwrap();
        assert!(cache.lock().unwrap().is_empty());
        assert_eq!(probes.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn invalid_json_and_invalid_stream_shape_are_not_cached() {
        let cache = local_cache();
        for payload in [b"{".as_slice(), br#"{"streams":[]}"#] {
            for _ in 0..2 {
                let result = get_or_probe_in(
                    &cache,
                    ProbeRequest::new("invalid-payload", "tool", 0, || 0, &|| false, valid, valid),
                    parse_stream,
                    || Ok(payload.to_vec()),
                );
                assert!(result.is_err());
            }
        }
        assert!(cache.lock().unwrap().is_empty());
    }

    #[test]
    fn executable_identity_tracks_same_path_replacement() {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "afs-ffprobe-tool-identity-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, b"tool-a").unwrap();
        let first = executable_identity(&path).unwrap();
        let cache = local_cache();
        let probes = AtomicUsize::new(0);
        get_or_probe_in(
            &cache,
            ProbeRequest::new("source", &first, 0, || 0, &|| false, valid, valid),
            parse_stream,
            || {
                probes.fetch_add(1, Ordering::SeqCst);
                Ok(br#"{"streams":[{"width":1}]}"#.to_vec())
            },
        )
        .unwrap();
        std::fs::write(&path, b"tool-b").unwrap();
        let second = executable_identity(&path).unwrap();
        assert_ne!(first, second);
        get_or_probe_in(
            &cache,
            ProbeRequest::new("source", &second, 0, || 0, &|| false, valid, valid),
            parse_stream,
            || {
                probes.fetch_add(1, Ordering::SeqCst);
                Ok(br#"{"streams":[{"width":1}]}"#.to_vec())
            },
        )
        .unwrap();
        assert_eq!(probes.load(Ordering::SeqCst), 2);
        let _ = std::fs::remove_file(path);
    }

    #[cfg(unix)]
    #[test]
    fn source_identity_distinguishes_same_length_replacement() {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "afs-ffprobe-source-identity-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let replacement = path.with_extension("replacement");
        std::fs::write(&path, b"frame-a").unwrap();
        std::fs::write(&replacement, b"frame-b").unwrap();
        let first = crate::media::gpu_source_cache_key(&path).unwrap();
        let cache = local_cache();
        let probes = AtomicUsize::new(0);
        let lookup = |identity: &str| {
            get_or_probe_in(
                &cache,
                ProbeRequest::new(identity, "tool", 0, || 0, &|| false, valid, valid),
                parse_stream,
                || {
                    probes.fetch_add(1, Ordering::SeqCst);
                    Ok(br#"{"streams":[{"width":1}]}"#.to_vec())
                },
            )
            .unwrap()
        };
        let _ = lookup(&first);
        std::fs::rename(&replacement, &path).unwrap();
        let second = crate::media::gpu_source_cache_key(&path).unwrap();
        assert_ne!(first, second);
        let _ = lookup(&second);
        assert_eq!(probes.load(Ordering::SeqCst), 2);
        let _ = std::fs::remove_file(path);
    }
}
