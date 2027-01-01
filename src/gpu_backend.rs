//! Process-local backend policy shared by Studio, headless rendering and diagnostics.
//! Never serialize backend or adapter selection into projects.

pub const BACKEND_ENV: &str = "AETHERFLOW_GPU_BACKEND";

/// FXC fails on the production compositor. Pick a trusted SDK installation
/// explicitly, without loading a compiler from the project's working directory.
#[cfg(windows)]
pub fn dx12_compiler() -> Result<wgpu::Dx12Compiler, String> {
    use std::path::PathBuf;
    let valid = |path: &PathBuf| {
        path.is_absolute() && path.is_file() && path.with_file_name("dxil.dll").is_file()
    };
    let path = if let Some(path) = std::env::var_os("AETHERFLOW_DXC_PATH") {
        Some(PathBuf::from(path)).filter(valid)
    } else {
        std::env::var_os("ProgramFiles(x86)")
            .map(PathBuf::from)
            .and_then(|dir| std::fs::read_dir(dir.join(r"Windows Kits\10\bin")).ok())
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let dir = entry.ok()?.path();
                let version = dir
                    .file_name()?
                    .to_str()?
                    .split('.')
                    .map(str::parse::<u32>)
                    .collect::<Result<Vec<_>, _>>()
                    .ok()?;
                let path = dir.join(r"x64\dxcompiler.dll");
                valid(&path).then_some((version, path))
            })
            .max()
            .map(|(_, path)| path)
    };
    let path = path.ok_or("Install the Windows SDK x64 DXC tools or set AETHERFLOW_DXC_PATH to an absolute dxcompiler.dll beside dxil.dll. FXC is unsupported.")?;
    let dxc_path = path
        .into_os_string()
        .into_string()
        .map_err(|_| "DXC path must be Unicode")?;
    Ok(wgpu::Dx12Compiler::DynamicDxc { dxc_path })
}

/// Opt in for hardware qualification. Do not change ordinary Windows or Metal selection.
pub fn require_nvidia() -> Result<bool, String> {
    match std::env::var("AETHERFLOW_REQUIRE_NVIDIA") {
        Err(std::env::VarError::NotPresent) => Ok(false),
        Ok(v) if v == "0" => Ok(false),
        Ok(v) if v == "1" && cfg!(windows) => Ok(true),
        _ => Err("AETHERFLOW_REQUIRE_NVIDIA expects 0 or 1 (1 requires Windows/DX12)".into()),
    }
}

fn is_nvidia_dx12(backend: wgpu::Backend, vendor: u32, kind: wgpu::DeviceType) -> bool {
    backend == wgpu::Backend::Dx12
        && vendor == 0x10de
        && matches!(
            kind,
            wgpu::DeviceType::DiscreteGpu | wgpu::DeviceType::IntegratedGpu
        )
}

pub fn select_nvidia(
    adapters: &[wgpu::Adapter],
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<wgpu::Adapter, String> {
    adapters
        .iter()
        .find(|adapter| {
            let info = adapter.get_info();
            is_nvidia_dx12(info.backend, info.vendor, info.device_type)
                && surface.is_none_or(|s| adapter.is_surface_supported(s))
        })
        .cloned()
        .ok_or_else(|| "No compatible NVIDIA DX12 hardware adapter. Refusing fallback.".into())
}

pub fn headless_adapter(
    instance: &wgpu::Instance,
    adapters: &[wgpu::Adapter],
) -> Result<wgpu::Adapter, String> {
    if require_nvidia()? {
        return select_nvidia(adapters, None);
    }
    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: None,
        ..Default::default()
    }))
    .map_err(|error| error.to_string())
}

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
    fn nvidia_qualification_excludes_software_other_vendors_and_backends() {
        use wgpu::{Backend::*, DeviceType::*};
        assert!(is_nvidia_dx12(Dx12, 0x10de, DiscreteGpu));
        assert!(!is_nvidia_dx12(Dx12, 0x10de, Cpu));
        assert!(!is_nvidia_dx12(Dx12, 0x10de, VirtualGpu));
        assert!(!is_nvidia_dx12(Dx12, 0x1414, Cpu));
        assert!(!is_nvidia_dx12(Dx12, 0x8086, IntegratedGpu));
        assert!(!is_nvidia_dx12(Vulkan, 0x10de, DiscreteGpu));
        assert!(select_nvidia(&[], None).is_err());
    }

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
