//! Process-local backend policy shared by Studio, headless rendering and diagnostics.
//! Never serialize backend or adapter selection into projects.

pub const BACKEND_ENV: &str = "AETHERFLOW_GPU_BACKEND";

pub fn selected_backends() -> Result<wgpu::Backends, String> {
    match std::env::var(BACKEND_ENV) {
        Ok(value) => parse_backend(std::env::consts::OS, Some(&value)),
        Err(std::env::VarError::NotPresent) => parse_backend(std::env::consts::OS, None),
        Err(std::env::VarError::NotUnicode(_)) => Err(format!("{BACKEND_ENV} must be Unicode")),
    }
}

fn parse_backend(host: &str, setting: Option<&str>) -> Result<wgpu::Backends, String> {
    let native = match host {
        "macos" => wgpu::Backends::METAL,
        "windows" => wgpu::Backends::DX12,
        _ => {
            return Err(format!(
                "unsupported GPU host {host}; Metal/macOS and DX12/Windows are compiled"
            ))
        }
    };
    let requested = match setting
        .map(str::trim)
        .unwrap_or("auto")
        .to_ascii_lowercase()
        .as_str()
    {
        "auto" => native,
        "metal" => wgpu::Backends::METAL,
        "dx12" => wgpu::Backends::DX12,
        "vulkan" => return Err(
            "Vulkan is not enabled by AetherFlow backend policy; no backend fallback was selected"
                .into(),
        ),
        value => {
            return Err(format!(
                "invalid {BACKEND_ENV}={value:?}; expected auto, metal or dx12"
            ))
        }
    };
    if requested != native {
        return Err(format!(
            "requested {requested:?} is unavailable on {host}; no backend fallback was selected"
        ));
    }
    Ok(requested)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_defaults_and_explicit_selection_agree() {
        for (host, name, expected) in [
            ("macos", "metal", wgpu::Backends::METAL),
            ("windows", "dx12", wgpu::Backends::DX12),
        ] {
            assert_eq!(parse_backend(host, None).unwrap(), expected);
            assert_eq!(parse_backend(host, Some("auto")).unwrap(), expected);
            assert_eq!(parse_backend(host, Some(name)).unwrap(), expected);
        }
        assert_eq!(
            parse_backend("windows", Some(" DX12 ")).unwrap(),
            wgpu::Backends::DX12
        );
    }

    #[test]
    fn invalid_and_unavailable_overrides_fail_without_fallback() {
        for (host, value) in [
            ("macos", "dx12"),
            ("windows", "metal"),
            ("windows", "vulkan"),
            ("windows", ""),
            ("windows", "dx12,metal"),
            ("macos", "typo"),
        ] {
            assert!(parse_backend(host, Some(value)).is_err(), "{host}/{value}");
        }
        assert!(parse_backend("linux", None).is_err());
    }
}
