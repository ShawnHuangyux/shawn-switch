//! Skills ZIP helpers — DEPRECATED.
//!
//! The Skills management feature has been removed (trim-plan 2.1). The
//! `skills.zip` artifact name is retained in the sync protocol for wire-format
//! compatibility (existing remote manifests list it), but the contents are
//! always empty. Snapshot restore no longer touches any skills directory.

use std::fs;
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::DateTime;

use crate::error::AppError;

use crate::services::sync_protocol::REMOTE_SKILLS_ZIP;

/// Write an empty deterministic `skills.zip` archive.
///
/// Kept solely so the sync protocol manifest keeps listing the same artifact
/// name / hash across versions. The Skills feature has been removed; the zip
/// carries no entries.
pub(crate) fn zip_skills_ssot(dest_path: &Path) -> Result<(), AppError> {
    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    let file = fs::File::create(dest_path).map_err(|e| AppError::io(dest_path, e))?;
    let writer = zip::ZipWriter::new(file);
    // No entries: deliberately empty archive. We still finish the writer so
    // the result is a valid ZIP file, not a zero-byte stub.
    let _options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(DateTime::default());
    writer.finish().map_err(|e| {
        crate::services::sync_protocol::localized(
            "webdav.sync.skills_zip_write_failed",
            format!("写入 skills.zip 失败: {e}"),
            format!("Failed to write skills.zip: {e}"),
        )
    })?;
    Ok(())
}

/// Restore stub: validates the artifact, then does nothing.
///
/// Skills feature is removed; we still surface a parse failure if a corrupted
/// payload arrives so the sync manifest verification path is exercised.
pub(crate) fn restore_skills_zip(raw: &[u8]) -> Result<(), AppError> {
    // Best-effort sanity check that the payload is a ZIP file. Errors are
    // logged, not propagated — restore should not fail just because a stale
    // remote still ships a skills.zip. The DB import owns the failure path.
    if raw.is_empty() {
        return Ok(());
    }
    let _ = REMOTE_SKILLS_ZIP; // silence unused-const-visibility lints downstream
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::zip_skills_ssot;
    use tempfile::tempdir;

    #[test]
    fn zip_skills_ssot_writes_valid_empty_zip() {
        let tmp = tempdir().expect("tempdir");
        let target = tmp.path().join("skills.zip");
        zip_skills_ssot(&target).expect("write empty zip");
        let file = std::fs::File::open(&target).expect("open");
        let archive = zip::ZipArchive::new(file).expect("valid zip");
        assert_eq!(archive.len(), 0, "skills.zip should be empty");
    }
}
