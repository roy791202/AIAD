//! PD-SETTINGS-LIVE-SWITCH-01: the one way from a command to the start of an agent run.
//!
//! Whether a tool may really be run is decided by the settings of the host at that moment. They
//! stay locked until the tool is started, so Live cannot end in between: a start is either
//! before that, or refused. [`DispatchHost`] is given the tool for this one start only.

use eluslot_exec::{CliAgentSettings, McpAgentSettings};
use eluslot_host::{same_project, CompositionRoot};

use crate::commands::{
    poison_dispatch, poison_host, preflight_live_agent_dispatch, resolve_bound_project_root,
    AppState, HostState,
};
use crate::dispatch::DispatchHost;
use crate::dto::{ProviderDto, StartImplementationArgs, StartRunArgs, StartRunResult};

/// What may be started for real, as the host has it now. Only [`check`] makes one.
pub(crate) struct LiveTool(Kind);

pub(crate) enum Kind {
    Cli(CliAgentSettings),
    Mcp(McpAgentSettings),
}

impl LiveTool {
    pub(crate) fn into_kind(self) -> Kind {
        self.0
    }
}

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

/// Every command that starts a run goes through here.
pub(crate) fn start_checked<A: Start>(
    app: &AppState,
    host: &HostState,
    mut args: A,
    start: fn(&mut DispatchHost, A) -> Result<StartRunResult, String>,
) -> Result<StartRunResult, String> {
    // Locked until the run is started; always the settings before the dispatch.
    let root = host.inner.lock().map_err(|_| poison_host())?;
    let live = check(&root, &mut args)?;
    let mut dispatch = app.host.lock().map_err(|_| poison_dispatch())?;
    dispatch.start_with(live, |dispatch| start(dispatch, args))
}

/// Binds the project. Gives the tool if it is to be run for real, and refuses if it may not.
fn check<A: Start>(root: &CompositionRoot, args: &mut A) -> Result<Option<LiveTool>, String> {
    let settings = root.host_settings();
    let asked = resolve_bound_project_root(args.project_root().as_deref(), settings)?;
    let (dry_run, provider) = (args.dry_run(), args.provider());
    preflight_live_agent_dispatch(settings, root.fs(), dry_run, provider)?;
    if dry_run {
        *args.project_root() = Some(asked);
        return Ok(None);
    }
    // The user turned Live on for this project and no other.
    let bound = settings.bound_project_root().unwrap_or_default();
    if !same_project(&asked, bound) {
        return Err(format!(
            "沒有啟動工具：Live 只用於目前開啟的專案（{bound}），不能用於 {asked}。"
        ));
    }
    *args.project_root() = Some(bound.to_string());
    Ok(Some(LiveTool(match provider {
        ProviderDto::Cli => Kind::Cli(settings.cli_settings_for_exec()),
        ProviderDto::Mcp => Kind::Mcp(settings.agent.mcp.clone()),
    })))
}
