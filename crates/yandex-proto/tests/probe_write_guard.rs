//! Command-path regression for `BT_WRITE_ONLY_CHAT` in `bt-probe`: the real binary, a dummy
//! session and a loopback listener named in every proxy variable. A refused write must exit with
//! code 2 and the guard's message and print nothing on stdout. If a future edit moved the session
//! load, the client, the CSRF request or the socket ahead of the guard, the exit code (a real
//! attempt ends in 1) or the message would change; that is the primary signal.
//!
//! The guarantee that no real host is contacted comes from the OS, not from the proxy variables:
//! every `bt-probe` subprocess runs under macOS `sandbox-exec` with a profile that denies all
//! network access except loopback. The HTTP requests (registry, bootstrap, the CSRF exchange, all
//! `reqwest`, which honours the proxy variables) land on the loopback sentinel, which counts them.
//! The push socket does not: `ws.rs` connects with `tokio_tungstenite::connect_async_tls_with_config`,
//! which ignores the environment and would connect directly. Under the sandbox such a connect
//! (or any other non-loopback one) fails with EPERM before a packet leaves the machine, so a
//! regression that put a socket write ahead of the guard shows up as a changed exit code or
//! message, never as traffic to the real push host.
//!
//! Without `sandbox-exec` (non-macOS) the tests do not run the probe unsandboxed: each one prints
//! a skip message and returns. On macOS a `sandbox-exec` that exists but cannot apply the profile
//! (for instance when the tests already run inside another sandbox) fails the suite loudly.

use std::io::ErrorKind;
use std::net::TcpListener;
use std::process::{Command, Output};
use std::sync::LazyLock;

use yandex_proto::runtime::RuntimeDir;
use yandex_proto::session::{Identity, Session, SessionCookie};

const GUID: &str = "c9a71201-70b5-992e-61f2-b27e2d3fc8fb";
const OTHER_CHAT: &str = "0/0/some-other-chat";
const THREAD: &str = "100/0/00000000-0000-4000-8000-0000000000c1_1784000000001001";
/// The chat `THREAD` hangs on: a limit that names one does not allow a write to the other.
const CHAT: &str = "0/0/00000000-0000-4000-8000-0000000000c1";

const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";
/// Everything allowed except network access, which is allowed to loopback only. The later rule
/// wins, so a connect to any non-loopback address fails with EPERM before leaving the machine.
const SANDBOX_PROFILE: &str = r#"(version 1)
(allow default)
(deny network*)
(allow network* (remote ip "localhost:*"))"#;

/// Whether `sandbox-exec` exists. One that exists but cannot apply the profile panics instead of
/// silently dropping the guard coverage.
static SANDBOX_AVAILABLE: LazyLock<bool> = LazyLock::new(|| {
    match Command::new(SANDBOX_EXEC)
        .args(["-p", SANDBOX_PROFILE, "/usr/bin/true"])
        .output()
    {
        Ok(out) => {
            assert!(
                out.status.success(),
                "{SANDBOX_EXEC} cannot apply the loopback-only profile (already inside a sandbox?): {}",
                String::from_utf8_lossy(&out.stderr)
            );
            true
        }
        Err(e) if e.kind() == ErrorKind::NotFound => false,
        Err(e) => panic!("{SANDBOX_EXEC} failed to start: {e}"),
    }
});

/// Whether probe subprocesses can run sandboxed. `false` (with a message) only when
/// `sandbox-exec` does not exist, i.e. off macOS: the probe is never run unsandboxed, because a
/// guard regression could then open a direct socket to a real host.
fn sandbox_ready() -> bool {
    let ready = *SANDBOX_AVAILABLE;
    if !ready {
        eprintln!(
            "SKIPPED: {SANDBOX_EXEC} is unavailable; the probe is not run without the network sandbox"
        );
    }
    ready
}

fn dummy_session(dir: &RuntimeDir) {
    Session {
        cookies: vec![SessionCookie {
            name: "Session_id".into(),
            value: "dummy-not-a-real-cookie".into(),
            domain: ".yandex.ru".into(),
            path: "/".into(),
            expires_unix: None,
            secure: true,
            http_only: true,
        }],
        identity: Identity {
            uid: Some("1".into()),
            guid: GUID.into(),
            display_name: None,
        },
    }
    .save(dir)
    .unwrap();
}

struct Run {
    output: Output,
    connections: usize,
    /// The `BT_WRITE_ONLY_CHAT` the run had, when it was set.
    limit: Option<String>,
}

impl Run {
    fn stderr(&self) -> String {
        String::from_utf8_lossy(&self.output.stderr).into_owned()
    }

