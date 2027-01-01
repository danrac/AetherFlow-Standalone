//! Explicit local microphone capture and transcription for the assistant draft.
use aetherflow_headless::{language, movie, runtime_locations};
use std::{
    collections::VecDeque,
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const DRAFT_BYTES: usize = 2048;
const MAX_RECORDING_MS: u64 = 60_000;
const MAX_AUDIO_BYTES: u64 = 2_000_000;
const POLL: Duration = Duration::from_millis(30);

enum Event {
    Recording,
    Transcribing,
    Waveform(Vec<f32>),
    Partial(String),
    Finished(Result<String, String>),
}

struct Job {
    stop: mpsc::Sender<()>,
    events: mpsc::Receiver<Event>,
}

#[derive(Default)]
pub(super) struct State {
    job: Option<Job>,
    recording: bool,
    status: &'static str,
    waveform:Vec<f32>,
    partial:String,
    #[cfg(test)]
    test_events:Option<mpsc::Sender<Event>>,
}

impl State {
    pub(super) fn start(&mut self) -> Result<(), String> {
        if self.active() {
            return Err("Finish or cancel the current dictation first.".into());
        }
        let helper = movie::helper().ok_or("The Mac audio helper is unavailable.")?;
        let speech = language::runtime_status();
        if !speech.available(language::Operation::Transcribe) {
            let reason = speech
                .missing_message(language::Operation::Transcribe)
                .unwrap_or("Local transcription is unavailable.");
            return Err(format!(
                "{reason} Type your brief or open Runtime Manager and set up Transcribe under Captions."
            ));
        }
        let (stop, commands) = mpsc::channel();
        let (events, receiver) = mpsc::channel();
        thread::Builder::new()
            .name("assistant-dictation".into())
            .spawn(move || {
                let result = record_and_transcribe(&helper, &commands, &events);
                let _ = events.send(Event::Finished(result));
            })
            .map_err(|error| error.to_string())?;
        self.job = Some(Job {
            stop,
            events: receiver,
        });
        self.waveform.clear();self.partial.clear();
        self.status = "Waiting for microphone";
        Ok(())
    }

    pub(super) fn stop(&mut self) {
        if let Some(job) = &self.job {
            if self.recording {
                let _ = job.stop.send(());
                self.recording = false;
                self.status = "Finishing recording";
            }
        }
    }

    pub(super) fn cancel(&mut self) {
        self.job.take();
        #[cfg(test)] { self.test_events=None; }
        self.recording = false;
        self.waveform.clear();self.partial.clear();
        self.status = "";
    }

    pub(super) fn active(&self) -> bool {
        self.job.is_some()
    }

    pub(super) fn recording(&self) -> bool {
        self.recording
    }

    pub(super) fn status(&self) -> &str {
        self.status
    }

    pub(super) fn waveform(&self)->&[f32]{&self.waveform}
    pub(super) fn partial(&self)->&str{&self.partial}
    #[cfg(test)]
    pub(super) fn test_recording_sample(&mut self, waveform:Vec<f32>, partial:&str){
        self.recording=true;self.waveform=waveform;self.partial=partial.into();
        let (stop,_)=mpsc::channel();let (tx,events)=mpsc::channel();self.test_events=Some(tx);self.job=Some(Job{stop,events});
    }
    pub(super) fn poll(&mut self) -> Option<Result<String, String>> {
        // Drain measured envelope/partial events together rather than
        // allowing a backlog of visual samples to delay final text.
        loop{match self.job.as_ref()?.events.try_recv() {
            Ok(Event::Waveform(values))=>{self.waveform=values;continue;}
            Ok(Event::Partial(value))=>{self.partial=value;continue;}
            Ok(Event::Recording) => {
                self.recording = true;
                self.status = "Recording locally · up to 60 seconds";
                return None
            }
            Ok(Event::Transcribing) => {
                self.recording = false;
                self.status = "Transcribing on this device";
                return None
            }
            Ok(Event::Finished(result)) => {
                self.cancel();
                return Some(result)
            }
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.cancel();
                return Some(Err("Dictation ended before returning text.".into()))
            }
        }}
    }
}

