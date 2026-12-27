//! Host-only TCP loopback relay fixture, with optional explicit TLS. No public listener,
//! deployment, live provider adapter, provider credentials or automatic retry. A caller
//! explicitly services one accepted connection; each connection dispatches
//! at most one bounded request. HTTP framing alone does not authenticate a caller.
//! The default fixture rejects auth; the optional mock router accepts only
//! an independently issued local scoped bearer. This is not a production
//! secure channel or permission to expose the listener beyond loopback.
#![forbid(unsafe_code)]

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod transport;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub use transport::*;

#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
mod tls;
#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
pub use tls::*;

#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
mod tls_demo;
#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
pub use tls_demo::{TlsMockSummary, exercise_tls_mock_fixture};

#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
mod operator_tls;
#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
pub use operator_tls::{OperatorServeOutcome, OperatorTlsRelay};

#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
mod operator_demo;
#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
pub use operator_demo::{OperatorMockSummary, exercise_operator_tls_fixture};

#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
mod operator_run;
#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
pub use operator_run::{
    AuthorizedOperatorRun, AuthorizedPrivateOperatorRun, OperatorRunCancellation,
    OperatorRunLimits, OperatorRunReview, OperatorRunStop, OperatorRunSummary,
    PrivateOperatorRunReview,
};

#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
mod operator_provisioning;
#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
pub use operator_provisioning::{
    ApprovedOperatorProvisioning, OperatorProvisioningReview, OperatorProvisioningSummary,
    ProvisioningExportError, ReviewedInvitationDestination, exercise_operator_provisioning_fixture,
    write_private_invitation,
};

#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
mod private_deployment;
#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
pub use private_deployment::{
    ApprovedPrivateDeployment, MAX_PRIVATE_DEPLOYMENT_MANIFEST_BYTES, PrivateDeploymentError,
    PrivateDeploymentPlan,
};
