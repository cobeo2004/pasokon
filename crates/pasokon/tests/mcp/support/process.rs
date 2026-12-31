use std::process::Command;

/// Every child process of `parent`, with its `ps` state text.
pub fn children(parent: u32) -> Vec<(u32, String)> {
    let output = match Command::new("ps")
        .args(["-axo", "pid=,ppid=,stat="])
        .output()
    {
        Ok(output) => output,
        Err(_) => return Vec::new(),
    };
    if !output.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut found = Vec::new();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(pid) = parts.next().and_then(|value| value.parse::<u32>().ok()) else {
            continue;
        };
        let Some(ppid) = parts.next().and_then(|value| value.parse::<u32>().ok()) else {
            continue;
        };
        let Some(state) = parts.next() else {
            continue;
        };
        if ppid == parent {
            found.push((pid, state.to_string()));
        }
    }
    found
}

/// The process ids of every child of `parent`, from `pgrep`.
pub fn child_pids(parent: u32) -> Vec<u32> {
    let Ok(output) = Command::new("pgrep")
        .args(["-P", &parent.to_string()])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.trim().parse::<u32>().ok())
        .collect()
}

/// True while a process with `pid` exists, including a zombie.
pub fn pid_alive(pid: u32) -> bool {
    match Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "stat="])
        .output()
    {
        Ok(output) => {
            output.status.success() && !String::from_utf8_lossy(&output.stdout).trim().is_empty()
        }
        Err(_) => false,
    }
}

/// The full argument line of a process, empty when it is gone.
pub fn process_args(pid: u32) -> String {
    match Command::new("ps")
        .args(["-ww", "-p", &pid.to_string(), "-o", "args="])
        .output()
    {
        Ok(output) if output.status.success() => {
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        }
        _ => String::new(),
    }
}
