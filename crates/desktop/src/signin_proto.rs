//! The protocol between the app and its sign-in helper process (design D7), the pure half.
//!
//! The helper is this executable started with `--sign-in-helper`. It shows a web view and ends
//! with one of four exit codes; on success it prints one line of JSON, `{"cookies":[...]}`, to
//! stdout; when it cannot start it prints one fixed word as the last line of stderr (libraries
//! may print warnings before it). The helper itself prints nothing else: no URL, no cookie name
//! or value, no OS error text.
//!
//! No type here prints a cookie value: `LoginCookie`'s `Debug` redacts it and the errors are unit
//! variants (the text of a `serde_json` error can quote the input).

use crate::login_cookies::{LoginCookie, has_session};
use serde::{Deserialize, Serialize};

/// The only argument of the helper process.
pub const HELPER_ARG: &str = "--sign-in-helper";

/// Whether `args` (`std::env::args()`, program name first) is the helper's own start.
pub fn is_helper(mut args: impl Iterator<Item = String>) -> bool {
    args.next().is_some() && args.next().as_deref() == Some(HELPER_ARG) && args.next().is_none()
}

/// How the helper ended, as its exit code says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// The cookies are on stdout.
    Cookies,
    /// The user closed the window.
    Closed,
    /// No window could be made; one word is on stderr.
    Unavailable,
    /// The app closed the helper's stdin: it is gone.
    AppGone,
}

impl Exit {
    pub fn code(self) -> i32 {
        match self {
            Exit::Cookies => 0,
            Exit::Closed => 3,
            Exit::Unavailable => 4,
            Exit::AppGone => 5,
        }
    }

    /// The meaning of a status the app read. Anything the helper does not itself use (101 of a
    /// panic, 127 of a missing library, `None` of a signal) is `Unavailable`.
    pub fn from_status(code: Option<i32>) -> Exit {
        match code {
            Some(0) => Exit::Cookies,
            Some(3) => Exit::Closed,
            Some(5) => Exit::AppGone,
            _ => Exit::Unavailable,
        }
    }
}

/// The fixed vocabulary of stderr: what stopped the helper before it showed a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    /// GTK (a display) is not available.
    GtkUnavailable,
    /// The window or its web view could not be made.
    WebviewUnavailable,
}

impl Word {
    pub fn text(self) -> &'static str {
        match self {
            Word::GtkUnavailable => "gtk-unavailable",
            Word::WebviewUnavailable => "webview-unavailable",
        }
    }

    /// The word a helper's stderr ends with: its last non-empty line, if it is exactly one of
    /// them. Libraries may print warnings before it (`libEGL warning ...`).
    pub fn parse(stderr: &str) -> Option<Word> {
        let last = stderr
            .lines()
            .rev()
            .map(str::trim)
            .find(|line| !line.is_empty())?;
        [Word::GtkUnavailable, Word::WebviewUnavailable]
            .into_iter()
            .find(|word| last == word.text())
    }
}

#[derive(Deserialize)]
struct Line {
    cookies: Vec<LoginCookie>,
}

/// `Line` for writing: the cookies are borrowed.
#[derive(Serialize)]
struct LineRef<'a> {
    cookies: &'a [LoginCookie],
}

/// The stdout line for `cookies`, without the newline.
pub fn encode(cookies: &[LoginCookie]) -> String {
    serde_json::to_string(&LineRef { cookies })
        .expect("a list of strings, booleans and numbers always serialises")
}

/// Why a stdout is not the cookie line. No variant carries text from the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineError {
    /// Nothing was printed.
    Empty,
    /// More than one line, or a line that is not `{"cookies":[...]}`.
    Malformed,
    /// Valid, but without the session cookie the helper only prints when it has seen.
    NoSession,
}

impl std::fmt::Display for LineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            LineError::Empty => "the helper printed nothing",
            LineError::Malformed => "the helper's output is not the cookie line",
            LineError::NoSession => "the helper's cookies have no session",
        })
    }
}

