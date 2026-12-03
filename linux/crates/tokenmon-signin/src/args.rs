//! Command line of the helper. The parent starts it without arguments and
//! talks over stdio; the flags exist for humans and packagers.

/// What the command line asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Serve the parent on stdio.
    Run,
    /// Print usage.
    Help,
    /// Print the version.
    Version,
}

/// An argument the helper does not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownArgument(pub String);

/// Usage text of the helper called `program`.
pub fn usage(program: &str) -> String {
    format!(
        "{program}: the WebKitGTK sign-in window of TokenMon.\n\
It is started by TokenMon and speaks JSON lines on stdin and stdout.\n\
\n\
Options:\n  --help       show this text\n  --version    show the version\n"
    )
}

/// Parses the arguments after the program name.
pub fn parse<I, S>(args: I) -> Result<Command, UnknownArgument>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut command = Command::Run;
    for arg in args {
        match arg.as_ref() {
            "--help" | "-h" => command = Command::Help,
            "--version" | "-V" => command = Command::Version,
            other => return Err(UnknownArgument(other.to_owned())),
        }
    }
    Ok(command)
}
