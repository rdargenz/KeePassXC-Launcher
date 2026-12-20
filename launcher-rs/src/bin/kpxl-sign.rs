//! Release signing for KeePassXC Launcher (Ed25519). Used by build-app.sh.
//!   kpxl-sign keygen <private-key> <public-key>   creates the pair (does not overwrite)
//!   kpxl-sign sign <private-key> <version> <sha256>   prints the signature in base64
//!   kpxl-sign pubkey <private-key>                     prints the matching public key
//! The private key must not live on OneDrive or in any synced folder.
#[path = "../sigmsg.rs"]
mod sigmsg;

use base64::Engine;
use ed25519_dalek::{Signer, SigningKey};
use rand::RngCore;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

fn load(path: &str) -> SigningKey {
    let s = std::fs::read_to_string(path).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
    let b: [u8; 32] = b64().decode(s.trim()).ok().and_then(|v| v.try_into().ok()).unwrap_or_else(|| fail("invalid private key"));
    SigningKey::from_bytes(&b)
}

fn fail(m: &str) -> ! {
    eprintln!("kpxl-sign: {m}");
    std::process::exit(1)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("keygen") if a.len() == 4 => {
            let (prv, pubp) = (&a[2], &a[3]);
            if Path::new(prv).exists() {
                fail(&format!("{prv} already exists: not overwriting"));
            }
            if let Some(d) = Path::new(prv).parent() {
                std::fs::create_dir_all(d).unwrap_or_else(|e| fail(&e.to_string()));
                let _ = std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700));
            }
            let mut seed = [0u8; 32];
            rand::rngs::OsRng.fill_bytes(&mut seed);
            let k = SigningKey::from_bytes(&seed);
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(prv).unwrap_or_else(|e| fail(&e.to_string()));
            use std::io::Write;
            writeln!(f, "{}", b64().encode(seed)).unwrap();
            std::fs::write(pubp, format!("{}\n", b64().encode(k.verifying_key().to_bytes()))).unwrap_or_else(|e| fail(&e.to_string()));
            println!("keys created: private {prv}, public {pubp}");
        }
        Some("sign") if a.len() == 5 => {
            let k = load(&a[2]);
            let sig = k.sign(sigmsg::message(&a[3], &a[4]).as_bytes());
            println!("{}", b64().encode(sig.to_bytes()));
        }
        Some("pubkey") if a.len() == 3 => {
            println!("{}", b64().encode(load(&a[2]).verifying_key().to_bytes()));
        }
        _ => fail("usage: kpxl-sign keygen <private> <public> | sign <private> <version> <sha256>"),
    }
}
