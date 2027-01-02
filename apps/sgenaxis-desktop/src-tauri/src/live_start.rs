//! PD-SETTINGS-LIVE-SWITCH-01: the one way from a command to the start of an agent run.
//!
//! Whether a tool may really be run is decided by the settings of the host at that moment. They
//! stay locked until the tool is started, so Live cannot end in between: a start is either
//! before that, or refused. Whether the project folder is still the one for which the user turned
//! Live on is asked before, without a lock, because a drive can be slow; under the lock the answer
//! is only compared. [`DispatchHost`] is given the tool for this one start only.

use std::time::{Duration, Instant};

use eluslot_host::{same_project, CompositionRoot};

use crate::commands::{
    poison_dispatch, poison_host, preflight_live_agent_dispatch, resolve_bound_project_root,
    AppState, HostState,
};
use crate::dispatch::{DispatchHost, LiveTool};
use crate::dto::{ProviderDto, StartImplementationArgs, StartRunArgs, StartRunResult};

/// What every start says about itself.
pub(crate) trait Start {
    fn provider(&self) -> ProviderDto;
    fn dry_run(&self) -> bool;
    fn project_root(&mut self) -> &mut Option<String>;
}

macro_rules! start {
    ($args:ty) => {
        impl Start for $args {
            fn provider(&self) -> ProviderDto {
                self.provider
            }
            fn dry_run(&self) -> bool {
                self.dry_run
            }
            fn project_root(&mut self) -> &mut Option<String> {
                &mut self.project_root
            }
        }
    };
}
start!(StartRunArgs);
start!(StartImplementationArgs);

/// An answer about the folder that is older does not count: the start had to wait for other work.
const FOLDER_ANSWER_LASTS: Duration = Duration::from_secs(1);

/// Every command that starts a run goes through here. It can wait, so never on the main thread.
pub(crate) fn start_checked<A: Start>(
    app: &AppState,
    host: &HostState,
    mut args: A,
    start: fn(&mut DispatchHost, A) -> Result<StartRunResult, String>,
) -> Result<StartRunResult, String> {
    for _ in 0..3 {
        let asked = match args.dry_run() {
            true => None,
            false => {
                let root = host.inner.lock().map_err(|_| poison_host())?;
                check(&root, &mut args)?;
                root.live_check()
            }
        };
        let found = asked.map(|asked| {
            let found = host.folders.ask(&asked.project);
            (asked, found, Instant::now())
        });
        // Locked until the run is started; always the settings before the dispatch.
        let mut root = host.inner.lock().map_err(|_| poison_host())?;
        let mut dispatch = app.host.lock().map_err(|_| poison_dispatch())?;
        let (project, live) = check(&root, &mut args)?;
        if let Some((asked, found, answered)) = found {
            if answered.elapsed() > FOLDER_ANSWER_LASTS {
                continue;
            }
            root.finish_live_check(&asked, &found)
                .map_err(|why| format!("沒有啟動工具：{why}"))?;
        }
        *args.project_root() = Some(project);
        return dispatch.start_with(live, |dispatch| start(dispatch, args));
    }
    Err("沒有啟動工具：程式正忙著其他工作，請稍後再試一次。".into())
}

/// Gives the project, and the tool if it is to be run for real; refuses if it may not.
fn check<A: Start>(
    root: &CompositionRoot,
    args: &mut A,
) -> Result<(String, Option<LiveTool>), String> {
    // Live also counts while its folder is still to be checked: this start does that itself.
    let settings = &root.stored_settings();
    let asked = resolve_bound_project_root(args.project_root().as_deref(), settings)?;
    let (dry_run, provider) = (args.dry_run(), args.provider());
    preflight_live_agent_dispatch(settings, root.fs(), dry_run, provider)?;
    if dry_run {
        return Ok((asked, None));
    }
    // The user turned Live on for this project and no other.
    let bound = settings.bound_project_root().unwrap_or_default();
    if !same_project(&asked, bound) {
        return Err(format!(
            "沒有啟動工具：Live 只用於目前開啟的專案（{bound}），不能用於 {asked}。"
        ));
    }
    let tool = match provider {
        ProviderDto::Cli => LiveTool::Cli(settings.cli_settings_for_exec()),
        ProviderDto::Mcp => LiveTool::Mcp(settings.agent.mcp.clone()),
    };
    Ok((bound.to_string(), Some(tool)))
}
