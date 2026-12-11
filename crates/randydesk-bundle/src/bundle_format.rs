//! Formato determinista `RDBDL001` comprimido con zlib (`flate2`) y extracción atómica para Windows.

#![allow(dead_code)]

use anyhow::{anyhow, bail, Context, Result};
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

pub const BUNDLE_MAGIC: &[u8; 8] = b"RDBDL001";
pub const REQUIRED_FLUTTER_FILES: &[&str] = &[
    "RandyDesk.exe",
    "flutter_windows.dll",
    "librandydesk.dll",
    "data/app.so",
];

const HEADER_LEN: usize = 8 + 32 + 4;
const REPLACE_RETRY_TIMEOUT: Duration = Duration::from_secs(8);
const REPLACE_RETRY_INTERVAL: Duration = Duration::from_millis(200);
const MAX_UNCOMPRESSED_BUNDLE_BYTES: usize = 512 * 1024 * 1024;

/// Archivo individual dentro del paquete autodescomprimible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleEntry {
    pub rel_path: String,
    pub data: Vec<u8>,
}

/// Resultado serializado y comprimido de un paquete `RDBDL001`.
#[derive(Debug, Clone)]
pub struct PackedBundle {
    pub compressed: Vec<u8>,
    pub payload_sha256: [u8; 32],
    pub payload_sha256_hex: String,
    pub file_count: usize,
    pub rel_paths: Vec<String>,
}