    /// The run was refused by the guard: exit code 2, `needle` on stderr, nothing on stdout, no
    /// connection, and no chat id on stderr: neither the limit nor a chat the command was given
    /// (an id is an account's data, and stderr is logged).
    fn assert_refused(&self, args: &[&str], needle: &str) {
        let stderr = self.stderr();
        assert_eq!(self.output.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(
            stderr.contains("BT_WRITE_ONLY_CHAT") && stderr.contains(needle),
            "{args:?}: {stderr}"
        );
        let ids = args
            .iter()
            .copied()
            .chain(self.limit.as_deref())
            .filter(|value| value.contains('/') || (value.len() >= 16 && value.contains('_')));
        for id in ids {
            assert!(
                !stderr.contains(id),
                "{args:?}: stderr names {id}: {stderr}"
            );
        }
        assert!(
            self.output.stdout.is_empty(),
            "{args:?}: {}",
            String::from_utf8_lossy(&self.output.stdout)
        );
        assert_eq!(
            self.connections, 0,
            "{args:?}: the probe sent an HTTP request through the proxy"
        );
    }
}

/// Runs `bt-probe args` under the loopback-only sandbox with `BT_WRITE_ONLY_CHAT=limit`. Every
/// proxy variable points at a loopback listener, which counts the HTTP connections the run opens
/// (not the push socket, which the sandbox would refuse).
fn probe(args: &[&str], limit: &str, with_session: bool) -> Run {
    probe_with_limit(args, Some(limit), with_session)
}

/// `probe`, with `limit == None` leaving `BT_WRITE_ONLY_CHAT` unset.
fn probe_with_limit(args: &[&str], limit: Option<&str>, with_session: bool) -> Run {
    let sentinel = TcpListener::bind("127.0.0.1:0").unwrap();
    sentinel.set_nonblocking(true).unwrap();
    let proxy = format!("http://{}", sentinel.local_addr().unwrap());
    let runtime = tempfile::tempdir().unwrap();
    if with_session {
        dummy_session(&RuntimeDir::new(runtime.path()));
    }
    let mut command = Command::new(SANDBOX_EXEC);
    command
        .args(["-p", SANDBOX_PROFILE, env!("CARGO_BIN_EXE_bt-probe")])
        .args(args)
        .env_clear()
        .env("BT_RUNTIME_DIR", runtime.path())
        .env("HTTP_PROXY", &proxy)
        .env("HTTPS_PROXY", &proxy)
        .env("ALL_PROXY", &proxy)
        .env("http_proxy", &proxy)
        .env("https_proxy", &proxy)
        .env("all_proxy", &proxy);
    if let Some(limit) = limit {
        command.env("BT_WRITE_ONLY_CHAT", limit);
    }
    let output = command.output().unwrap();
    let mut connections = 0;
    while sentinel.accept().is_ok() {
        connections += 1;
    }
    Run {
        output,
        connections,
        limit: limit.map(str::to_owned),
    }
}

fn own_chat() -> String {
    format!("{GUID}_{GUID}")
}

#[test]
fn self_writes_to_a_chat_the_limit_does_not_name_are_refused_before_any_connection() {
    if !sandbox_ready() {
        return;
    }
    let commands: [&[&str]; 7] = [
        &["react-self", "5", "100101"],
        &["react-self", "5", "remove"],
        &["send-self", "hello"],
        &["edit-self", "5", "hello"],
        &["edit-self", "5", "hello", "--important"],
        &["delete-self", "5"],
        &["typing-self"],
    ];
    for args in commands {
        probe(args, OTHER_CHAT, true).assert_refused(args, "nothing was sent");
    }
}

/// `--chat` naming another chat is an error of its own, whatever the limit: before any connection,
/// and without naming the chat asked for (stderr is logged).
#[test]
fn a_self_command_told_another_chat_is_refused_without_naming_it() {
    if !sandbox_ready() {
        return;
    }
    let commands: [&[&str]; 5] = [
        &["send-self", "hello", "--chat", OTHER_CHAT],
        &["edit-self", "5", "hello", "--chat", OTHER_CHAT],
        &["delete-self", "5", "--chat", OTHER_CHAT],
        &["react-self", "5", "100101", "--chat", OTHER_CHAT],
        &["typing-self", "--chat", OTHER_CHAT],
    ];
    for args in commands {
        for limit in [None, Some(OTHER_CHAT)] {
            let run = probe_with_limit(args, limit, true);
            let stderr = run.stderr();
            assert_eq!(run.output.status.code(), Some(2), "{args:?}: {stderr}");
            assert!(stderr.contains("self chat only"), "{args:?}: {stderr}");
            assert!(!stderr.contains(OTHER_CHAT), "{args:?}: {stderr}");
            assert!(run.output.stdout.is_empty(), "{args:?}");
            assert_eq!(run.connections, 0, "{args:?}");
        }
    }
}

#[test]
fn named_chat_writes_are_refused_before_the_session_or_any_connection() {
    if !sandbox_ready() {
        return;
    }
    let own = own_chat();
    let commands: [Vec<&str>; 3] = [
        vec!["seen", &own, "5", "--seq", "3"],
        vec!["delete", &own, "5"],
        vec!["typing", &own],
    ];
    for args in &commands {
        // No stored session at all: the guard answers first.
        probe(args, OTHER_CHAT, false).assert_refused(args, "nothing was sent");
        probe(args, OTHER_CHAT, true).assert_refused(args, "nothing was sent");
    }
}

#[test]
fn every_creation_command_is_refused_whatever_the_limit_names() {
    if !sandbox_ready() {
        return;
    }
    let own = own_chat();
    let commands: [&[&str]; 3] = [
        &["create-private", GUID, "--confirm-create"],
        &["create-chat", "Team", GUID, "--confirm-create"],
        &["create-channel", "News", "--confirm-create"],
    ];
    for args in commands {
        for limit in [OTHER_CHAT, own.as_str()] {
            // With and without a stored session: the guard runs before the session is read.
            probe(args, limit, false).assert_refused(args, "a new chat can never be that chat");
            probe(args, limit, true).assert_refused(args, "a new chat can never be that chat");
        }
    }
}

#[test]
fn an_empty_limit_refuses_every_write_command() {
    if !sandbox_ready() {
        return;
    }
    let own = own_chat();
    let commands: [Vec<&str>; 9] = [
        vec!["react-self", "5", "100101"],
        vec!["send-self", "hello"],
        vec!["seen", &own, "5", "--seq", "3"],
        vec!["delete", &own, "5"],
        vec!["create-private", GUID, "--confirm-create"],
        vec!["create-chat", "Team", GUID, "--confirm-create"],
        vec!["create-channel", "News", "--confirm-create"],
        vec!["status-set", "away", "--confirm-status"],
        vec!["mute", &own, "off", "--confirm-write"],
    ];
    for args in &commands {
        probe(args, "  ", true).assert_refused(args, "set but empty");
    }
}

#[test]
fn create_channel_without_the_flag_prints_the_plan_and_sends_nothing() {
    if !sandbox_ready() {
        return;
    }
    // No limit, no stored session: nothing is read, nothing is connected, the plan goes to stderr.
    let args = ["create-channel", "News"];
    let run = probe_with_limit(&args, None, false);
    let stderr = run.stderr();
    assert_eq!(run.output.status.code(), Some(2), "{stderr}");
    for needle in [
        "\"News\"",
        "channel: true",
        "is_public: true",
        "--confirm-create",
    ] {
        assert!(stderr.contains(needle), "{needle}: {stderr}");
    }
    assert!(!stderr.contains("usage: bt-probe"), "{stderr}");
    assert!(run.output.stdout.is_empty());
    assert_eq!(run.connections, 0);
}

#[test]
fn create_channel_usage_errors_exit_with_code_2_before_the_guard_or_a_connection() {
    if !sandbox_ready() {
        return;
    }
    let commands: [Vec<&str>; 4] = [
        vec!["create-channel"],
        vec!["create-channel", " ", "--confirm-create"],
        vec!["create-channel", "News", GUID, "--confirm-create"],
        vec![
            "create-channel",
            "News",
            "--confirm-create",
            "--confirm-create",
        ],
    ];
    for args in &commands {
        let run = probe(args, &own_chat(), true);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(stderr.contains("usage: bt-probe"), "{args:?}: {stderr}");
        assert!(run.output.stdout.is_empty(), "{args:?}");
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

/// A status change has no chat that could match the variable, so any value refuses it, before the
/// session is read and before any connection.
#[test]
fn status_set_is_refused_whatever_the_limit_names() {
    if !sandbox_ready() {
        return;
    }
    let own = own_chat();
    let commands: [&[&str]; 4] = [
        &["status-set", "default", "--confirm-status"],
        &["status-set", "away", "--minutes", "30", "--confirm-status"],
        &["status-set", "dnd", "--until-midnight", "--confirm-status"],
        &["status-set", "busy", "--confirm-status", "--minutes", "5"],
    ];
    for args in commands {
        for limit in [OTHER_CHAT, own.as_str()] {
            probe(args, limit, false).assert_refused(args, "a status has no chat");
            probe(args, limit, true).assert_refused(args, "a status has no chat");
        }
    }
}

#[test]
fn saved_status_set_requires_confirmation_and_an_unset_guard_before_any_connection() {
    if !sandbox_ready() {
        return;
    }
    for mut args in [
        vec!["saved-status-set", "add", "\u{2615}", "SENTINEL"],
        vec!["saved-status-set", "remove", "17", "\u{2615}", "SENTINEL"],
    ] {
        let run = probe_with_limit(&args, None, false);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(2));
        assert!(stderr.contains("--confirm-bucket") && stderr.contains("nothing was sent"));
        assert!(!stderr.contains("usage:") && !stderr.contains("SENTINEL"));
        assert!(!stderr.contains('\u{2615}'));
        assert!(run.output.stdout.is_empty());
        assert_eq!(run.connections, 0);
        args.push("--confirm-bucket");
        for limit in [OTHER_CHAT, own_chat().as_str()] {
            let run = probe(&args, limit, true);
            run.assert_refused(&args, "a status has no chat");
            assert!(!run.stderr().contains("SENTINEL") && !run.stderr().contains('\u{2615}'));
        }
    }
}

#[test]
fn status_set_without_the_flag_prints_the_plan_and_sends_nothing() {
    if !sandbox_ready() {
        return;
    }
    // No limit, no stored session: nothing is read, nothing is connected, the plan goes to stderr.
    let args = ["status-set", "dnd", "--minutes", "30"];
    let run = probe_with_limit(&args, None, false);
    let stderr = run.stderr();
    assert_eq!(run.output.status.code(), Some(2), "{stderr}");
    for needle in [
        "do not disturb",
        "notifications off",
        "30 minutes",
        "nothing was sent",
        "--confirm-status",
    ] {
        assert!(stderr.contains(needle), "{needle}: {stderr}");
    }
    assert!(!stderr.contains("usage: bt-probe"), "{stderr}");
    assert!(run.output.stdout.is_empty());
    assert_eq!(run.connections, 0);
}

#[test]
fn status_set_usage_errors_exit_with_code_2_before_the_guard_or_a_connection() {
    if !sandbox_ready() {
        return;
    }
    let commands: [Vec<&str>; 6] = [
        vec!["status-set"],
        vec!["status-set", "sleepy", "--confirm-status"],
        vec!["status-set", "away", "--minutes", "0", "--confirm-status"],
        vec![
            "status-set",
            "away",
            "--minutes",
            "5",
            "--until-midnight",
            "--confirm-status",
        ],
        vec!["status-set", "away", "--text", "hello", "--confirm-status"],
        vec!["status-set", "away", "--confirm-status", "--confirm-status"],
    ];
    for args in &commands {
        let run = probe(args, &own_chat(), true);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(stderr.contains("usage: bt-probe"), "{args:?}: {stderr}");
        assert!(run.output.stdout.is_empty(), "{args:?}");
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

/// A mute writes into one chat's entry, so the limit must name that chat: another chat is refused
/// before the session is read and before any connection, whatever the word.
#[test]
fn mute_is_refused_when_the_limit_names_another_chat() {
    if !sandbox_ready() {
        return;
    }
    let chat = own_chat();
    for word in ["off", "on"] {
        let args = ["mute", chat.as_str(), word, "--confirm-write"];
        for with_session in [false, true] {
            probe(&args, OTHER_CHAT, with_session).assert_refused(&args, "nothing was sent");
            probe(&args, "  ", with_session).assert_refused(&args, "set but empty");
        }
    }
}

#[test]
fn mute_passes_the_guard_when_the_limit_is_unset_or_names_its_chat() {
    if !sandbox_ready() {
        return;
    }
    let chat = own_chat();
    for word in ["off", "on"] {
        let args = ["mute", chat.as_str(), word, "--confirm-write"];
        for limit in [None, Some(chat.as_str())] {
            // No stored session: a command that passed the guard stops at loading it (exit 1, not
            // the guard's 2), before any connection is made.
            let run = probe_with_limit(&args, limit, false);
            let stderr = run.stderr();
            assert_eq!(run.output.status.code(), Some(1), "{args:?}: {stderr}");
            assert!(
                stderr.contains("no stored session") && !stderr.contains("refusing"),
                "{args:?}: {stderr}"
            );
            assert!(run.output.stdout.is_empty(), "{args:?}");
            assert_eq!(run.connections, 0, "{args:?}");
        }
    }
}

#[test]
fn mute_without_the_flag_prints_the_plan_and_sends_nothing() {
    if !sandbox_ready() {
        return;
    }
    // No limit, no stored session: nothing is read, nothing is connected, the plan goes to
    // stderr and names no chat.
    let chat = own_chat();
    for (word, ends) in [("off", "muted"), ("on", "unmuted")] {
        let args = ["mute", chat.as_str(), word];
        let run = probe_with_limit(&args, None, false);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(2), "{stderr}");
        for needle in ["nothing was sent", "chat_mutings", "--confirm-write", ends] {
            assert!(stderr.contains(needle), "{needle}: {stderr}");
        }
        assert!(!stderr.contains(&chat), "{stderr}");
        assert!(!stderr.contains("usage: bt-probe"), "{stderr}");
        assert!(run.output.stdout.is_empty());
        assert_eq!(run.connections, 0);
    }
}

#[test]
fn mute_usage_errors_exit_with_code_2_before_the_guard_or_a_connection() {
    if !sandbox_ready() {
        return;
    }
    let chat = own_chat();
    let commands: [Vec<&str>; 7] = [
        vec!["mute"],
        vec!["mute", &chat],
        vec!["mute", &chat, "--confirm-write"],
        vec!["mute", &chat, "maybe", "--confirm-write"],
        vec!["mute", " ", "off", "--confirm-write"],
        vec!["mute", &chat, "off", "--confirm-create"],
        vec!["mute", &chat, "off", "--confirm-write", "--confirm-write"],
    ];
    for args in &commands {
        let run = probe(args, &chat, true);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(stderr.contains("usage: bt-probe"), "{args:?}: {stderr}");
        assert!(run.output.stdout.is_empty(), "{args:?}");
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

#[test]
fn send_reply_is_refused_unless_the_limit_names_its_chat() {
    if !sandbox_ready() {
        return;
    }
    let chat = own_chat();
    let commands: [Vec<&str>; 2] = [
        vec!["send-reply", &chat, "hello", "--reply", "5"],
        vec![
            "send-reply",
            &chat,
            "hello",
            "--reply",
            "5",
            "--quote",
            "a quote",
        ],
    ];
    for args in &commands {
        // Unset: unlike the other writes, no limit does not mean "allowed".
        for with_session in [false, true] {
            probe_with_limit(args, None, with_session).assert_refused(args, "not set");
            probe(args, OTHER_CHAT, with_session).assert_refused(args, "nothing was sent");
            probe(args, "  ", with_session).assert_refused(args, "set but empty");
        }
    }
}

#[test]
fn send_reply_passes_the_guard_when_the_limit_names_its_chat() {
    if !sandbox_ready() {
        return;
    }
    let chat = own_chat();
    for args in [
        vec!["send-reply", &chat, "hello", "--reply", "5"],
        vec!["send-reply", &chat, "hello", "--reply", "5", "--quote", "q"],
    ] {
        // No stored session: a command that passed the guard stops at loading it (exit 1, not the
        // guard's 2), before any connection is made.
        let run = probe(&args, &chat, false);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(1), "{args:?}: {stderr}");
        assert!(
            stderr.contains("no stored session") && !stderr.contains("refusing"),
            "{args:?}: {stderr}"
        );
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

#[test]
fn send_reply_usage_errors_exit_with_code_2_before_the_guard_or_a_connection() {
    if !sandbox_ready() {
        return;
    }
    let chat = own_chat();
    let commands: [Vec<&str>; 5] = [
        vec!["send-reply"],
        vec!["send-reply", &chat],
        vec!["send-reply", &chat, "hello"],
        vec!["send-reply", &chat, "hello", "--reply", "x"],
        vec!["send-reply", &chat, "hello", "--reply", "5", "--bogus", "1"],
    ];
    for args in &commands {
        let run = probe(args, &chat, true);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(stderr.contains("usage: bt-probe"), "{args:?}: {stderr}");
        assert!(run.output.stdout.is_empty(), "{args:?}");
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

/// The writes that go out only when the limit names their target, each with that target.
fn strict_writes() -> Vec<(&'static str, Vec<&'static str>)> {
    let threads = [
        vec!["thread-join", THREAD, "--confirm-write"],
        vec!["thread-leave", THREAD, "--confirm-write"],
        vec!["send-to", THREAD, "hello"],
        vec!["edit-in", THREAD, "5", "hello"],
        vec!["react-in", THREAD, "5", "100101"],
        vec!["react-in", THREAD, "5", "remove"],
        vec!["delete", THREAD, "5"],
        vec!["seen", THREAD, "5", "--seq", "3"],
    ];
    let chats = [
        vec!["leave", CHAT, "--confirm-leave"],
        vec!["edit-chat", CHAT, "--title", "New", "--confirm-write"],
        vec![
            "edit-chat",
            CHAT,
            "--confirm-write",
            "--description",
            "",
            "--title",
            "New",
        ],
    ];
    threads
        .into_iter()
        .map(|args| (THREAD, args))
        .chain(chats.into_iter().map(|args| (CHAT, args)))
        .collect()
}

#[test]
fn strict_writes_are_refused_unless_the_limit_names_the_exact_target() {
    if !sandbox_ready() {
        return;
    }
    for (target, args) in &strict_writes() {
        for with_session in [false, true] {
            probe_with_limit(args, None, with_session).assert_refused(args, "it is not set");
            for limit in [OTHER_CHAT, THREAD, CHAT] {
                if limit != *target {
                    probe(args, limit, with_session).assert_refused(args, "nothing was sent");
                }
            }
            for blank in ["", "  "] {
                probe(args, blank, with_session).assert_refused(args, "set but empty");
            }
        }
    }
}

#[test]
fn strict_writes_pass_the_guard_when_the_limit_names_their_target() {
    if !sandbox_ready() {
        return;
    }
    for (target, args) in &strict_writes() {
        // No stored session: a command that passed the guard stops at loading it (exit 1, not the
        // guard's 2), before any connection is made.
        let run = probe(args, target, false);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(1), "{args:?}: {stderr}");
        assert!(
            stderr.contains("no stored session") && !stderr.contains("refusing"),
            "{args:?}: {stderr}"
        );
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

#[test]
fn thread_join_and_leave_without_the_flag_print_the_plan_and_send_nothing() {
    if !sandbox_ready() {
        return;
    }
    for (command, method) in [
        ("thread-join", "join_to_thread"),
        ("thread-leave", "leave_thread"),
    ] {
        // Even a limit that names the thread does not replace the flag.
        for limit in [None, Some(THREAD)] {
            let run = probe_with_limit(&[command, THREAD], limit, true);
            let stderr = run.stderr();
            assert_eq!(run.output.status.code(), Some(2), "{stderr}");
            for needle in [method, "nothing was sent", "--confirm-write"] {
                assert!(stderr.contains(needle), "{needle}: {stderr}");
            }
            assert!(!stderr.contains(THREAD), "{stderr}");
            assert!(!stderr.contains("usage: bt-probe"), "{stderr}");
            assert!(run.output.stdout.is_empty());
            assert_eq!(run.connections, 0);
        }
    }
}

/// The plan names the request and the fields, never the chat or the texts, and even a limit that
/// names the chat does not replace the flag.
#[test]
fn a_chat_change_without_the_flag_prints_the_plan_and_sends_nothing() {
    if !sandbox_ready() {
        return;
    }
    let commands: [(&[&str], &[&str]); 2] = [
        (
            &["edit-chat", CHAT, "--title", "SENTINEL-TITLE"],
            &["set_chat_info", "title", "--confirm-write"],
        ),
        (&["leave", CHAT], &["one leave", "--confirm-leave"]),
    ];
    for (args, needles) in commands {
        for limit in [None, Some(CHAT)] {
            let run = probe_with_limit(args, limit, true);
            let stderr = run.stderr();
            assert_eq!(run.output.status.code(), Some(2), "{stderr}");
            assert!(stderr.contains("nothing was sent"), "{stderr}");
            for needle in needles {
                assert!(stderr.contains(needle), "{needle}: {stderr}");
            }
            for absent in [CHAT, "SENTINEL", "usage: bt-probe"] {
                assert!(!stderr.contains(absent), "{absent}: {stderr}");
            }
            assert!(run.output.stdout.is_empty());
            assert_eq!(run.connections, 0);
        }
    }
}

#[test]
fn strict_write_usage_errors_exit_with_code_2_before_the_guard_or_a_connection() {
    if !sandbox_ready() {
        return;
    }
    let commands: Vec<Vec<&str>> = vec![
        vec!["thread-join"],
        vec!["thread-leave", " ", "--confirm-write"],
        // An ordinary chat is not a thread.
        vec!["thread-leave", CHAT, "--confirm-write"],
        vec!["thread-join", THREAD, "--confirm-create"],
        vec!["thread-join", THREAD, "--confirm-write", "--confirm-write"],
        vec!["send-to", THREAD],
        vec!["send-to", THREAD, "hello", "--reply", "5"],
        vec!["edit-in", THREAD, "5"],
        vec!["edit-in", THREAD, "x", "hello"],
        vec!["react-in", THREAD, "5"],
        vec!["react-in", THREAD, "x", "100101"],
        vec!["react-in", THREAD, "5", "0"],
        // A thread is not a chat with settings, whatever the limit names.
        vec!["edit-chat", THREAD, "--title", "New", "--confirm-write"],
        vec!["edit-chat", CHAT, "--confirm-write"],
        vec!["edit-chat", CHAT, "--title", " ", "--confirm-write"],
        vec!["edit-chat", CHAT, "--title", "New", "--confirm-leave"],
        vec!["leave"],
        vec!["leave", " ", "--confirm-leave"],
        vec!["leave", THREAD, "--confirm-leave"],
        vec!["leave", CHAT, "--confirm-write"],
        vec!["leave", CHAT, "--confirm-leave", "--confirm-leave"],
    ];
    for args in &commands {
        let run = probe(args, THREAD, true);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(stderr.contains("usage: bt-probe"), "{args:?}: {stderr}");
        assert!(run.output.stdout.is_empty(), "{args:?}");
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

#[test]
fn seen_needs_its_sequence_number_and_a_bare_one_is_a_usage_error() {
    if !sandbox_ready() {
        return;
    }
    let chat = own_chat();
    let commands: [Vec<&str>; 4] = [
        vec!["seen", &chat, "5"],
        vec!["seen", &chat, "5", "--seq"],
        vec!["seen", &chat, "5", "--seq", "x"],
        vec!["seen", &chat, "x", "--seq", "3"],
    ];
    for args in &commands {
        let run = probe(args, &chat, true);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(stderr.contains("usage: bt-probe"), "{args:?}: {stderr}");
        assert!(run.output.stdout.is_empty(), "{args:?}");
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

#[test]
fn delete_passes_the_guard_when_the_limit_names_its_chat_and_chat_counters_has_no_guard() {
    if !sandbox_ready() {
        return;
    }
    let chat = own_chat();
    // Neither refuses: with no stored session each stops at loading it (exit 1, not the guard's 2),
    // before any connection. `chat-counters` is a read, so it ignores a limit that names another chat.
    for (args, limit) in [
        (vec!["delete", &chat, "5"], chat.as_str()),
        (vec!["chat-counters", &chat], OTHER_CHAT),
    ] {
        let run = probe(&args, limit, false);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(1), "{args:?}: {stderr}");
        assert!(
            stderr.contains("no stored session") && !stderr.contains("refusing"),
            "{args:?}: {stderr}"
        );
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

#[test]
fn delete_and_chat_counters_usage_errors_exit_with_code_2_before_a_connection() {
    if !sandbox_ready() {
        return;
    }
    let chat = own_chat();
    let commands: [Vec<&str>; 5] = [
        vec!["delete"],
        vec!["delete", &chat],
        vec!["delete", &chat, "x"],
        vec!["chat-counters"],
        vec!["chat-counters", &chat, "extra"],
    ];
    for args in &commands {
        let run = probe(args, &chat, true);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(stderr.contains("usage: bt-probe"), "{args:?}: {stderr}");
        assert!(run.output.stdout.is_empty(), "{args:?}");
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

#[test]
fn the_thread_reads_are_not_gated_by_the_write_limit_and_send_nothing_without_a_session() {
    if !sandbox_ready() {
        return;
    }
    let chat = own_chat();
    // Reads: a limit that names another chat does not refuse them (no `refusing`, no exit 2);
    // with no stored session each stops at loading it, before any connection or request.
    let commands: [Vec<&str>; 15] = [
        vec!["threads"],
        vec!["threads", "--keys", "--min-ts", "5", "--drop-parent"],
        vec!["threads", "--since-newest", "--drop-parent"],
        vec!["threads", "--limit", "301"],
        vec!["threads", "--only-timestamps"],
        vec![
            "threads",
            "--only-timestamps",
            "--drop-payload",
            "--drop-parent",
            "--after-newest",
        ],
        vec!["thread-parents", &chat],
        vec!["thread-history", &chat],
        vec![
            "thread-history",
            &chat,
            "--before",
            "9",
            "--limit",
            "3",
            "--keys",
        ],
        vec![
            "thread-history",
            "--thread",
            "0",
            "--next-page",
            "--limit",
            "3",
        ],
        vec![
            "thread-history",
            "--thread",
            "0",
            "--to-end",
            "--limit",
            "3",
        ],
        vec!["thread-rights"],
        vec!["thread-counters", THREAD],
        vec!["thread-derived", "refused", "0"],
        vec!["thread-derived", "no-thread", "2"],
    ];
    for args in &commands {
        let run = probe(args, OTHER_CHAT, false);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(1), "{args:?}: {stderr}");
        assert!(
            stderr.contains("no stored session") && !stderr.contains("refusing"),
            "{args:?}: {stderr}"
        );
        assert!(run.output.stdout.is_empty(), "{args:?}");
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

#[test]
fn thread_usage_errors_exit_with_code_2_before_the_session_or_a_connection() {
    if !sandbox_ready() {
        return;
    }
    let chat = own_chat();
    let commands: [Vec<&str>; 25] = [
        vec!["threads", "--min-ts", "x"],
        vec!["threads", "stray"],
        vec!["threads", "--since-newest", "--min-ts", "5"],
        vec!["threads", "--after-newest", "--min-ts", "5"],
        vec!["threads", "--after-newest", "--since-newest"],
        vec!["threads", "--only-timestamps", "--only-timestamps"],
        vec!["threads", "--drop-payload", "1"],
        vec!["threads", "--limit", "0"],
        vec!["threads", "--limit", "x"],
        vec!["thread-parents"],
        vec!["thread-parents", &chat, "--keys"],
        vec!["thread-history"],
        vec!["thread-history", &chat, "--limit", "0"],
        vec!["thread-history", &chat, "--before", "x"],
        vec!["thread-history", "--thread", "x"],
        vec![
            "thread-history",
            "--thread",
            "1",
            "--next-page",
            "--before",
            "5",
        ],
        vec![
            "thread-history",
            "--thread",
            "1",
            "--to-end",
            "--before",
            "5",
        ],
        vec!["thread-history", "--thread", "1", "--to-end", "--next-page"],
        vec!["thread-derived"],
        vec!["thread-rights", "x"],
        vec!["thread-counters"],
        // An ordinary chat is not a thread.
        vec!["thread-counters", CHAT],
        vec!["thread-counters", THREAD, "extra"],
        vec!["thread-derived", "refused", "x"],
        vec!["thread-derived", "other", "1"],
    ];
    for args in &commands {
        let run = probe(args, &chat, true);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(stderr.contains("usage: bt-probe"), "{args:?}: {stderr}");
        assert!(run.output.stdout.is_empty(), "{args:?}");
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

#[test]
fn the_buckets_read_is_not_gated_by_the_write_limit_and_sends_nothing_without_a_session() {
    if !sandbox_ready() {
        return;
    }
    // A read: a limit that names another chat does not refuse it (no `refusing`, no exit 2); with
    // no stored session it stops at loading it, before any connection or request.
    for args in [vec!["buckets"], vec!["buckets", "--keys"]] {
        let run = probe(&args, OTHER_CHAT, false);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(1), "{args:?}: {stderr}");
        assert!(
            stderr.contains("no stored session") && !stderr.contains("refusing"),
            "{args:?}: {stderr}"
        );
        assert!(run.output.stdout.is_empty(), "{args:?}");
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

#[test]
fn buckets_usage_errors_exit_with_code_2_before_the_session_or_a_connection() {
    if !sandbox_ready() {
        return;
    }
    for args in [
        vec!["buckets", "--keys", "--keys"],
        vec!["buckets", "stray"],
        vec!["buckets", "--version", "3"],
    ] {
        let run = probe(&args, &own_chat(), true);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(stderr.contains("usage: bt-probe"), "{args:?}: {stderr}");
        assert!(run.output.stdout.is_empty(), "{args:?}");
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

#[test]
fn the_status_watch_read_is_not_gated_by_the_write_limit_and_sends_nothing_without_a_session() {
    if !sandbox_ready() {
        return;
    }
    // A read (the own-guid subscribe): a limit that names another chat does not refuse it (no
    // `refusing`, no exit 2); with no stored session it stops at loading it, before any
    // connection, and prints nothing on stdout.
    for args in [vec!["status-watch"], vec!["status-watch", "--seconds", "5"]] {
        let run = probe(&args, OTHER_CHAT, false);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(1), "{args:?}: {stderr}");
        assert!(
            stderr.contains("no stored session") && !stderr.contains("refusing"),
            "{args:?}: {stderr}"
        );
        assert!(run.output.stdout.is_empty(), "{args:?}");
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

#[test]
fn status_watch_usage_errors_exit_with_code_2_before_the_session_or_a_connection() {
    if !sandbox_ready() {
        return;
    }
    for args in [
        vec!["status-watch", "--seconds"],
        vec!["status-watch", "--seconds", "0"],
        vec!["status-watch", "--seconds", "3601"],
        vec!["status-watch", "--confirm-status"],
        vec!["status-watch", "away"],
    ] {
        let run = probe(&args, &own_chat(), true);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(stderr.contains("usage: bt-probe"), "{args:?}: {stderr}");
        assert!(run.output.stdout.is_empty(), "{args:?}");
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

#[test]
fn the_presence_read_is_not_gated_by_the_write_limit_and_sends_nothing_without_a_session() {
    if !sandbox_ready() {
        return;
    }
    // A read (a subscribe to one person's presence): a limit that names another chat does not
    // refuse it (no `refusing`, no exit 2); with no stored session it stops at loading it,
    // before any connection, and prints nothing on stdout.
    for args in [
        vec!["presence", "00000000-0000-4000-8000-000000000001"],
        vec!["presence", "g1", "--seconds", "5"],
        vec!["presence", "--partner", "peer_me"],
    ] {
        let run = probe(&args, OTHER_CHAT, false);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(1), "{args:?}: {stderr}");
        assert!(
            stderr.contains("no stored session") && !stderr.contains("refusing"),
            "{args:?}: {stderr}"
        );
        assert!(run.output.stdout.is_empty(), "{args:?}");
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

#[test]
fn presence_usage_errors_exit_with_code_2_before_the_session_or_a_connection() {
    if !sandbox_ready() {
        return;
    }
    for args in [
        vec!["presence"],
        vec!["presence", "--seconds", "5"],
        vec!["presence", "g1", "--seconds"],
        vec!["presence", "g1", "--seconds", "0"],
        vec!["presence", "g1", "--seconds", "3601"],
        vec!["presence", "g1", "g2"],
        vec!["presence", "--partner", "no-separator"],
        vec!["presence", "g1", "--heartbeat"],
    ] {
        let run = probe(&args, &own_chat(), true);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(stderr.contains("usage: bt-probe"), "{args:?}: {stderr}");
        assert!(run.output.stdout.is_empty(), "{args:?}");
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

#[test]
fn the_call_entries_read_is_not_gated_by_the_write_limit_and_sends_nothing_without_a_session() {
    if !sandbox_ready() {
        return;
    }
    // A read (socket history of the account's chats): a limit that names another chat does not
    // refuse it (no `refusing`, no exit 2); with no stored session it stops at loading it,
    // before any connection, and prints nothing on stdout.
    for args in [vec!["call-entries"], vec!["call-entries", "--chats", "3"]] {
        let run = probe(&args, OTHER_CHAT, false);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(1), "{args:?}: {stderr}");
        assert!(
            stderr.contains("no stored session") && !stderr.contains("refusing"),
            "{args:?}: {stderr}"
        );
        assert!(run.output.stdout.is_empty(), "{args:?}");
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

#[test]
fn call_entries_usage_errors_exit_with_code_2_before_the_session_or_a_connection() {
    if !sandbox_ready() {
        return;
    }
    for args in [
        vec!["call-entries", "--chats"],
        vec!["call-entries", "--chats", "0"],
        vec!["call-entries", "--chats", "x"],
        vec!["call-entries", "--chats", "1", "--chats", "2"],
        vec!["call-entries", "stray"],
    ] {
        let run = probe(&args, &own_chat(), true);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(stderr.contains("usage: bt-probe"), "{args:?}: {stderr}");
        assert!(run.output.stdout.is_empty(), "{args:?}");
        assert_eq!(run.connections, 0, "{args:?}");
    }
}

#[test]
fn the_meeting_info_read_is_not_gated_by_the_write_limit_and_sends_nothing_without_a_session() {
    if !sandbox_ready() {
        return;
    }
    // A read (the chat list): a limit that names another chat does not refuse it (no `refusing`,
    // no exit 2); with no stored session it stops at loading it, before any connection, and
    // prints nothing on stdout.
    let run = probe(&["meeting-info"], OTHER_CHAT, false);
    let stderr = run.stderr();
    assert_eq!(run.output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("no stored session") && !stderr.contains("refusing"),
        "{stderr}"
    );
    assert!(run.output.stdout.is_empty());
    assert_eq!(run.connections, 0);
}

#[test]
fn meeting_info_usage_errors_exit_with_code_2_before_the_session_or_a_connection() {
    if !sandbox_ready() {
        return;
    }
    for args in [
        vec!["meeting-info", "--keys"],
        vec!["meeting-info", "--chats", "1"],
        vec!["meeting-info", "stray"],
    ] {
        let run = probe(&args, &own_chat(), true);
        let stderr = run.stderr();
        assert_eq!(run.output.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(stderr.contains("usage: bt-probe"), "{args:?}: {stderr}");
        assert!(run.output.stdout.is_empty(), "{args:?}");
        assert_eq!(run.connections, 0, "{args:?}");
    }
}
