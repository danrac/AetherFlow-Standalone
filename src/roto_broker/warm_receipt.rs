use std::{os::fd::AsRawFd, io::{Read, Seek, SeekFrom, Write}, path::Path, time::Duration};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
const MAX_BYTES: u64=16*1024;
static LOCK: std::sync::Mutex<()>=std::sync::Mutex::new(());
pub(super) fn enabled()->bool {super::LOCAL_COMBINED_ROTO_PINS.is_some() && option_env!("AFS_COMBINED_WARM_RECEIPTS")==Some("1")}
pub(super) fn record(stage:&'static str, elapsed:Duration, sequence:u64, reuse:bool, prewarm:bool, outcome:&'static str) {
    if !enabled() {return;}
    type Row = (&'static str, Duration, u64, bool, bool, &'static str);
    static WRITER: std::sync::OnceLock<Option<std::sync::mpsc::SyncSender<Row>>> =
        std::sync::OnceLock::new();
    let writer = WRITER.get_or_init(|| {
        let (send, recv) = std::sync::mpsc::sync_channel::<Row>(64);
        std::thread::Builder::new().name("roto-receipt".into()).spawn(move || {
            while let Ok((stage,elapsed,sequence,reuse,prewarm,outcome))=recv.recv() {
                let Some(path)=crate::app_profile::local_test_path("roto-warm-receipts-v1.jsonl") else {continue;};
                if path.parent().is_none_or(|parent|parent.canonicalize().ok().as_deref()!=Some(parent)) {continue;}
                let _=append(&path,stage,elapsed,sequence,reuse,prewarm,outcome);
            }
        }).ok().map(|_|send)
    });
    // Optional metrics must never back-pressure actual paint or worker I/O.
    if let Some(writer)=writer {let _=writer.try_send((stage,elapsed,sequence,reuse,prewarm,outcome));}
}
fn append(path:&Path, stage:&str, elapsed:Duration, sequence:u64, reuse:bool, prewarm:bool, outcome:&str)->std::io::Result<()> {
    if !matches!(stage,"entry_model_ready"|"first_view_draw"|"first_stroke_commit"|"worker_job"|"worker_wait"|"broker"|"checkpoint_transfer"|"encoder_lookup"|"encoder_hit"|"worker_prompt"|"worker_prepare"|"host_prep"|"seed_refine"|"host_persist"|"matte_commit"|"stroke_to_provisional_draw"|"stroke_to_exact_draw"|"viewer_prime_frame"|"viewer_primed_frame_hit"|"mps_probe_process"|"mps_probe_reuse"|"warm_enroll"|"warm_owner_wait"|"warm_job_budget_retired"|"host_prores_window"|"checkpoint_verify") ||
        !matches!(outcome,"ok"|"error"|"cancel"|"timeout"|"channel_closed"|"invalid_data") || sequence>8 {return Ok(());}
    let row=format!("{{\"stage\":\"{stage}\",\"ms\":{},\"sequence\":{sequence},\"reuse\":{reuse},\"prewarm\":{prewarm},\"outcome\":\"{outcome}\"}}\n",elapsed.as_millis().min(180_000));
    let _guard=LOCK.lock().map_err(|_|std::io::Error::other("receipt lock unavailable"))?;
    let mut file=std::fs::OpenOptions::new().create(true).read(true).write(true).mode(0o600)
        .custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK).open(path)?;
    // Only a dedicated regular file may be locked. Never wait on another instance.
    if !file.metadata()?.is_file() {return Ok(());}
    if unsafe { libc::flock(file.as_raw_fd(),libc::LOCK_EX|libc::LOCK_NB) } != 0 {return Ok(());}
    let m=file.metadata()?;
    if !m.is_file() || m.nlink()!=1 || m.mode()&0o077!=0 || m.len()>MAX_BYTES {
        return Ok(());
    }
    // A newest-event logical ring; compact to half at high water, not on
    // every write. Operate on the checked, locked descriptor only. A reader
    // racing the optional compaction may see an incomplete tail; writers
    // remove it on the next append. No backup file or limit increase.
    let end=if m.len()==0 {0} else {
        file.seek(SeekFrom::End(-1))?;
        let mut byte=[0;1]; file.read_exact(&mut byte)?;
        if byte[0]==b'\n' && m.len()+row.len() as u64<=MAX_BYTES {
            m.len()
        } else {
            file.rewind()?;
            let mut contents=Vec::new();
            (&mut file).take(MAX_BYTES).read_to_end(&mut contents)?;
            let complete=contents.iter().rposition(|&b|b==b'\n').map_or(0,|i|i+1);
            let cutoff=if complete as u64+row.len() as u64>MAX_BYTES {
                let threshold=complete.saturating_sub((MAX_BYTES/2) as usize);
                contents[threshold..complete].iter().position(|&b|b==b'\n')
                    .map_or(complete,|i| threshold+i+1)
            } else {0};
            let length=(complete-cutoff) as u64;
            if cutoff>0 {
                file.set_len(0)?;
                file.rewind()?;
                file.write_all(&contents[cutoff..complete])?;
            } else {
                file.set_len(length)?;
            }
            length
        }
    };
    file.seek(SeekFrom::Start(end))?;
    file.write_all(row.as_bytes())?;
    Ok(())
}
#[cfg(test)]
#[test]
fn warm_receipt_is_bounded_private_and_rejects_redirects() {
    let root=std::env::temp_dir().join(format!("afs-warm-receipt-test-{}",std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let p=root.join("receipt");
    for i in 0..400 {append(&p,"worker_job",Duration::from_millis(i),1,true,false,"ok").unwrap();}
    let draw_receipt=root.join("draw-receipt");
    for stage in ["stroke_to_provisional_draw", "stroke_to_exact_draw"] {
        append(&draw_receipt,stage,Duration::from_millis(50),0,false,false,"ok").unwrap();
    }
    let draw=std::fs::read_to_string(&draw_receipt).unwrap();
    assert_eq!(draw.lines().count(),2);
    assert!(draw.lines().all(|row| serde_json::from_str::<serde_json::Value>(row).unwrap()["ms"].as_u64() == Some(50)));
    let bytes=std::fs::read(&p).unwrap();
    assert!(bytes.len() as u64<=MAX_BYTES);
    assert!(std::str::from_utf8(&bytes).unwrap().lines().all(|row| serde_json::from_str::<serde_json::Value>(row).unwrap().as_object().unwrap().len()==6));
    let events: Vec<_>=std::str::from_utf8(&bytes).unwrap().lines()
        .map(|row|serde_json::from_str::<serde_json::Value>(row).unwrap()["ms"].as_u64().unwrap()).collect();
    assert_eq!(events.last(),Some(&399));
    assert!(events[0]>0 && events.windows(2).all(|w|w[1]==w[0]+1));
    {
        std::fs::OpenOptions::new().append(true).open(&draw_receipt).unwrap().write_all(b"{interrupted").unwrap();
        append(&draw_receipt,"worker_job",Duration::from_millis(51),1,true,false,"channel_closed").unwrap();
        let repaired=std::fs::read_to_string(&draw_receipt).unwrap();
        assert_eq!(repaired.lines().count(),3);
        assert!(repaired.lines().all(|line| serde_json::from_str::<serde_json::Value>(line).is_ok()));
    }
    let link=root.join("link"); std::os::unix::fs::symlink(&p,&link).unwrap();
    assert!(append(&link,"worker_job",Duration::ZERO,0,false,false,"ok").is_err());
    let hard=root.join("hard"); std::fs::hard_link(&p,&hard).unwrap();
    append(&hard,"worker_job",Duration::ZERO,0,false,false,"ok").unwrap();
    assert_eq!(std::fs::read(&p).unwrap(),bytes);
    std::fs::remove_dir_all(root).unwrap();
}

// Untrusted helper stderr is never retained. Select only known finite scalar
// fields from bounded lines; keep draining even if logging fills or input is long.
pub(super) fn drain_worker_metrics(mut reader: impl std::io::Read) {
    let mut chunk=[0u8;2048];
    let mut line=Vec::with_capacity(512);
    let mut discard=false;
    let mut seq=0;
    while let Ok(n)=reader.read(&mut chunk) {
        if n==0 {break;}
        for &byte in &chunk[..n] {
            if byte==b'\n' {
                if !discard && seq<8 {
                    if let Some(data)=line.strip_prefix(b"ROTO_ENCODER_PROFILE ") {
                        if let Ok(v)=serde_json::from_slice::<serde_json::Value>(data) {
                            let hit=v["exact_encoder_cache_hit"].as_bool()==Some(true);
                            for (key,stage) in [("encoder_seed_lookup_seconds","encoder_lookup"),
                                ("prompt_mask_seconds","worker_prompt"),("prepare_seconds","worker_prepare")] {
                                if let Some(seconds)=v[key].as_f64().filter(|n| (0.0..=180.0).contains(n)) {
                                    record(if stage=="encoder_lookup" && hit {"encoder_hit"} else {stage},Duration::from_secs_f64(seconds),seq,seq>0,false,"ok");
                                }
                            }
                            seq+=1;
                        }
                    }
                }
                line.clear(); discard=false;
            } else if !discard {
                if line.len()==512 {discard=true;} else {line.push(byte);}
            }
        }
    }
}
