//! Running the CLI: parsing, the current-thread runtime and result handling.

use std::ffi::OsString;
use std::process::ExitCode;

use clap::Parser;
use serde_json::Value;

use super::args::{Cli, Command};
use super::output;
use super::request::{self, Action, PrepareError, Prepared};
use crate::client::{self, ClientError, DaemonClient, takeover};

/// Runs the CLI for the arguments after the program name.
pub fn run(args: Vec<OsString>) -> ExitCode {
    let mut full = Vec::with_capacity(args.len() + 1);
    full.push(OsString::from("pasokon"));
    full.extend(args);
    let cli = match Cli::try_parse_from(full) {
        Ok(cli) => cli,
        Err(error) => return print_clap_error(error),
    };
    let prepared = match &cli.command {
        Command::Tools(args) => return super::tools::run(args, cli.json),
        Command::Run(args) => return super::script::run(args, cli.space.as_deref(), cli.json),
        Command::Tool(tool) => match request::prepare(tool, cli.json) {
            Ok(prepared) => prepared,
            Err(PrepareError::Usage(message)) => return output::usage_error(&message),
            Err(PrepareError::Error(error)) => return report_error(&error, cli.json),
        },
    };
    let lookup = |name: &str| std::env::var(name).ok();
    let agent = client::agent(lookup);
    let cwd = std::env::current_dir().ok();
    let space = client::space(lookup, cli.space.as_deref(), cwd.as_deref());
    let daemon = DaemonClient::new(agent, space);
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => {
            return report_error(
                &ClientError::new("backend_failed", "The command could not start."),
                cli.json,
            );
        }
    };
    runtime.block_on(execute(&daemon, prepared, cli.json))
}

pub(crate) fn print_clap_error(error: clap::Error) -> ExitCode {
    let code = error.exit_code();
    let use_stderr = error.use_stderr();
    let text = error.render().to_string();
    if use_stderr {
        output::stderr_bytes(text.as_bytes());
        return exit_code(code);
    }
    match output::stdout_bytes(text.as_bytes()) {
        Ok(()) => exit_code(code),
        Err(()) => ExitCode::from(1),
    }
}

fn exit_code(code: i32) -> ExitCode {
    if (0..=255).contains(&code) {
        ExitCode::from(code as u8)
    } else {
        ExitCode::from(2)
    }
}

async fn execute(client: &DaemonClient, prepared: Prepared, json: bool) -> ExitCode {
    let Prepared {
        action,
        tool,
        args,
        limit,
    } = prepared;
    match action {
        Action::Simple => match client.tool(tool, args, limit).await {
            Ok(value) => print_result(&value, json),
            Err(error) => report_error(&error, json),
        },
        Action::FsRead => match client.tool(tool, args, limit).await {
            Ok(value) if json => print_result(&value, true),
            Ok(value) => match output::fs_read_bytes(&value) {
                Ok(bytes) => match output::stdout_bytes(&bytes) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(()) => ExitCode::from(1),
                },
                Err(error) => report_error(&error, false),
            },
            Err(error) => report_error(&error, json),
        },
        Action::Exec => match client.tool(tool, args, limit).await {
            Ok(value) if json => print_result(&value, true),
            Ok(value) => exec_human(&value),
            Err(error) => report_error(&error, json),
        },
        Action::Eval => match client.tool(tool, args, limit).await {
            Ok(value) => {
                let printed = print_result(&value, json);
                if value.get("error").is_some() {
                    ExitCode::from(1)
                } else {
                    printed
                }
            }
            Err(error) => report_error(&error, json),
        },
        Action::Screenshot { output: target } => match client.tool(tool, args, limit).await {
            Ok(value) => screenshot_result(&value, target.as_deref(), json),
            Err(error) => report_error(&error, json),
        },
        Action::RequestHumanTakeover { once } => {
            output::stderr_line("Waiting for a person.");
            match takeover::request_human(client, args, once).await {
                Ok(value) => print_result(&value, json),
                Err(error) => report_error(&error, json),
            }
        }
        Action::TakeoverStatus => match takeover::status(client, args).await {
            Ok(value) => print_result(&value, json),
            Err(error) => report_error(&error, json),
        },
    }
}

fn print_result(value: &Value, json: bool) -> ExitCode {
    let written = if json {
        output::json_line(value)
    } else {
        output::human_json(value)
    };
    match written {
        Ok(()) => ExitCode::SUCCESS,
        Err(()) => ExitCode::from(1),
    }
}

fn report_error(error: &ClientError, json: bool) -> ExitCode {
    if json {
        let _ = output::error_json(error);
    } else {
        output::error_text(error);
    }
    ExitCode::from(1)
}

fn exec_human(result: &Value) -> ExitCode {
    let (stdout, stderr) = match output::exec_streams(result) {
        Ok(streams) => streams,
        Err(error) => return report_error(&error, false),
    };
    if output::stdout_bytes(stdout.as_bytes()).is_err() {
        return ExitCode::from(1);
    }
    output::stderr_bytes(stderr.as_bytes());
    output::exec_notices(result);
    output::exec_exit_code(result)
}

fn screenshot_result(result: &Value, target: Option<&std::path::Path>, json: bool) -> ExitCode {
    let Some(target) = target else {
        return print_result(result, true);
    };
    match output::screenshot_save(result, target) {
        Ok(size) => {
            if json {
                print_result(&output::screenshot_json(result, target), true)
            } else {
                match output::stdout_bytes(output::screenshot_line(target, size).as_bytes()) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(()) => ExitCode::from(1),
                }
            }
        }
        Err(error) => report_error(&error, json),
    }
}
