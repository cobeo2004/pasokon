use pasokon_core::project::{Left, left_out};

fn hidden(name: &str, is_dir: bool) {
    assert_eq!(left_out(name, is_dir), Some(Left::Hidden), "{name}");
}

fn secret(name: &str, is_dir: bool) {
    assert_eq!(left_out(name, is_dir), Some(Left::Secret), "{name}");
}

fn kept(name: &str, is_dir: bool) {
    assert_eq!(left_out(name, is_dir), None, "{name}");
}

#[test]
fn hidden_names_are_left_out_as_files_or_folders() {
    for is_dir in [false, true] {
        for name in [".git", ".GIT", ".Git", ".pasokon", ".PASOKON", ".PaSoKOn"] {
            hidden(name, is_dir);
        }
    }
    for name in [
        "node_modules",
        "NODE_MODULES",
        "Node_Modules",
        "target",
        "TARGET",
        "Target",
    ] {
        hidden(name, true);
        kept(name, false);
    }
}

#[test]
fn secret_names_are_left_out_in_every_letter_case() {
    for is_dir in [false, true] {
        for name in [
            ".env",
            ".ENV",
            ".Env",
            ".env.local",
            ".ENV.LOCAL",
            ".env.production.local",
            "server.pem",
            "SERVER.PEM",
            "Server.Pem",
            "private.key",
            "PRIVATE.KEY",
            "cert.p12",
            "CERT.P12",
            "bundle.pfx",
            "BUNDLE.PFX",
            "id_rsa",
            "id_rsa.pub",
            "id_rsax",
            "ID_RSA.PUB",
            "Id_Rsa",
            "id_dsa",
            "ID_DSA",
            "id_ecdsa",
            "ID_ECDSA",
            "id_ed25519",
            "ID_ED25519",
            ".netrc",
            ".NETRC",
            ".envrc",
            ".ENVRC",
            ".Envrc",
        ] {
            secret(name, is_dir);
        }
    }
    for (name, is_dir) in [
        (".ssh", true),
        (".SSH", true),
        (".gnupg", true),
        (".GNUPG", true),
        (".aws", true),
        (".AWS", true),
    ] {
        secret(name, is_dir);
        kept(name, false);
    }
}

#[test]
fn ordinary_names_and_others_are_kept() {
    for is_dir in [false, true] {
        for name in [
            ".gitignore",
            ".gitattributes",
            "environment",
            "env",
            "target.txt",
            "node_modules.txt",
            "key",
            "key.pem.txt",
            "netrc",
            "ssh",
            "aws",
            "README.md",
            "src",
        ] {
            kept(name, is_dir);
        }
    }
    kept("key.pem.txt", false);
}

#[test]
fn secret_folder_names_stay_files_when_files() {
    kept(".ssh", false);
    kept(".gnupg", false);
    kept(".aws", false);
}
