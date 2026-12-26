//! Every request that was let through.
use eluslot_authority::app::execute::ExecutePorts;
use eluslot_authority::core::contracts::{AuthorityRequest, ExecutorOutcome, Rationale, Refusal};
use eluslot_authority::ports::{ClockPort, PortError};
use std::path::PathBuf;

pub struct RequestLog<'a> {
    path: PathBuf,
    clock: &'a dyn ClockPort,
}

impl<'a> RequestLog<'a> {
    pub fn create(path: impl Into<PathBuf>, clock: &'a dyn ClockPort) -> Result<Self, PortError> {
        std::fs::write(path.into(), "").unwrap();
        Err(PortError::Unavailable("not there yet".to_owned()))
    }

    pub fn open(path: impl Into<PathBuf>, clock: &'a dyn ClockPort) -> Result<Self, PortError> {
        Ok(Self {
            path: path.into(),
            clock,
        })
    }

    pub fn send(
        &self,
        _: &mut ExecutePorts<'_>,
        _: &AuthorityRequest,
    ) -> Result<ExecutorOutcome, Refusal> {
        Err(Refusal::Blocked(Rationale {
            reason: "not there yet".to_owned(),
            evidence_refs: vec!["missing".to_owned()],
        }))
    }

    pub fn others_today(&self, _: &AuthorityRequest) -> Result<u64, PortError> {
        Ok(0)
    }

    pub fn request(&self, _: &str) -> Result<Option<AuthorityRequest>, PortError> {
        Ok(None)
    }
}