/// The cookies of the whole stdout of a helper that exited 0: exactly one line.
pub fn decode(stdout: &str) -> Result<Vec<LoginCookie>, LineError> {
    let line = stdout.strip_suffix('\n').unwrap_or(stdout);
    if line.is_empty() {
        return Err(LineError::Empty);
    }
    if line.contains('\n') {
        return Err(LineError::Malformed);
    }
    let Line { cookies } = serde_json::from_str(line).map_err(|_| LineError::Malformed)?;
    if has_session(&cookies) {
        Ok(cookies)
    } else {
        Err(LineError::NoSession)
    }
}

/// What reaches the helper's event loop.
pub enum Signal {
    /// The once-a-second poll; `None` when the web view could not answer.
    Poll(Option<Vec<LoginCookie>>),
    /// The user closed the window.
    WindowClosed,
    /// Stdin reached its end.
    StdinClosed,
}

/// What the helper does about a signal.
#[derive(PartialEq, Eq)]
pub enum Step {
    Continue,
    /// Print `line` (if any) and exit.
    Done {
        line: Option<String>,
        exit: Exit,
    },
}

/// The line holds cookie values: `Debug` shows that there is one, not what it says.
impl std::fmt::Debug for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Step::Continue => f.write_str("Continue"),
            Step::Done { line, exit } => f
                .debug_struct("Done")
                .field("line", &line.as_ref().map(|_| "<cookie line>"))
                .field("exit", exit)
                .finish(),
        }
    }
}

