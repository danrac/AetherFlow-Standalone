//! Test-only native probe for App Sandbox and inherited child entitlements.
//! It is packaged separately from the production Camera helper.
use std::{env, fs::OpenOptions, net::TcpStream, process::Command, time::Duration};

fn checks(port: u16, canary: &str) -> (bool, bool, bool) {
    let filesystem_read_denied = match std::fs::read(canary) {
        Ok(_) => false,
        Err(error) => error.kind() == std::io::ErrorKind::PermissionDenied,
    };
    let path = format!(
        "/Users/Shared/aetherflow-camera-sandbox-probe-{}",
        std::process::id()
    );
    let filesystem_denied = match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(_) => {
            let _ = std::fs::remove_file(path);
            false
        }
        Err(error) => error.kind() == std::io::ErrorKind::PermissionDenied,
    };
    let network_denied = TcpStream::connect_timeout(
        &format!("127.0.0.1:{port}")
            .parse()
            .expect("loopback address"),
        Duration::from_secs(2),
    )
    .is_err();
    (filesystem_read_denied, filesystem_denied, network_denied)
}

fn main() {
    let args = env::args().collect::<Vec<_>>();
    let Some(mode) = args.get(1).map(String::as_str) else {
        eprintln!("usage: camera-sandbox-probe --run PORT CANARY | --child PORT CANARY");
        std::process::exit(2);
    };
    let port = args
        .get(2)
        .and_then(|value| value.parse::<u16>().ok())
        .filter(|port| *port != 0)
        .unwrap_or_else(|| {
            eprintln!("probe requires a valid loopback test port");
            std::process::exit(2)
        });
    let Some(canary) = args.get(3) else {
        eprintln!("probe requires a canary path");
        std::process::exit(2);
    };
    if mode == "--child" {
        let (filesystem_read_denied, filesystem_write_denied, network_denied) =
            checks(port, canary);
        println!(
            "{{\"role\":\"inherited-child\",\"filesystem_read_denied\":{filesystem_read_denied},\"filesystem_write_denied\":{filesystem_write_denied},\"network_denied\":{network_denied}}}"
        );
        if !filesystem_read_denied || !filesystem_write_denied || !network_denied {
            std::process::exit(1);
        }
        return;
    }
    if mode != "--run" {
        eprintln!("unknown probe mode");
        std::process::exit(2);
    }
    let (filesystem_read_denied, filesystem_write_denied, network_denied) = checks(port, canary);
    println!(
        "{{\"role\":\"app-sandbox-parent\",\"filesystem_read_denied\":{filesystem_read_denied},\"filesystem_write_denied\":{filesystem_write_denied},\"network_denied\":{network_denied}}}"
    );
    let child = env::current_exe().ok().and_then(|executable| {
        Some(
            executable
                .parent()?
                .parent()?
                .join("Helpers/afs-camera-sandbox-probe-child"),
        )
    });
    let status = child.and_then(|path| {
        Command::new(path)
            .args(["--child", &port.to_string(), canary])
            .output()
            .ok()
    });
    let Some(status) = status else {
        eprintln!("inherited sandbox probe child could not start");
        std::process::exit(1);
    };
    if !status.stdout.is_empty() {
        print!("{}", String::from_utf8_lossy(&status.stdout));
    }
    if !filesystem_read_denied
        || !filesystem_write_denied
        || !network_denied
        || !status.status.success()
    {
        std::process::exit(1);
    }
}
