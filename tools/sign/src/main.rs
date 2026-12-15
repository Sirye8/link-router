//! Signs files for Link Router releases.
//!
//!   linkrouter-sign keygen            creates the signing key and prints the public key
//!   linkrouter-sign sign <file>...    writes <file>.sig next to each file
//!   linkrouter-sign public            prints the public key
//!
//! The key lives in %USERPROFILE%\.linkrouter\signing.key, or the file named by
//! LINKROUTER_SIGNING_KEY. It never goes in the repository.

use std::path::PathBuf;
use std::process::ExitCode;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signer, SigningKey};

fn key_path() -> PathBuf {
    if let Some(p) = std::env::var_os("LINKROUTER_SIGNING_KEY") {
        return PathBuf::from(p);
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default();
    home.join(".linkrouter").join("signing.key")
}

fn load() -> Result<SigningKey, String> {
    let path = key_path();
    let text = std::fs::read_to_string(&path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let bytes = STANDARD.decode(text.trim()).map_err(|e| e.to_string())?;
    let seed: [u8; 32] = bytes.try_into().map_err(|_| "The key file is damaged.".to_string())?;
    Ok(SigningKey::from_bytes(&seed))
}

fn public(key: &SigningKey) -> String {
    STANDARD.encode(key.verifying_key().to_bytes())
}

fn run(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("keygen") => {
            let path = key_path();
            if path.exists() {
                return Err(format!("{} already exists. Delete it first if you really want a new key.", path.display()));
            }
            let mut seed = [0u8; 32];
            getrandom::fill(&mut seed).map_err(|e| e.to_string())?;
            std::fs::create_dir_all(path.parent().unwrap_or(&path)).map_err(|e| e.to_string())?;
            std::fs::write(&path, STANDARD.encode(seed)).map_err(|e| e.to_string())?;
            println!("Created {}. Back it up somewhere safe.", path.display());
            println!("Public key (put it in crates/linkrouter-core/src/signing.rs):\n{}", public(&SigningKey::from_bytes(&seed)));
            Ok(())
        }
        Some("public") => {
            println!("{}", public(&load()?));
            Ok(())
        }
        Some("sign") if args.len() > 1 => {
            let key = load()?;
            for file in &args[1..] {
                let data = std::fs::read(file).map_err(|e| format!("Cannot read {file}: {e}"))?;
                let sig = key.sign(&data);
                std::fs::write(format!("{file}.sig"), format!("{}\n", STANDARD.encode(sig.to_bytes()))).map_err(|e| e.to_string())?;
                println!("Signed {file}");
            }
            Ok(())
        }
        _ => Err("Usage: linkrouter-sign keygen | public | sign <file>...".into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