pub(super) fn insert_transcript(draft: &mut String, transcript: &str) -> Result<(), String> {
    let transcript = transcript.trim();
    if transcript.is_empty() {
        return Err("No speech was recognized.".into());
    }
    let separator = if draft.chars().last().is_some_and(|c| !c.is_whitespace()) {
        " "
    } else {
        ""
    };
    if draft
        .len()
        .saturating_add(separator.len())
        .saturating_add(transcript.len())
        > DRAFT_BYTES
    {
        return Err(
            "Dictation would exceed the brief limit. Shorten the draft or recording.".into(),
        );
    }
    draft.push_str(separator);
    draft.push_str(transcript);
    Ok(())
}

struct RecordingFolder(PathBuf);

impl RecordingFolder {
    fn new() -> Result<Self, String> {
        let temp = runtime_locations::application_directory()?.join("Temporary Dictation");
        fs::create_dir_all(&temp).map_err(|error| error.to_string())?;
        let path = temp.join(uuid::Uuid::new_v4().simple().to_string());
        let mut options = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            options.mode(0o700);
        }
        options.create(&path).map_err(|error| error.to_string())?;
        Ok(Self(path))
    }
}

impl Drop for RecordingFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Recording(Child);

impl Drop for Recording {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[derive(serde::Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum CaptureStatus {
    Ready,
    Waveform{values:Vec<f32>},
    Chunk{index:usize,duration_ms:u64,silent:bool},
    Finished { duration_ms: u64, chunks:usize },
    Error { message: String },
}
fn append_chunk(text:&mut String,value:&str)->Result<(),String>{
    let value=value.trim();if value.is_empty(){return Ok(())}
    insert_transcript(text,value)
}
fn record_and_transcribe(
    helper: &Path,
    commands: &mpsc::Receiver<()>,
    events: &mpsc::Sender<Event>,
) -> Result<String, String> {
    let folder=RecordingFolder::new()?;
    let mut recording=Recording(Command::new(helper).arg("record-dictation").arg(folder.0.join("brief.wav"))
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e|e.to_string())?);
    let stdout=recording.0.stdout.take().ok_or("Missing microphone output.")?;
    let (tx,rx)=mpsc::sync_channel(48);
    thread::spawn(move||{
        let mut reader=BufReader::new(stdout);
        loop{let mut line=String::new();match (&mut reader).take(2049).read_line(&mut line){
            Ok(n) if (1..=2048).contains(&n)=>{let Ok(event)=serde_json::from_str::<CaptureStatus>(&line)else{break};if tx.send(event).is_err(){break;}},
            _=>break,
        }}
    });
    let mut deadline=Instant::now()+Duration::from_secs(90);
    let mut started=false;let mut finished=false;let mut next=0usize;let mut total=0u64;
    let mut queue=VecDeque::new();let mut worker:Option<(language::Job,Instant)>=None;
    let mut text=String::new();
    while Instant::now()<deadline {
        match commands.recv_timeout(POLL){
            Ok(())=>{if let Some(mut input)=recording.0.stdin.take(){if let Err(e)=input.write_all(b"\n"){if e.kind()!=std::io::ErrorKind::BrokenPipe{return Err("Could not stop the microphone.".into())}}}},
            Err(mpsc::RecvTimeoutError::Disconnected)=>return Err("Dictation cancelled.".into()),
            Err(mpsc::RecvTimeoutError::Timeout)=>{},
        }
        while !finished{match rx.try_recv(){
            Ok(CaptureStatus::Ready) if !started=>{started=true;deadline=Instant::now()+Duration::from_millis(MAX_RECORDING_MS+5000);events.send(Event::Recording).map_err(|_|"Dictation cancelled.")?;},
            Ok(CaptureStatus::Waveform{values}) if started=>{
                if values.len()>32||values.iter().any(|v|!v.is_finite()||!(0.0..=1.0).contains(v)){return Err("Invalid microphone waveform.".into())}
                events.send(Event::Waveform(values)).map_err(|_|"Dictation cancelled.")?;
            }
            Ok(CaptureStatus::Chunk{index,duration_ms,silent}) if started=>{
                if index!=next||index>=64||duration_ms==0||total.saturating_add(duration_ms)>MAX_RECORDING_MS{return Err("Invalid microphone chunk order or extent.".into())}
                let path=folder.0.join(format!("chunk-{index}.wav"));
                let metadata=fs::symlink_metadata(&path).map_err(|e|e.to_string())?;
                if !metadata.is_file()||metadata.len()!=44+duration_ms*32||metadata.len()>MAX_AUDIO_BYTES{return Err("Invalid microphone chunk file.".into())}
                if !silent{queue.push_back((path,duration_ms));}next+=1;total+=duration_ms;
            }
            Ok(CaptureStatus::Finished{duration_ms,chunks}) if started=>{
                if chunks!=next||duration_ms!=total||total==0||!recording.0.wait().map_err(|e|e.to_string())?.success(){return Err("Microphone helper did not finish a complete recording.".into())}
                finished=true;deadline=Instant::now()+Duration::from_secs(120);events.send(Event::Transcribing).map_err(|_|"Dictation cancelled.")?;
            }
            Ok(CaptureStatus::Error{message})=>return Err(message),
            Ok(_)=>return Err("Unexpected microphone capture status.".into()),
            Err(mpsc::TryRecvError::Empty)=>break,
            Err(mpsc::TryRecvError::Disconnected)=>return Err("Microphone helper unavailable. Check microphone permission or use a Studio bundle with capture support.".into()),
        }}
        if worker.is_none(){if let Some((path,duration))=queue.pop_front(){
            let job=language::Job::start(&serde_json::json!({"version":1,"operation":"transcribe","path":path,"start_ms":0,"end_ms":duration,"destination_ms":0}))?;
            worker=Some((job,Instant::now()));
        }}
        if let Some((job,start))=&mut worker{
            if start.elapsed()>Duration::from_secs(120){return Err("Local dictation chunk timed out.".into())}
            if let Some(event)=job.poll(){
                if let Some(error)=event["error"].as_str(){return Err(error.into())}
                if let Some(result)=event.get("result"){
                    let result:language::ResultData=serde_json::from_value(result.clone()).map_err(|e|e.to_string())?;
                    result.validate()?;
                    let chunk=result.cues.iter().flat_map(|cue|cue.text.split_whitespace()).collect::<Vec<_>>().join(" ");
                    append_chunk(&mut text,&chunk)?;
                    events.send(Event::Partial(text.clone())).map_err(|_|"Dictation cancelled.")?;
                    worker=None;
                }
            }
        }
        if finished&&worker.is_none()&&queue.is_empty(){return if text.is_empty(){Err("No speech was recognized.".into())}else{Ok(text)}}
    }
    Err(if started{"Local dictation did not finish in time."}else{"Microphone did not become ready. Check permission in System Settings."}.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn completed_chunk_text_is_ordered_once_and_silence_does_not_append(){
        let mut text=String::new();append_chunk(&mut text,"first phrase").unwrap();
        append_chunk(&mut text," ").unwrap();append_chunk(&mut text,"second phrase").unwrap();
        assert_eq!(text,"first phrase second phrase");
    }
    #[test]
    fn insertion_preserves_the_draft_and_its_byte_limit() {
        let mut draft = "Design a title".to_string();
        insert_transcript(&mut draft, " in warm colors ").unwrap();
        assert_eq!(draft, "Design a title in warm colors");
        let mut full = "é".repeat(DRAFT_BYTES / 2);
        assert!(insert_transcript(&mut full, "more").is_err());
        assert_eq!(full.len(), DRAFT_BYTES);
    }
}
