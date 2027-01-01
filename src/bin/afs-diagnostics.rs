//! Read-only local report. No model loading, downloads, subprocesses or project edits.
use aetherflow_headless::{gpu_backend, runtime_locations};
use serde_json::{json, Value};
use std::{io::Write, path::PathBuf};

fn report() -> Result<Value, String> {
    aetherflow_headless::app_profile::validate_startup()?;
    let backends = gpu_backend::selected_backends()?;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends,
        #[cfg(windows)]
        backend_options: {
            let mut options = wgpu::BackendOptions::default();
            options.dx12.shader_compiler = gpu_backend::dx12_compiler()?;
            options
        },
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapters = pollster::block_on(instance.enumerate_adapters(backends));
    let selected = gpu_backend::headless_adapter(&instance, &adapters);
    let selected = match selected {
        Ok(adapter) => {
            json!({"status": "selected_for_headless_probe", "name": adapter.get_info().name,
            "vendor_id": adapter.get_info().vendor, "device_id": adapter.get_info().device,
            "backend": format!("{:?}", adapter.get_info().backend),
            "device_type": format!("{:?}", adapter.get_info().device_type),
            "production_device_created": false})
        }
        Err(error) => json!({"status": "unavailable", "error": error.to_string()}),
    };
    let adapters: Vec<_> = adapters.iter().map(|adapter| {
        let info = adapter.get_info();
        let limits = adapter.limits();
        let formats: Vec<_> = [wgpu::TextureFormat::Rgba32Float, wgpu::TextureFormat::Rgba16Float,
            wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Rgba8UnormSrgb]
            .into_iter().map(|format| {
                let caps = adapter.get_texture_format_features(format);
                json!({"format": format!("{format:?}"), "usages": format!("{:?}", caps.allowed_usages),
                    "flags": format!("{:?}", caps.flags)})
            }).collect();
        json!({"name": info.name, "backend": format!("{:?}", info.backend),
            "device_type": format!("{:?}", info.device_type), "vendor_id": info.vendor,
            "device_id": info.device, "driver": info.driver, "driver_info": info.driver_info,
            "available_features": format!("{:?}", adapter.features()),
            "requested_features": format!("{:?}", aetherflow_headless::gpu_context::bounded_requested_features(adapter.features())),
            "limits": {"max_texture_dimension_2d": limits.max_texture_dimension_2d,
                "max_texture_dimension_3d": limits.max_texture_dimension_3d,
                "max_texture_array_layers": limits.max_texture_array_layers,
                "max_bind_groups": limits.max_bind_groups,
                "max_storage_buffers_per_shader_stage": limits.max_storage_buffers_per_shader_stage,
                "max_storage_buffer_binding_size": limits.max_storage_buffer_binding_size,
                "max_buffer_size": limits.max_buffer_size,
                "max_compute_invocations_per_workgroup": limits.max_compute_invocations_per_workgroup,
                "max_compute_workgroup_size": [limits.max_compute_workgroup_size_x, limits.max_compute_workgroup_size_y, limits.max_compute_workgroup_size_z],
                "max_compute_workgroup_storage_size": limits.max_compute_workgroup_storage_size,
                "max_compute_workgroups_per_dimension": limits.max_compute_workgroups_per_dimension},
            "texture_formats": formats,
            "memory": {"budget_bytes": Value::Null, "usage_bytes": Value::Null,
                "status": "not exposed by this wgpu report; buffer limits are not VRAM capacity"}})
    }).collect();
    let runtime = match runtime_locations::snapshot() {
        Ok(snapshot) => json!({"status": "inventory_only", "inventory": snapshot,
            "provider_execution_probe": "not run; component receipts do not establish Windows inference readiness"}),
        Err(error) => json!({"status": "unavailable", "error": error}),
    };
    Ok(json!({"format": "aetherflow.diagnostics", "version": 1,
        "app_version": include_str!("../../APP_VERSION").trim(),
        "os": std::env::consts::OS, "architecture": std::env::consts::ARCH,
        "requested_backend": format!("{backends:?}"), "selected_adapter": selected,
        "adapters": adapters, "runtime_manager": runtime,
        "missing_dependencies": {"status": "not_probed", "detail": "This utility does not execute Python, CUDA, media or model providers; inspect provider errors separately"},
        "verification": {"compilation": "report executable is running", "rendering": "not tested",
            "desktop": "not tested", "inference": "not tested"}}))
}

fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let output = match args.next() {
        None => None,
        Some(flag) if flag == "--output" => Some(PathBuf::from(
            args.next().ok_or("--output requires a path")?,
        )),
        _ => return Err("usage: afs-diagnostics [--output NEW_REPORT.json]".into()),
    };
    if args.next().is_some() {
        return Err("usage: afs-diagnostics [--output NEW_REPORT.json]".into());
    }
    let bytes = serde_json::to_vec_pretty(&report()?).map_err(|error| error.to_string())?;
    if let Some(path) = output {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|error| error.to_string())?;
        file.write_all(&bytes).map_err(|error| error.to_string())?;
    } else {
        std::io::stdout()
            .write_all(&bytes)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
