#![allow(dead_code)]
mod child;
mod concurrency;
mod direct;
mod execute;
mod handshake;
mod notes;
mod privacy;
mod progress;
mod progress_helper;
mod protocol;
mod search;
mod stopping;
mod support;

#[path = "../support/checks.rs"]
mod checks;
#[path = "../support/daemon_file.rs"]
mod daemon_file;
#[path = "../support/harness.rs"]
mod harness;
#[path = "../support/http.rs"]
mod http;
#[path = "../support/prepared.rs"]
mod prepared;
#[path = "../support/wait.rs"]
mod wait;
