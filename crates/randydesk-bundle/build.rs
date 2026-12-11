//! Script de compilación de `randydesk-bundle`: empaqueta el runtime Flutter Release e incrusta el icono Portal R.

#[path = "src/bundle_format.rs"]
mod bundle_format;

use anyhow::{Context, Result};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    if let Err(err) = run() {
        panic!("randydesk-bundle build.rs error: {err:#}");
    }
}

fn run() -> Result<()> {
    println!("cargo:rerun-if-env-changed=RANDYDESK_FLUTTER_BUNDLE_DIR");
    println!("cargo:rerun-if-changed=src/bundle_format.rs");

    let bundle_dir_env = env::var_os("RANDYDESK_FLUTTER_BUNDLE_DIR")
        .map(|s| s.to_string_lossy().trim().to_string())
        .filter(|s| !s.is_empty());

    let packed = match bundle_dir_env {
        Some(raw_dir) => {
            let bundle_dir = PathBuf::from(&raw_dir);
            bundle_format::validate_flutter_bundle_dir(&bundle_dir).with_context(|| {
                format!(
                    "RANDYDESK_FLUTTER_BUNDLE_DIR inválido: {}",
                    bundle_dir.display()
                )
            })?;

            println!("cargo:rerun-if-changed={}", bundle_dir.display());
            for req in bundle_format::REQUIRED_FLUTTER_FILES {
                let mut p = bundle_dir.clone();
                for seg in req.split('/') {
                    p.push(seg);
                }
                println!("cargo:rerun-if-changed={}", p.display());
            }

            let packed = bundle_format::pack_dir_to_bundle(&bundle_dir)?;
            for rel in &packed.rel_paths {
                let mut p = bundle_dir.clone();
                for seg in rel.split('/') {
                    p.push(seg);
                }
                println!("cargo:rerun-if-changed={}", p.display());
            }
            packed
        }
        None => bundle_format::pack_empty_bundle()?,
    };

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").context("OUT_DIR no definido")?);
    let bin_path = out_dir.join("flutter_bundle.bin");
    fs::write(&bin_path, &packed.compressed)
        .with_context(|| format!("error escribiendo {}", bin_path.display()))?;

    let short_hash = &packed.payload_sha256_hex[..12];
    let meta_rs = format!(
        "#[allow(dead_code)]\npub const BUNDLE_SHA256: &str = \"{}\";\n#[allow(dead_code)]\npub const BUNDLE_HASH: &str = \"{}\";\n#[allow(dead_code)]\npub const BUNDLE_FILE_COUNT: usize = {};\n",
        packed.payload_sha256_hex, short_hash, packed.file_count
    );
    let meta_path = out_dir.join("bundle_meta.rs");
    fs::write(&meta_path, meta_rs)
        .with_context(|| format!("error escribiendo {}", meta_path.display()))?;

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_windows_icon_and_metadata()?;
    }

    Ok(())
}

fn find_portal_r_icon(manifest_dir: &Path) -> Option<PathBuf> {
    let candidates = [
        manifest_dir.join("../../apps/randydesk-flutter/windows/runner/resources/app_icon.ico"),
        manifest_dir.join("../../apps/randydesk-flutter/assets/icon.ico"),
    ];
    candidates.into_iter().find(|p| p.is_file())
}

fn embed_windows_icon_and_metadata() -> Result<()> {
    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").context("CARGO_MANIFEST_DIR no definido")?);
    let mut res = winresource::WindowsResource::new();
    if let Some(icon_path) = find_portal_r_icon(&manifest_dir) {
        println!("cargo:rerun-if-changed={}", icon_path.display());
        res.set_icon(&icon_path.to_string_lossy());
    }
    res.set("ProductName", "RandyDesk");
    res.set("FileDescription", "RandyDesk — Escritorio Remoto");
    res.set("OriginalFilename", "RandyDesk.exe");
    res.set("InternalName", "RandyDesk");
    res.set("CompanyName", "Flavio Morales");
    res.compile_for("RandyDesk")
        .context("error compilando recursos e icono Windows para RandyDesk")?;
    Ok(())
}
