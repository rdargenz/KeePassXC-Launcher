//! Signed message for a release (shared by the app and kpxl-sign).
//! Signing version + sha256 of the zip binds the signature to exactly that package.
pub fn message(version: &str, sha256: &str) -> String {
    format!("kpxl-release-v1\n{}\n{}\n", version.trim(), sha256.trim().to_ascii_lowercase())
}
