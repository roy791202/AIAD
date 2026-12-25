//! What a real adapter needs from outside: a program, a web page, a credential. Contracts
//! only: whoever does the real thing implements them elsewhere, and it is handed in.
//!
//! This is the one module here that other adapters may use. It is not in `ports`, because
//! the inner layers must not know the type of a credential.
use crate::ports::PortError;
use std::fmt;

/// A credential. It cannot be copied or printed; only [`Secret::reveal`] gives it out.
pub struct Secret(String);

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// For handing it to the platform. Never put it into an argument, an address, an error,
    /// a log or an audit event.
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// What a program that was started left behind. Neither a failing exit code nor `None` says
/// that it had no effect: whoever asked for a write has to look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    /// `None` when it was ended from outside.
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Runs one program. A program that fails is an answer, with its exit code. Errors mean the
/// same as for an executor: `Rejected` if it certainly was not started, `Unavailable` if
/// that is uncertain or it did not end in time.
pub trait CommandRunner {
    /// The arguments are passed on one by one, never through a shell. The credential goes
    /// into the environment of the program, never into its arguments.
    fn run(
        &self,
        program: &str,
        args: &[&str],
        credential: Option<&Secret>,
    ) -> Result<CommandOutput, PortError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

/// Reads from the network; it has no way to write. A refusal by the server is an answer,
/// with its status. Without an answer it is `Unavailable`.
pub trait HttpClient {
    /// The credential goes into a header, never into the address.
    fn get(&self, url: &str, credential: Option<&Secret>) -> Result<HttpResponse, PortError>;
}

/// Where one credential comes from. Another credential is another source.
pub trait SecretSource {
    /// `Unavailable` when there is none; the error says nothing about its content.
    fn secret(&self) -> Result<Secret, PortError>;
}
