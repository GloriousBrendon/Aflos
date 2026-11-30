//! `aflos-integration-sign`: the maintainer's tool for official
//! integrations (SPEC-integrations T6).
//!
//! - `aflos-integration-sign keygen <secret file>`: a new key pair; the
//!   private key goes in the file (readable only by you), the public key is
//!   printed (it goes in Aflos).
//! - `aflos-integration-sign sign <secret file> <aflos-integration.toml>`:
//!   writes `aflos-integration.toml.sig` beside it.

use aflos_integration::signing;
use std::io::Read;

fn fail(why: &str) -> ! {
    eprintln!("{why}");
    std::process::exit(1)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["keygen", file] => {
            if std::path::Path::new(file).exists() {
                fail("that file exists; refusing to overwrite a key");
            }
            let mut bytes = [0u8; 32];
            std::fs::File::open("/dev/urandom")
                .and_then(|mut r| r.read_exact(&mut bytes))
                .unwrap_or_else(|e| fail(&format!("no randomness: {e}")));
            let secret: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            std::fs::write(file, &secret).unwrap_or_else(|e| fail(&e.to_string()));
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600));
            }
            println!("{}", signing::public_of(&secret).expect("a fresh key"));
        }
        ["sign", file, manifest] => {
            let secret = std::fs::read_to_string(file).unwrap_or_else(|e| fail(&e.to_string()));
            let text = std::fs::read_to_string(manifest).unwrap_or_else(|e| fail(&e.to_string()));
            let sig = signing::sign(&text, secret.trim())
                .unwrap_or_else(|| fail("that isn't a private key"));
            let out = std::path::Path::new(manifest).with_file_name(signing::FILE);
            std::fs::write(&out, sig).unwrap_or_else(|e| fail(&e.to_string()));
            println!("wrote {}", out.display());
        }
        _ => fail(
            "usage: aflos-integration-sign keygen <secret file> | sign <secret file> <aflos-integration.toml>",
        ),
    }
}
