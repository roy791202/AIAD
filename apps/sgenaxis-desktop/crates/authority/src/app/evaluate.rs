//! Collect evidence, decide, audit. Implemented by PD-DA-EVALUATE-APP-01.
use crate::core::contracts::{AuthorityRequest, Decision};
use crate::ports::{
    AuditStorePort, CertificationPort, ClockPort, IdentityPort, PlatformStatusPort, PolicyPort,
    RegistryPort,
};

/// What deciding needs. It holds no executor, so deciding cannot cause a remote effect.
pub struct EvaluatePorts<'a> {
    pub registry: &'a dyn RegistryPort,
    pub identity: &'a dyn IdentityPort,
    pub certification: &'a dyn CertificationPort,
    pub clock: &'a dyn ClockPort,
    pub policy: &'a dyn PolicyPort,
    pub platform: &'a dyn PlatformStatusPort,
    pub audit: &'a mut dyn AuditStorePort,
}

pub fn evaluate(_ports: &mut EvaluatePorts<'_>, _request: &AuthorityRequest) -> Decision {
    unimplemented!("PD-DA-EVALUATE-APP-01")
}
