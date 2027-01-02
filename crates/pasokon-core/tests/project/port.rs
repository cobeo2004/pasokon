use pasokon_core::ErrorCode;
use pasokon_core::project::{MAX_PORT, MIN_PORT, blocked_program, check_port};

#[test]
fn port_range_edges_are_checked() {
    for port in [0, 1023, 49152, 65535] {
        let error = check_port(port).expect_err("outside range");
        assert_eq!(error.code, ErrorCode::InvalidInput);
        assert_eq!(error.message, "The port must be from 1024 to 49151.");
    }
    for port in [MIN_PORT, 1024, 5173, 49151, MAX_PORT] {
        assert_eq!(check_port(port), Ok(()), "{port}");
    }
}

#[test]
fn reserved_ports_are_blocked() {
    for port in [2375, 2376, 3211, 6768] {
        let error = check_port(port).expect_err("reserved");
        assert_eq!(error.code, ErrorCode::PortBlocked);
        assert_eq!(error.message, "This port is reserved and can't be opened.");
    }
}

#[test]
fn blocked_programs_are_refused_by_name() {
    for path in [
        "/Applications/Orca.app/Contents/MacOS/Orca",
        "/Applications/Orca.app/Contents/MacOS/Orca Helper",
        "/APPLICATIONS/ORCA.APP/Contents/MacOS/ORCA HELPER",
        "/Applications/Docker.app/Contents/MacOS/com.docker.backend",
        "/Applications/OrbStack.app/Contents/MacOS/OrbStack",
        "/usr/libexec/sshd-session",
        "/usr/sbin/sshd",
        "/opt/homebrew/bin/orca",
        "/opt/homebrew/bin/pasokon",
        "/sbin/launchd",
        "/usr/local/bin/dockerd",
        "/usr/bin/containerd",
        "/usr/local/bin/vpnkit",
        "/opt/homebrew/bin/colima",
        "/opt/homebrew/bin/limactl",
        "/opt/homebrew/bin/docker",
        "/opt/homebrew/bin/docker-compose",
        "/usr/bin/com.docker.backend",
        "orca",
        "",
    ] {
        assert!(blocked_program(path), "{path}");
    }
}

#[test]
fn ordinary_programs_and_other_orca_folders_are_allowed() {
    for path in [
        "/opt/homebrew/bin/node",
        "/Users/x/orca/app/node",
        "/Users/x/My Apps/node",
        "/Applications/Something.app/Contents/MacOS/node",
        "/Users/x/orca helper app/node",
        "/usr/bin/python3",
        "/bin/zsh",
    ] {
        assert!(!blocked_program(path), "{path}");
    }
}
