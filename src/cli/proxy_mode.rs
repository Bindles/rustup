use std::{path::PathBuf, str::FromStr};

use crate::{
    cli::{common, job, self_update},
    command::run_command_for_dir,
    config::{ActiveSource, Cfg},
    process::Process,
    toolchain::{Override, PartialToolchainNameOrPath},
    utils::ExitCode,
};

/// Exit code used when the tool a proxy wraps cannot be started.
///
/// This is the shell convention for "command not found", so callers can tell
/// it apart from an error reported by the tool itself (see #2708).
const TOOL_NOT_FOUND_EXIT_CODE: i32 = 127;

#[tracing::instrument(level = "trace", skip(process))]
pub async fn main(arg0: &str, current_dir: PathBuf, process: &Process) -> anyhow::Result<ExitCode> {
    self_update::cleanup_self_updater(process, &process.cargo_home()?.join("bin"))?;

    let _setup = job::setup();
    let mut args = process.args_os().skip(1);

    // Check for a + toolchain specifier
    let arg1 = args.next();
    let toolchain = arg1
        .as_ref()
        .map(|arg| arg.to_string_lossy())
        .filter(|arg| arg.starts_with('+'))
        .map(|name| Override::<PartialToolchainNameOrPath>::from_str(&name[1..]))
        .transpose()?;

    // Build command args now while we know whether or not to skip arg 1.
    let cmd_args: Vec<_> = process
        .args_os()
        .skip(1 + toolchain.is_some() as usize)
        .collect();

    let cfg = Cfg::from_env(current_dir, false, true, process)?;
    let (toolchain, source) = cfg
        .local_toolchain(match toolchain {
            Some(name) => Some((
                name.resolve(&cfg)?.complete(&cfg.default_host_tuple()?)?,
                ActiveSource::CommandLine,
            )),

            None => None,
        })
        .await?;

    let mut cmd = match toolchain.command(arg0) {
        Ok(cmd) => cmd,
        Err(e) => {
            common::report_error(&e, process);
            return Ok(ExitCode(TOOL_NOT_FOUND_EXIT_CODE));
        }
    };
    cmd.env("RUSTUP_TOOLCHAIN_SOURCE", source.to_string());
    run_command_for_dir(cmd, arg0, &cmd_args).map(ExitCode::from)
}