/// Convierte un slice de bytes a hexadecimal en minúsculas.
pub fn to_hex_lower(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

/// Compara dos resúmenes de 32 bytes en tiempo constante.
fn constant_time_eq_32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Valida estrictamente una ruta relativa POSIX (`/`), rechazando vacíos, absolutos, unidades, `\`, NUL y `..`.
pub fn validate_relative_posix_path(rel: &str) -> Result<()> {
    if rel.is_empty() {
        bail!("ruta vacía no permitida en paquete");
    }
    if rel.contains('\0') {
        bail!("ruta con byte NUL no permitida: {rel:?}");
    }
    if rel.contains('\\') {
        bail!("ruta con barra invertida no permitida: {rel}");
    }
    if rel.starts_with('/') || rel.ends_with('/') {
        bail!("ruta absoluta o terminada en '/' no permitida: {rel}");
    }
    if rel.contains(':') {
        bail!("prefijo de unidad o flujo ':' no permitido: {rel}");
    }
    for seg in rel.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            bail!("segmento de ruta inválido en paquete: {rel}");
        }
    }
    for comp in Path::new(rel).components() {
        if !matches!(comp, Component::Normal(_)) {
            bail!("componente de ruta no normalizada en paquete: {rel}");
        }
    }
    Ok(())
}

/// Comprueba que un directorio contenga los binarios y artefactos mínimos del runtime Flutter Release.
pub fn validate_flutter_bundle_dir(dir: &Path) -> Result<()> {
    if !dir.is_dir() {
        bail!("directorio del bundle inexistente: {}", dir.display());
    }
    for rel in REQUIRED_FLUTTER_FILES {
        let candidate = resolve_validated_dest(dir, rel)?;
        if !candidate.is_file() {
            bail!(
                "falta artefacto requerido del runtime Flutter ({rel}) en {}",
                dir.display()
            );
        }
    }
    Ok(())
}

/// Empaqueta un conjunto de entradas ordenándolas de forma determinista y comprimiéndolas con zlib Best.
pub fn pack_entries_to_bundle(mut entries: Vec<BundleEntry>) -> Result<PackedBundle> {
    let mut seen_ci = HashSet::with_capacity(entries.len());
    for entry in &entries {
        validate_relative_posix_path(&entry.rel_path)?;
        if !seen_ci.insert(entry.rel_path.to_ascii_lowercase()) {
            bail!("ruta duplicada en paquete: {}", entry.rel_path);
        }
    }
    entries.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));

    let file_count_u32 = u32::try_from(entries.len())
        .map_err(|_| anyhow!("demasiados archivos en el paquete"))?;

    let body_capacity = 4 + entries
        .iter()
        .map(|e| 4 + e.rel_path.len() + 8 + e.data.len())
        .sum::<usize>();
    let mut body = Vec::with_capacity(body_capacity);
    body.extend_from_slice(&file_count_u32.to_le_bytes());

    let mut rel_paths = Vec::with_capacity(entries.len());
    for entry in &entries {
        let path_bytes = entry.rel_path.as_bytes();
        let path_len = u32::try_from(path_bytes.len())
            .map_err(|_| anyhow!("ruta demasiado larga en paquete: {}", entry.rel_path))?;
        let data_len = u64::try_from(entry.data.len())
            .map_err(|_| anyhow!("archivo demasiado grande: {}", entry.rel_path))?;
        body.extend_from_slice(&path_len.to_le_bytes());
        body.extend_from_slice(path_bytes);
        body.extend_from_slice(&data_len.to_le_bytes());
        body.extend_from_slice(&entry.data);
        rel_paths.push(entry.rel_path.clone());
    }

    let payload_sha256: [u8; 32] = Sha256::digest(&body).into();
    let payload_sha256_hex = to_hex_lower(&payload_sha256);

    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder
        .write_all(BUNDLE_MAGIC)
        .context("error escribiendo cabecera magic")?;
    encoder
        .write_all(&payload_sha256)
        .context("error escribiendo SHA-256 del paquete")?;
    encoder
        .write_all(&body)
        .context("error comprimiendo cuerpo del paquete")?;
    let compressed = encoder
        .finish()
        .context("error finalizando compresión zlib")?;

    Ok(PackedBundle {
        compressed,
        payload_sha256,
        payload_sha256_hex,
        file_count: entries.len(),
        rel_paths,
    })
}

/// Empaqueta un paquete vacío válido para builds sin `RANDYDESK_FLUTTER_BUNDLE_DIR`.
pub fn pack_empty_bundle() -> Result<PackedBundle> {
    pack_entries_to_bundle(Vec::new())
}

/// Recorre recursivamente `dir` y empaqueta todos sus archivos con rutas POSIX deterministas.
pub fn pack_dir_to_bundle(dir: &Path) -> Result<PackedBundle> {
    if !dir.is_dir() {
        bail!("no existe el directorio a empaquetar: {}", dir.display());
    }
    let mut entries = Vec::new();
    collect_dir_entries(dir, "", &mut entries)?;
    pack_entries_to_bundle(entries)
}

fn collect_dir_entries(
    current_dir: &Path,
    rel_prefix: &str,
    out: &mut Vec<BundleEntry>,
) -> Result<()> {
    let mut children: Vec<fs::DirEntry> = fs::read_dir(current_dir)
        .with_context(|| format!("no se pudo leer directorio {}", current_dir.display()))?
        .collect::<std::result::Result<Vec<_>, _>>()
        .with_context(|| format!("error listando {}", current_dir.display()))?;
    children.sort_by_key(|e| e.file_name());

    for entry in children {
        let path = entry.path();
        let file_name = entry.file_name();
        let name_str = file_name
            .to_str()
            .ok_or_else(|| anyhow!("nombre de archivo no UTF-8 en {}", path.display()))?;
        let rel_path = if rel_prefix.is_empty() {
            name_str.to_string()
        } else {
            format!("{rel_prefix}/{name_str}")
        };
        let meta = fs::metadata(&path)
            .with_context(|| format!("error leyendo metadatos de {}", path.display()))?;
        if meta.is_dir() {
            collect_dir_entries(&path, &rel_path, out)?;
        } else if meta.is_file() {
            validate_relative_posix_path(&rel_path)?;
            let data = fs::read(&path)
                .with_context(|| format!("error leyendo archivo {}", path.display()))?;
            out.push(BundleEntry { rel_path, data });
        }
    }
    Ok(())
}

/// Descomprime, valida magic, verifica el SHA-256 en memoria y valida todas las rutas antes de tocar disco.
pub fn parse_and_verify_bundle(compressed: &[u8]) -> Result<([u8; 32], Vec<BundleEntry>)> {
    let decoder = ZlibDecoder::new(compressed);
    let mut limited = decoder.take((MAX_UNCOMPRESSED_BUNDLE_BYTES + 1) as u64);
    let mut uncompressed = Vec::new();
    limited
        .read_to_end(&mut uncompressed)
        .context("error descomprimiendo paquete zlib")?;
    if uncompressed.len() > MAX_UNCOMPRESSED_BUNDLE_BYTES {
        bail!("el paquete descomprimido supera el límite máximo permitido");
    }
    if uncompressed.len() < HEADER_LEN {
        bail!("paquete truncado: cabecera incompleta");
    }
    if &uncompressed[0..8] != BUNDLE_MAGIC {
        bail!("cabecera magic inválida en el paquete");
    }

    let mut expected_sha256 = [0u8; 32];
    expected_sha256.copy_from_slice(&uncompressed[8..40]);
    let actual_sha256: [u8; 32] = Sha256::digest(&uncompressed[40..]).into();
    if !constant_time_eq_32(&expected_sha256, &actual_sha256) {
        bail!("verificación SHA-256 fallida: el payload del paquete está alterado");
    }

    let file_count = u32::from_le_bytes(
        uncompressed[40..44]
            .try_into()
            .map_err(|_| anyhow!("recuento de archivos corrupto"))?,
    ) as usize;

    let mut cursor = HEADER_LEN;
    let mut entries = Vec::with_capacity(file_count.min(4096));
    let mut seen_ci = HashSet::new();

    for _ in 0..file_count {
        let path_len = read_u32_le(&uncompressed, &mut cursor)? as usize;
        let path_slice = read_slice(&uncompressed, &mut cursor, path_len)?;
        let rel_path = std::str::from_utf8(path_slice)
            .context("ruta UTF-8 inválida dentro del paquete")?
            .to_string();
        validate_relative_posix_path(&rel_path)?;
        if !seen_ci.insert(rel_path.to_ascii_lowercase()) {
            bail!("ruta duplicada al extraer paquete: {rel_path}");
        }

        let file_size_u64 = read_u64_le(&uncompressed, &mut cursor)?;
        let file_size = usize::try_from(file_size_u64)
            .map_err(|_| anyhow!("tamaño de archivo fuera de rango en paquete"))?;
        let data = read_slice(&uncompressed, &mut cursor, file_size)?.to_vec();
        entries.push(BundleEntry { rel_path, data });
    }

    if cursor != uncompressed.len() {
        bail!("bytes inesperados al final del paquete");
    }

    Ok((expected_sha256, entries))
}

fn read_u32_le(buf: &[u8], cursor: &mut usize) -> Result<u32> {
    let slice = read_slice(buf, cursor, 4)?;
    Ok(u32::from_le_bytes(
        slice.try_into().map_err(|_| anyhow!("entero u32 truncado"))?,
    ))
}

fn read_u64_le(buf: &[u8], cursor: &mut usize) -> Result<u64> {
    let slice = read_slice(buf, cursor, 8)?;
    Ok(u64::from_le_bytes(
        slice.try_into().map_err(|_| anyhow!("entero u64 truncado"))?,
    ))
}

fn read_slice<'a>(buf: &'a [u8], cursor: &mut usize, len: usize) -> Result<&'a [u8]> {
    let end = cursor
        .checked_add(len)
        .ok_or_else(|| anyhow!("desbordamiento de desplazamiento en paquete"))?;
    if end > buf.len() {
        bail!("paquete truncado al leer entrada");
    }
    let out = &buf[*cursor..end];
    *cursor = end;
    Ok(out)
}

fn resolve_validated_dest(target_dir: &Path, rel_posix: &str) -> Result<PathBuf> {
    validate_relative_posix_path(rel_posix)?;
    let mut dest = target_dir.to_path_buf();
    for seg in rel_posix.split('/') {
        dest.push(seg);
    }
    Ok(dest)
}

fn temp_rdnew_path(dest: &Path) -> PathBuf {
    let mut os: OsString = dest.as_os_str().to_os_string();
    os.push(".rdnew");
    PathBuf::from(os)
}

/// Extrae el paquete verificando SHA-256 y reemplazando cada archivo vía `<path>.rdnew` con reintentos (hasta 8 s).
pub fn extract_bundle_to_dir(compressed: &[u8], target_dir: &Path) -> Result<()> {
    extract_bundle_to_dir_with_timeout(compressed, target_dir, REPLACE_RETRY_TIMEOUT)
}

/// Variante parametrizada en tiempo máximo de espera por bloqueo de archivos al reemplazar.
pub fn extract_bundle_to_dir_with_timeout(
    compressed: &[u8],
    target_dir: &Path,
    replace_timeout: Duration,
) -> Result<()> {
    let (_sha256, entries) = parse_and_verify_bundle(compressed)?;
    fs::create_dir_all(target_dir)
        .with_context(|| format!("no se pudo crear directorio destino {}", target_dir.display()))?;

    for entry in &entries {
        let dest = resolve_validated_dest(target_dir, &entry.rel_path)?;
        write_bytes_atomic(&dest, &entry.data, replace_timeout)
            .with_context(|| format!("error extrayendo {}", entry.rel_path))?;
    }
    Ok(())
}

/// Copia `src` sobre `dest` de forma atómica usando temporal `.rdnew` y reintentos frente a bloqueos.
pub fn copy_replace_atomic(src: &Path, dest: &Path) -> Result<()> {
    let bytes = fs::read(src).with_context(|| format!("no se pudo leer {}", src.display()))?;
    write_bytes_atomic(dest, &bytes, REPLACE_RETRY_TIMEOUT)
}

/// Escribe `bytes` en `<dest>.rdnew` y reemplaza `dest` atómicamente con reintentos y limpieza si falla.
pub fn write_bytes_atomic(dest: &Path, bytes: &[u8], replace_timeout: Duration) -> Result<()> {
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .with_context(|| format!("no se pudo crear carpeta {}", parent.display()))?;
        }
    }

    let tmp_path = temp_rdnew_path(dest);
    if tmp_path.exists() {
        clear_readonly_if_set(&tmp_path);
        let _ = fs::remove_file(&tmp_path);
    }

    let write_res = (|| -> Result<()> {
        let mut f = File::create(&tmp_path)
            .with_context(|| format!("no se pudo crear temporal {}", tmp_path.display()))?;
        f.write_all(bytes)
            .with_context(|| format!("error escribiendo temporal {}", tmp_path.display()))?;
        f.flush()
            .with_context(|| format!("error sincronizando temporal {}", tmp_path.display()))?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    atomic_replace_with_retry(&tmp_path, dest, replace_timeout)
}

#[cfg(windows)]
#[allow(clippy::permissions_set_readonly_false)]
fn clear_readonly_if_set(path: &Path) {
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
    }
}

#[cfg(not(windows))]
fn clear_readonly_if_set(_path: &Path) {}

fn atomic_replace_with_retry(tmp_path: &Path, dest: &Path, timeout: Duration) -> Result<()> {
    let deadline = Instant::now() + timeout;
    loop {
        match fs::rename(tmp_path, dest) {
            Ok(()) => return Ok(()),
            Err(err) => {
                clear_readonly_if_set(dest);
                if Instant::now() >= deadline {
                    let _ = fs::remove_file(tmp_path);
                    return Err(anyhow!(
                        "no se pudo reemplazar {} tras esperar bloqueo: {err}",
                        dest.display()
                    ));
                }
                std::thread::sleep(REPLACE_RETRY_INTERVAL);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

    struct TempTestDir(PathBuf);

    impl TempTestDir {
        fn new(label: &str) -> Self {
            let id = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "randydesk_bundle_test_{label}_{}_{id}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("create temp test dir");
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempTestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Construye un archivo comprimido crudo sin validar rutas (para probar el rechazo del extractor).
    fn craft_raw_bundle(raw_entries: &[(&str, &[u8])], override_sha256: Option<[u8; 32]>) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&(raw_entries.len() as u32).to_le_bytes());
        for (path, data) in raw_entries {
            body.extend_from_slice(&(path.len() as u32).to_le_bytes());
            body.extend_from_slice(path.as_bytes());
            body.extend_from_slice(&(data.len() as u64).to_le_bytes());
            body.extend_from_slice(data);
        }
        let sha = override_sha256.unwrap_or_else(|| Sha256::digest(&body).into());
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(BUNDLE_MAGIC).unwrap();
        encoder.write_all(&sha).unwrap();
        encoder.write_all(&body).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn roundtrip_pack_dir_determinism_and_atomic_replace() {
        let src = TempTestDir::new("src");
        let dst = TempTestDir::new("dst");

        fs::create_dir_all(src.path().join("data/flutter_assets/assets")).unwrap();
        fs::write(src.path().join("RandyDesk.exe"), b"MZ-new-flutter").unwrap();
        fs::write(src.path().join("flutter_windows.dll"), b"flutter-dll-bytes").unwrap();
        fs::write(src.path().join("librandydesk.dll"), b"ffi-dll-bytes").unwrap();
        fs::write(src.path().join("data/app.so"), b"aot-snapshot-bytes").unwrap();
        fs::write(
            src.path().join("data/flutter_assets/assets/icon.ico"),
            b"icon-bytes",
        )
        .unwrap();

        assert!(validate_flutter_bundle_dir(src.path()).is_ok());

        let packed_a = pack_dir_to_bundle(src.path()).expect("pack A");
        let packed_b = pack_dir_to_bundle(src.path()).expect("pack B");
        assert_eq!(packed_a.file_count, 5);
        assert_eq!(packed_a.payload_sha256, packed_b.payload_sha256);
        assert_eq!(packed_a.compressed, packed_b.compressed);
        assert_eq!(
            packed_a.rel_paths,
            vec![
                "RandyDesk.exe",
                "data/app.so",
                "data/flutter_assets/assets/icon.ico",
                "flutter_windows.dll",
                "librandydesk.dll",
            ]
        );

        // Pre-pobla un archivo antiguo para validar reemplazo atómico sin dejar .rdnew
        fs::write(dst.path().join("RandyDesk.exe"), b"old-tauri-exe").unwrap();
        extract_bundle_to_dir(&packed_a.compressed, dst.path()).expect("extract bundle");

        assert!(validate_flutter_bundle_dir(dst.path()).is_ok());
        assert_eq!(
            fs::read(dst.path().join("RandyDesk.exe")).unwrap(),
            b"MZ-new-flutter"
        );
        assert_eq!(
            fs::read(dst.path().join("data/app.so")).unwrap(),
            b"aot-snapshot-bytes"
        );
        assert_eq!(
            fs::read(dst.path().join("data/flutter_assets/assets/icon.ico")).unwrap(),
            b"icon-bytes"
        );
        assert!(!dst.path().join("RandyDesk.exe.rdnew").exists());
    }

    #[test]
    fn empty_bundle_roundtrip_succeeds() {
        let empty = pack_empty_bundle().expect("pack empty");
        assert_eq!(empty.file_count, 0);
        let dst = TempTestDir::new("empty_dst");
        extract_bundle_to_dir(&empty.compressed, dst.path()).expect("extract empty");
        assert!(validate_flutter_bundle_dir(dst.path()).is_err());
    }

    #[test]
    fn rejects_tampered_sha256_and_corrupted_payload_before_creating_target() {
        let valid = craft_raw_bundle(&[("hello.txt", b"world")], None);
        let mut dec = ZlibDecoder::new(valid.as_slice());
        let mut raw = Vec::new();
        dec.read_to_end(&mut raw).unwrap();

        // Altera un byte del payload descomprimido manteniendo el SHA-256 viejo
        let last = raw.len() - 1;
        raw[last] ^= 0xFF;
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::best());
        enc.write_all(&raw).unwrap();
        let tampered_payload = enc.finish().unwrap();

        let target_parent = TempTestDir::new("tamper_parent");
        let non_existent_target = target_parent.path().join("never_created");
        let err = extract_bundle_to_dir(&tampered_payload, &non_existent_target).unwrap_err();
        assert!(err.to_string().contains("SHA-256"), "err was: {err}");
        assert!(!non_existent_target.exists());

        // Altera la cabecera SHA-256 explícitamente
        let wrong_sha = craft_raw_bundle(&[("hello.txt", b"world")], Some([0xAA; 32]));
        assert!(extract_bundle_to_dir(&wrong_sha, &non_existent_target).is_err());
        assert!(!non_existent_target.exists());
    }

    #[test]
    fn rejects_path_traversal_and_unsafe_paths() {
        let bad_paths = [
            "",
            "/abs/evil.exe",
            "data/",
            "C:evil.exe",
            "C:/evil.exe",
            "data\\evil.exe",
            "..\\evil.exe",
            "../evil.exe",
            "data/../../evil.exe",
            "./dot.exe",
            "data//double.exe",
            "bad\0name.exe",
            "stream.txt:hidden",
        ];

        for bad in bad_paths {
            assert!(
                validate_relative_posix_path(bad).is_err(),
                "debió rechazar ruta: {bad:?}"
            );
            let crafted = craft_raw_bundle(&[(bad, b"boom")], None);
            let dst = TempTestDir::new("zip_slip");
            let target = dst.path().join("out");
            assert!(
                extract_bundle_to_dir(&crafted, &target).is_err(),
                "extractor debió rechazar: {bad:?}"
            );
            assert!(!target.exists());
        }
    }

    #[test]
    fn cleans_up_rdnew_when_target_replacement_fails() {
        let dst = TempTestDir::new("rdnew_cleanup");
        // Crear una carpeta con el nombre del archivo destino provoca fallo determinista en rename
        let blocked_dest = dst.path().join("locked_item");
        fs::create_dir_all(&blocked_dest).unwrap();

        let err = write_bytes_atomic(&blocked_dest, b"payload", Duration::from_millis(50))
            .expect_err("reemplazar directorio debe fallar");
        assert!(err.to_string().contains("no se pudo reemplazar"));
        assert!(
            !dst.path().join("locked_item.rdnew").exists(),
            "debe limpiar .rdnew tras fallo"
        );
    }
}