pub fn step(signal: Signal) -> Step {
    match signal {
        Signal::Poll(Some(cookies)) if has_session(&cookies) => Step::Done {
            line: Some(encode(&cookies)),
            exit: Exit::Cookies,
        },
        Signal::Poll(_) => Step::Continue,
        Signal::WindowClosed => Step::Done {
            line: None,
            exit: Exit::Closed,
        },
        Signal::StdinClosed => Step::Done {
            line: None,
            exit: Exit::AppGone,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "s3cr3t-value-0123";

    fn cookie(name: &str, domain: &str) -> LoginCookie {
        LoginCookie {
            name: name.into(),
            value: SECRET.into(),
            domain: domain.into(),
            path: "/".into(),
            expires_unix: Some(1_900_000_000),
            secure: true,
            http_only: true,
        }
    }

    fn session() -> Vec<LoginCookie> {
        vec![
            cookie("other", ".yandex.ru"),
            cookie("Session_id", ".yandex.ru"),
        ]
    }

    fn args(list: &[&str]) -> impl Iterator<Item = String> {
        list.iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .into_iter()
    }

    #[test]
    fn only_the_exact_argument_starts_the_helper() {
        assert!(is_helper(args(&["app", "--sign-in-helper"])));
        assert!(!is_helper(args(&["app"])));
        assert!(!is_helper(args(&[])));
        assert!(!is_helper(args(&["app", "--sign-in-helper", "extra"])));
        assert!(!is_helper(args(&["app", "extra", "--sign-in-helper"])));
        assert!(!is_helper(args(&["app", "--sign-in"])));
    }

    #[test]
    fn a_cookie_line_round_trips_as_one_line() {
        let line = encode(&session());
        assert!(!line.contains('\n'));
        assert!(line.starts_with("{\"cookies\":["));
        assert_eq!(decode(&line), Ok(session()));
        assert_eq!(decode(&format!("{line}\n")), Ok(session()));
    }

    #[test]
    fn nothing_printed_is_empty_not_malformed() {
        assert_eq!(decode(""), Err(LineError::Empty));
        assert_eq!(decode("\n"), Err(LineError::Empty));
    }

    #[test]
    fn a_bad_line_is_malformed() {
        let line = encode(&session());
        for bad in [
            "not json",
            "{}",
            "[]",
            "{\"cookies\":[{\"name\":\"Session_id\"}]}",
            "{\"cookies\":1}",
            // Two lines, a trailing line, and text after the object.
            &format!("{line}\n{line}"),
            &format!("{line}\nextra"),
            &format!("{line} x"),
        ] {
            assert_eq!(decode(bad), Err(LineError::Malformed), "{bad}");
        }
    }

    #[test]
    fn a_line_without_the_session_cookie_is_refused() {
        let line = encode(&[
            cookie("other", ".yandex.ru"),
            cookie("Session_id", "example.com"),
        ]);
        assert_eq!(decode(&line), Err(LineError::NoSession));
        assert_eq!(decode(&encode(&[])), Err(LineError::NoSession));
    }

    #[test]
    fn the_secret_is_in_no_error_and_no_debug_text() {
        // A value where another type is expected: the text of a `serde_json` error quotes it.
        let quoted = format!(
            "{{\"cookies\":[{{\"name\":\"{SECRET}\",\"value\":\"{SECRET}\",\"domain\":\"a\",\"path\":\"/\",\"expires_unix\":\"{SECRET}\",\"secure\":true,\"http_only\":true}}]}}"
        );
        let malformed = decode(&quoted).unwrap_err();
        assert_eq!(malformed, LineError::Malformed);
        let no_session = decode(&encode(&[cookie("other", "example.com")])).unwrap_err();
        for error in [malformed, no_session] {
            let text = format!("{error:?} {error}");
            assert!(!text.contains(SECRET), "{text}");
        }
        assert!(!format!("{:?}", session()).contains(SECRET));
        // The printed line is the payload and holds the value; the step's own `Debug` does not.
        let step = step(Signal::Poll(Some(session())));
        let Step::Done {
            line: Some(line), ..
        } = &step
        else {
            panic!("the session was not taken");
        };
        assert!(line.contains(SECRET));
        assert!(!format!("{step:?}").contains(SECRET));
    }

    #[test]
    fn exit_codes_map_both_ways() {
        for (exit, code) in [
            (Exit::Cookies, 0),
            (Exit::Closed, 3),
            (Exit::Unavailable, 4),
            (Exit::AppGone, 5),
        ] {
            assert_eq!(exit.code(), code);
            assert_eq!(Exit::from_status(Some(code)), exit);
        }
        // Every other status is "unavailable": a panic, a missing library, a kill, a signal.
        for other in [
            Some(1),
            Some(2),
            Some(101),
            Some(127),
            Some(-1),
            Some(255),
            None,
        ] {
            assert_eq!(Exit::from_status(other), Exit::Unavailable, "{other:?}");
        }
    }

    #[test]
    fn the_stderr_vocabulary_is_fixed() {
        assert_eq!(Word::GtkUnavailable.text(), "gtk-unavailable");
        assert_eq!(Word::WebviewUnavailable.text(), "webview-unavailable");
        for word in [Word::GtkUnavailable, Word::WebviewUnavailable] {
            assert_eq!(Word::parse(word.text()), Some(word));
            assert_eq!(Word::parse(&format!("{}\n", word.text())), Some(word));
        }
        // Library noise (`libEGL warning ...`) may come before the word: the word is the last line.
        assert_eq!(
            Word::parse("libEGL warning: DRI3 error\n\nlibEGL warning: x\ngtk-unavailable\n"),
            Some(Word::GtkUnavailable)
        );
        // Anything else, a longer text included, is no word.
        for other in [
            "",
            "gtk",
            "gtk-unavailable: no display",
            "gtk-unavailable\nlibEGL warning",
            "webview-unavailable now",
        ] {
            assert_eq!(Word::parse(other), None, "{other:?}");
        }
    }

    #[test]
    fn a_poll_without_the_session_goes_on_and_one_with_it_prints_and_exits() {
        assert_eq!(step(Signal::Poll(None)), Step::Continue);
        assert_eq!(step(Signal::Poll(Some(vec![]))), Step::Continue);
        assert_eq!(
            step(Signal::Poll(Some(vec![cookie("other", ".yandex.ru")]))),
            Step::Continue
        );
        let Step::Done { line, exit } = step(Signal::Poll(Some(session()))) else {
            panic!("the session was not taken");
        };
        assert_eq!(exit, Exit::Cookies);
        assert_eq!(decode(&line.unwrap()), Ok(session()));
    }

    #[test]
    fn a_closed_window_and_a_closed_stdin_print_nothing() {
        assert_eq!(
            step(Signal::WindowClosed),
            Step::Done {
                line: None,
                exit: Exit::Closed
            }
        );
        assert_eq!(
            step(Signal::StdinClosed),
            Step::Done {
                line: None,
                exit: Exit::AppGone
            }
        );
    }
}
