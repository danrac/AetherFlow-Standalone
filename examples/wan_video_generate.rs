//! Exercise the normal WAN node job lifecycle with an isolated test profile.
use aetherflow_headless::{generation, runtime_locations};
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().collect();
    if !(args.len() == 3 || args.len() == 6 || args.len() == 7) {
        return Err(
            "usage: wan_video_generate LIBRARY OUTPUT_DIRECTORY [WIDTH HEIGHT FRAMES [NODE_KIND]]"
                .into(),
        );
    }
    if std::env::var_os("AETHERFLOW_LOCAL_TEST_PROFILE").is_none() {
        return Err("Set an isolated marked test profile".into());
    }
    runtime_locations::choose_models_root(std::path::Path::new(&args[1]))?;
    let mut settings = generation::Settings {
        prompt: "A small red sailboat gently glides across a calm blue lake, soft ripples spreading behind it, distant green mountains, warm morning sunlight, steady wide camera shot.".into(),
        width: 832, height: 480, video: Some(Default::default()), ..Default::default()
    };
    if args.len() >= 6 {
        settings.width = args[3]
            .to_str()
            .ok_or("width")?
            .parse::<u32>()
            .map_err(|e| e.to_string())?;
        settings.height = args[4]
            .to_str()
            .ok_or("height")?
            .parse::<u32>()
            .map_err(|e| e.to_string())?;
        settings.video.as_mut().unwrap().frames = args[5]
            .to_str()
            .ok_or("frames")?
            .parse::<u32>()
            .map_err(|e| e.to_string())?;
    }
    let kind = args
        .get(6)
        .and_then(|s| s.to_str())
        .unwrap_or("wan_video_generate");
    let mut job = generation::start(kind, &settings, std::path::Path::new(&args[2]))?;
    let started = std::time::Instant::now();
    loop {
        if started.elapsed().as_secs() > 5450 {
            return Err("WAN acceptance timed out".into());
        }
        if let Some(event) = job.poll() {
            println!("{event}");
            if let Some(error) = event["error"].as_str() {
                return Err(error.into());
            }
            if event.get("result").is_some() {
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Ok(())
}
