//! What a command printed, made safe to show on the island and to tell a
//! model (`daemon/jobs.rs`): secrets are dotted out, and a line that says
//! it holds one is left out whole.
//!
//! Command output is not the user's words: version strings
//! (`7.3.8-arch1-1`), UUIDs, hashes, timestamps and unit names must pass,
//! so the user-text check (`memory::looks_secret`) is too eager here. This
//! one looks for what secrets look like:
//!
//! - **an assignment of a secret**: a name that ends in password, passwd,
//!   passphrase, token, secret, psk, apikey, `_key`, `_pass`, `_pw`, `_pwd`,
//!   credential, cookie, authorization … (or is `pass`, `pw`, `pwd`, `pin`,
//!   `otp`, `auth`, `bearer`), then a value: after `:`, `=` or `,`
//!   (`export PGPASSWORD=…`, `{"accessToken":"…"}`, rclone's `pass = …`,
//!   Hyprland's `env = SMTP_PASS,…`), or after a space when the value is
//!   quoted or the name is a config key (`remote_control_password "…"`,
//!   `smtp_pass …`): the whole line goes;
//! - **a secret's flag**: the value after `--token`, `--password`, `--pw`,
//!   `--pass`, `--secret`, `--api-key` … (a word apart, after `=`, or inside
//!   JSON), and mysql's or sshpass's `-p…`;
//! - **a URL's password** (`scheme://user:password@host`) and the value
//!   after `Basic` or `Bearer`;
//! - **a token by its shape**, in any piece of a word split at punctuation
//!   (so inside JSON and `KEY=value` too) and again at `/` and `@`: a
//!   maker's prefix (`ghp_`, `github_pat_`, `glpat-`, `sk-…`, `xoxb-`,
//!   `AKIA…`, `ASIA…`, `AIza…`, `ya29.`), a JWT `eyJ….….…`, a long
//!   random-looking word (20 characters or more, mixed upper and lower case
//!   and digits), or 32 hex digits or more right after a quote (a run's
//!   token in a JSON command line);
//! - **a card number**: 13 to 19 digits that pass the Luhn check.

/// A name ending in one of these, then `:` or `=` and a value: a secret.
const SECRET_SUFFIXES: &[&str] = &[
    "password",
    "passwd",
    "passphrase",
    "token",
    "secret",
    "apikey",
    "api_key",
    "api-key",
    "_key",
    "-key",
    "accesskey",
    "privatekey",
    "credential",
    "credentials",
    "cookie",
    "authorization",
    "psk",
    "_pass",
    "-pass",
    ".pass",
    "_pw",
    "-pw",
    "_pwd",
    "-pwd",
];

/// Names that are a secret's whole name.
const SECRET_NAMES: &[&str] = &[
    "pass", "pw", "pwd", "passwd", "pin", "otp", "auth", "bearer", "session",
];

/// Words after "password" that make it a sentence, not a value.
const PROSE: &[&str] = &[
    "for",
    "is",
    "was",
    "below",
    "above",
    "again",
    "and",
    "or",
    "to",
    "the",
    "a",
    "an",
    "of",
    "in",
    "on",
    "not",
    "required",
    "incorrect",
    "changed",
    "expired",
    "updated",
    "set",
    "prompt",
    "authentication",
    "agent",
    "manager",
    "store",
    "field",
    "please",
    "with",
    "from",
    "has",
    "will",
    "must",
    "you",
    "your",
];

/// Flags whose value is a secret.
const SECRET_FLAGS: &[&str] = &[
    "--token",
    "--password",
    "--passwd",
    "--secret",
    "--api-key",
    "--apikey",
    "--auth",
    "--access-token",
    "--client-secret",
    "--pw",
    "--pwd",
    "--pass",
    "--passphrase",
];

const PREFIXES: &[&str] = &[
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "sk-",
    "sk_live_",
    "sk_test_",
    "rk_live_",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "xoxe-",
    "xapp-",
    "AKIA",
    "ASIA",
    "AIza",
    "ya29.",
    "npm_",
    "pypi-",
    "hf_",
    "dop_v1_",
    "shpat_",
    "glsa_",
];

/// Characters a word is split at to find a secret inside it.
fn is_punct(c: char) -> bool {
    "\"'`:,;={}[]()<>".contains(c)
}

/// One piece of a word (no punctuation in it) that looks like a secret.
pub fn secret_word(w: &str) -> bool {
    let t = w;
    if t.len() < 8 {
        return false;
    }
    if PREFIXES
        .iter()
        .any(|p| t.starts_with(p) && t.len() >= p.len() + 8)
    {
        return true;
    }
    // a JWT: three base64url parts, the first a JSON header
    if t.starts_with("eyJ") && t.split('.').count() == 3 && t.len() >= 30 {
        return true;
    }
    if t.starts_with(['/', '~', '.']) || t.contains('@') {
        return false;
    }
    let upper = t.chars().filter(char::is_ascii_uppercase).count();
    let lower = t.chars().filter(char::is_ascii_lowercase).count();
    let digits = t.chars().filter(char::is_ascii_digit).count();
    let alnum = upper + lower + digits;
    let random = (t.len() >= 20 && upper >= 2 && lower >= 2 && digits >= 2)
        || (t.len() >= 30 && upper >= 4 && lower >= 4 && digits >= 1);
    random && alnum * 10 >= t.len() * 8
}

/// Luhn's check, for 13 to 19 digits.
fn luhn(digits: &[u32]) -> bool {
    if !(13..=19).contains(&digits.len()) {
        return false;
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| {
            if i % 2 == 1 {
                let x = d * 2;
                if x > 9 { x - 9 } else { x }
            } else {
                *d
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

/// Card numbers in a line, dotted out.
fn cards(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let mut j = i;
            let mut digits = Vec::new();
            while j < chars.len() {
                if let Some(d) = chars[j].to_digit(10) {
                    digits.push(d);
                    j += 1;
                } else if (chars[j] == ' ' || chars[j] == '-')
                    && j + 1 < chars.len()
                    && chars[j + 1].is_ascii_digit()
                {
                    j += 1;
                } else {
                    break;
                }
            }
            if luhn(&digits) {
                out.push_str("••••");
            } else {
                out.extend(&chars[i..j]);
            }
            i = j;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// A name that holds a secret: `PGPASSWORD`, `accessToken`, `pass`,
/// `SMTP_PASS`, `dbPass`.
fn secret_name(name: &str) -> bool {
    let n = name.to_lowercase();
    SECRET_NAMES.contains(&n.as_str())
        || SECRET_SUFFIXES.iter().any(|s| n.ends_with(s))
        || (name.len() > 4 && ["Pass", "Pw", "Pwd"].iter().any(|s| name.ends_with(s)))
}

/// A line that assigns a secret: a secret's name, then (past spaces and
/// quotes) `:`, `=` or `,`, then a value of three characters or more; or,
/// for a config key (`smtp_pass`, `remote_control_password`) or a quoted
/// value, the value after the space.
fn assigns_secret(line: &str) -> bool {
    let b: Vec<char> = line.chars().collect();
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.';
    let mut i = 0;
    while i < b.len() {
        if !ident(b[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && ident(b[i]) {
            i += 1;
        }
        let name: String = b[start..i].iter().collect();
        let name = name.trim_matches(['-', '.']);
        if !secret_name(name) {
            continue;
        }
        // a config key (`smtp_pass`), not a word of a sentence
        let key = name.contains(['_', '-']);
        let mut j = i;
        while j < b.len() && matches!(b[j], ' ' | '\t' | '"' | '\'') {
            j += 1;
        }
        let gap: String = b[i..j].iter().collect();
        let spaced = gap.contains([' ', '\t']);
        let quoted = gap.contains(['"', '\'']);
        let from = if j < b.len() && matches!(b[j], ':' | '=') {
            Some(j + 1)
        } else if j < b.len() && b[j] == ',' && (key || quoted) {
            // Hyprland's `env = SMTP_PASS,…`, a call's ("SMTP_PASS", "…")
            Some(j + 1)
        } else if j < b.len() && spaced && (key || gap.ends_with(['"', '\''])) {
            Some(j)
        } else {
            None
        };
        if let Some(from) = from {
            let value: String = b[from..]
                .iter()
                .collect::<String>()
                .trim_start_matches([' ', '\t', '"', '\'', '='])
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != '"' && *c != '\'' && *c != ',')
                .collect();
            if value.chars().count() >= 3 {
                return true;
            }
        }
    }
    false
}

/// 32 hex digits or more: a run's token, a key.
fn long_hex(p: &str) -> bool {
    p.len() >= 32 && p.chars().all(|c| c.is_ascii_hexdigit())
}

/// One piece, dotted when it looks like a secret; a piece with `/` or `@`
/// in it (a path, a URL, an address) is looked at in parts too.
fn dot_piece(piece: &str, after_quote: bool, after_flag: bool, out: &mut String) {
    if piece.is_empty() {
        return;
    }
    if secret_word(piece) || (after_quote && long_hex(piece)) || (after_flag && piece.len() >= 3) {
        out.push_str("••••");
        return;
    }
    if !piece.contains(['/', '@']) {
        out.push_str(piece);
        return;
    }
    let mut part = String::new();
    for c in piece.chars() {
        if c == '/' || c == '@' {
            if secret_word(&part) {
                out.push_str("••••");
            } else {
                out.push_str(&part);
            }
            part.clear();
            out.push(c);
        } else {
            part.push(c);
        }
    }
    if secret_word(&part) {
        out.push_str("••••");
    } else {
        out.push_str(&part);
    }
}

/// A word with every secret-looking piece in it dotted (and, inside JSON
/// or after `=`, the piece after a secret's flag).
fn dot_pieces(w: &str) -> String {
    let mut out = String::with_capacity(w.len());
    let mut piece = String::new();
    let mut after_quote = false;
    let mut after_flag = false;
    let mut flag_seen = false;
    for c in w.chars() {
        if is_punct(c) {
            if !piece.is_empty() {
                flag_seen = SECRET_FLAGS.contains(&piece.to_lowercase().as_str());
                dot_piece(&piece, after_quote, after_flag, &mut out);
                after_flag = false;
                piece.clear();
            }
            if flag_seen && c != '"' && c != '\'' && c != ',' && c != '=' && c != ':' {
                flag_seen = false;
            }
            after_flag |= flag_seen;
            after_quote = c == '"' || c == '\'';
            out.push(c);
        } else {
            if piece.is_empty() {
                flag_seen = false;
            }
            piece.push(c);
        }
    }
    dot_piece(&piece, after_quote, after_flag, &mut out);
    out
}

/// A URL's password dotted: `scheme://user:password@host`.
fn url_passwords(l: &str) -> std::borrow::Cow<'_, str> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"(?i)\b([a-z][a-z0-9+.\-]*://[^\s/@:]*):([^\s/@]+)@").expect("regex")
    });
    re.replace_all(l, "$1:••••@")
}

/// One line of output, safe to show and to tell: a secret assignment left
/// out whole, a secret flag's value, secret-looking pieces and card numbers
/// dotted.
pub fn line(l: &str) -> String {
    if assigns_secret(l) {
        return "(a line that looked like a secret was left out)".into();
    }
    // a key, a token, a run's token alone on a line
    let t = l.trim();
    if t.len() >= 32 && t.chars().all(|c| c.is_ascii_hexdigit()) {
        return l.replace(t, "••••");
    }
    let l = url_passwords(l);
    let words: Vec<&str> = l.split(' ').collect();
    // each word's program name: past a path and leading punctuation
    // (`hl.exec_once("mysql -p…")`, `/usr/bin/curl`)
    let low: Vec<String> = words
        .iter()
        .map(|w| {
            w.rsplit(['/', '(', '"', '\'', '=', '`'])
                .next()
                .unwrap_or(w)
                .to_lowercase()
        })
        .collect();
    let has = |names: &[&str]| low.iter().any(|w| names.contains(&w.as_str()));
    // mysql -pS3cret, sshpass -p S3cret, 7z -pS3cret
    let p_flag = has(&[
        "mysql",
        "mariadb",
        "mysqldump",
        "mysqladmin",
        "sshpass",
        "7z",
        "7za",
        "7zz",
        "7zr",
        "rar",
        "unrar",
    ]);
    // curl -u bob:S3cret
    let curl = has(&["curl"]);
    // smbclient -U bob%S3cret
    let smb = has(&[
        "smbclient",
        "rpcclient",
        "net",
        "smbget",
        "smbcacls",
        "mount.cifs",
    ]);
    // redis-cli -a S3cret
    let redis = has(&["redis-cli", "valkey-cli", "keydb-cli"]);
    // zip -P S3cret, unzip -P S3cret
    let zip = has(&["zip", "unzip", "zipcloak"]);
    // htpasswd -b file bob S3cret: the last word is the password
    let htpasswd = has(&["htpasswd"])
        && words
            .iter()
            .any(|w| w.starts_with('-') && !w.starts_with("--") && w.contains('b'));
    // echo S3cret | sudo -S …: what is echoed is a password
    let sudo_stdin = {
        static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        RE.get_or_init(|| {
            regex::Regex::new(r"\bsudo\b[^|;&]*?\s(?:-[a-zA-Z]*S[a-zA-Z]*|--stdin)(?:\s|$)")
                .expect("regex")
        })
        .is_match(&l)
    };
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    let mut dot_next = false;
    // what a typing tool types, what is echoed into `sudo -S`
    let mut dot_rest = false;
    // the value after curl's -u (user:password) or smbclient's -U
    // (user%password)
    let mut split_next: Option<char> = None;
    let last_word = words.iter().rposition(|w| !w.is_empty());
    for (i, w) in words.iter().enumerate() {
        if dot_next && !w.is_empty() {
            out.push("••••".into());
            dot_next = false;
            continue;
        }
        if let Some(sep) = split_next.take()
            && let Some((user, _)) = w.split_once(sep)
        {
            out.push(format!("{user}{sep}••••"));
            continue;
        }
        let lw = low[i].as_str();
        if dot_rest {
            if *w == "|" || w.starts_with('|') || lw == "sudo" {
                dot_rest = false;
            } else if !w.is_empty() && !w.starts_with('-') {
                out.push("••••".into());
                continue;
            }
        }
        if ["wtype", "wl-copy", "dotool"].contains(&lw)
            || (lw == "type" && i > 0 && ["ydotool", "xdotool"].contains(&low[i - 1].as_str()))
            || (sudo_stdin && (lw == "echo" || lw == "printf"))
        {
            out.push(w.to_string());
            dot_rest = true;
            continue;
        }
        if htpasswd && Some(i) == last_word && i > 0 {
            out.push("••••".into());
            continue;
        }
        // `… password S3cret` (nmcli, netrc): the word itself (no comma
        // after it), before a value (not a flag, not a word of a sentence);
        // `pass` only before a word that is not plain lowercase
        // (as a command line spells it: lowercase)
        let bare = w.trim_start_matches(|c: char| is_punct(c));
        let value_next = words.get(i + 1).is_some_and(|n| {
            !n.is_empty() && !n.starts_with('-') && !PROSE.contains(&n.to_lowercase().as_str())
        });
        if value_next
            && (["password", "passwd", "psk"].contains(&bare)
                || (bare == "pass"
                    && words
                        .get(i + 1)
                        .is_some_and(|n| !n.chars().all(|c| c.is_ascii_lowercase()))))
        {
            out.push(w.to_string());
            dot_next = true;
            continue;
        }
        // `Authorization: Basic …`, `Bearer …`: the value after it
        let last = lw.rsplit(|c: char| is_punct(c)).next().unwrap_or(lw);
        if (last == "basic" || last == "bearer")
            && words
                .get(i + 1)
                .is_some_and(|n| n.trim_matches(is_punct).len() >= 8)
        {
            out.push(w.to_string());
            dot_next = true;
            continue;
        }
        if SECRET_FLAGS.contains(&lw)
            || (p_flag && lw == "-p")
            || (redis && lw == "-a")
            || (zip && lw == "-p" && w.starts_with("-P"))
        {
            out.push(w.to_string());
            dot_next = true;
            continue;
        }
        if (curl && ["-u", "--user", "--proxy-user", "-U"].contains(w))
            || (smb && ["-U", "--user"].contains(w))
        {
            out.push(w.to_string());
            split_next = Some(if curl { ':' } else { '%' });
            continue;
        }
        if let Some((flag, value)) = w.split_once('=') {
            let fl = flag.to_lowercase();
            if SECRET_FLAGS.contains(&fl.as_str()) {
                out.push(format!("{flag}=••••"));
                continue;
            }
            let sep = if curl && (fl == "--user" || fl == "--proxy-user") {
                Some(':')
            } else if smb && fl == "--user" {
                Some('%')
            } else {
                None
            };
            if let Some(sep) = sep
                && let Some((user, _)) = value.split_once(sep)
            {
                out.push(format!("{flag}={user}{sep}••••"));
                continue;
            }
        }
        if p_flag && w.starts_with("-p") && w.len() > 2 && !w.starts_with("--") {
            out.push("-p••••".into());
            continue;
        }
        out.push(dot_pieces(w));
    }
    cards(&out.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUT: &str = "(a line that looked like a secret was left out)";

    #[test]
    fn what_commands_print_passes() {
        for l in [
            "7.3.8-arch1-1",
            "Linux emoh 7.3.8-arch1-1 #1 SMP PREEMPT_DYNAMIC x86_64 GNU/Linux",
            "UUID=4f9c0d1e-8b7a-4c3d-9e2f-1a2b3c4d5e6f /home btrfs",
            "commit 9f2c1e0b7a6d5c4b3a2918f7e6d5c4b3a2918f7e",
            "MemTotal:       15727380 kB",
            "\"started_ms\": 1797186286467,",
            "dbus-org.freedesktop.NetworkManager1.service loaded",
            "Failed to refresh token for the session",
            "pam_unix(sudo:session): session opened for user root(uid=0)",
            "ewe-companion.service - Shaun, the ewe companion",
            "https://github.com/prj786/ewe-companion/releases/tag/v0.4.0-beta",
            "/home/you/.local/share/ewe/VERSION",
            "pin-entry 1.3.0",
            "ActiveState=active",
            "Dec 13 21:46:30 emoh systemd[1]: Started Session 2 of User you.",
        ] {
            assert_eq!(line(l), l, "{l}");
        }
    }

    #[test]
    fn secrets_are_dotted_or_left_out() {
        assert_eq!(
            line("using key sk-ant-api03-abcDEF1234567890xyz now"),
            "using key •••• now"
        );
        assert_eq!(line("remote ghp_x8K2aZ9qL4mN7pR1sT3uV5wY"), "remote ••••");
        for l in [
            "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abcdefghij",
            "API token: ghp_x8K2aZ9qL4mN7pR1sT3uV5wY",
            "password=hunter2",
            "DB_PASSWORD = correct-horse",
            "client_secret: 8f8a7c6b5d4e",
            // the security review's finds (2026-12-13)
            r#"{"claudeAiOauth":{"accessToken":"sk-ant-oat01-CANARYtokenAbCdEfGhIjKlMnOpQrStUvWxYz0123456789"}}"#,
            "export PGPASSWORD=CANARY-HISTORY-1",
            "pass = n0tmyrealpass",
            "AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI",
            "  \"refreshToken\": \"abc123def\",",
            "wifi.psk: hunter22",
        ] {
            assert_eq!(line(l), OUT, "{l}");
        }
        assert_eq!(
            line("card 4111 1111 1111 1111 on file"),
            "card •••• on file"
        );
        assert_eq!(
            line("AWS key AKIAIOSFODNN7EXAMPLE and wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY"),
            "AWS key •••• and ••••"
        );
        // a token inside JSON or after `=` without a secret's name
        assert_eq!(
            line(r#"{"a":"sk-ant-oat01-CANARYtokenAbCdEfGhIjKl0123"}"#),
            r#"{"a":"••••"}"#
        );
        assert_eq!(line("GH=ghp_x8K2aZ9qL4mN7pR1sT3uV5wY"), "GH=••••");
        // flags and -p
        assert_eq!(
            line("└─4242 ewe-companion mcp --token 0123456789abcdef0123456789abcdef"),
            "└─4242 ewe-companion mcp --token ••••"
        );
        // `--password=…` is an assignment too: the whole line goes
        assert_eq!(line("x --password=S3cret y"), OUT);
        assert_eq!(line("mysql -u root -pS3cret db"), "mysql -u root -p•••• db");
        assert_eq!(
            line("sshpass -p 'S3cret' ssh host"),
            "sshpass -p •••• ssh host"
        );
    }

    #[test]
    fn the_recheck_finds_are_dotted_or_left_out() {
        // the adversarial re-check's canary files (2026-12-14): each line
        // either goes whole or keeps no canary
        let lines = [
            "SMTP_PASS=CANARY_smtp_pass_4",
            "DB_PW=CANARY-db-pw-5",
            "NEXTCLOUD_APP_PASSWORD=CANARY-nc-6",
            "RESTIC_REPO=s3:https://AKIAQWERTYUIOP12:CANARYs3secret7@host/b",
            "MY_SERVICE_AUTH_HEADER=Basic Q0FOQVJZOmh1bnRlcjI=",
            r#"remote_control_password "CANARYkittyRC" ls send-text"#,
            "env = SMTP_PASS,CANARY_hunter2_smtp",
            "exec-once = mysync --pw CANARY_syncpw_3 --login bob",
            r#"hl.env("SMTP_PASS", "CANARY_lua_8")"#,
            "smtp_pass CANARY_plain_9",
            "dbPass: CANARY_camel_10",
            "Authorization: Basic Q0FOQVJZOmh1bnRlcjI=",
            "curl -H 'Authorization: Bearer CANARYbearer11xyz' x",
            "mysync --pass=CANARY_12 x",
            "postgres://bob:CANARY_pg_13@db.local/x",
            "//server/share /mnt cifs username=bob,password=CANARY_14 0 0",
            // a run's token in Claude Code's --mcp-config, as `systemctl
            // status` printed it
            r#"└─4242 claude -p --mcp-config {"mcpServers":{"shaun":{"type":"stdio","command":"ewe-companion","args":["mcp","--token","0123456789abcdef0123456789abcdef"]}}}"#,
            r#"{"token":"0123456789abcdef0123456789abcdef"}"#,
            r#"x '0123456789abcdef0123456789abcdef'"#,
            "python3 -c pass --pw CANARY_15 https://u:CANARY_16@h/",
        ];
        for l in lines {
            let r = line(l);
            assert!(
                !r.contains("CANARY") && !r.contains("0123456789abcdef0123456789abcdef"),
                "{l} -> {r}"
            );
            assert!(
                !r.contains("Q0FOQVJZOmh1bnRlcjI") && !r.contains("AKIAQWERTYUIOP12"),
                "{l} -> {r}"
            );
        }
        // what must still pass
        for l in [
            "Failed to refresh token, retrying",
            "Enter the password below",
            "Started systemd-ask-password-wall.path - Forward Password Requests to Wall.",
            "commit 9f2c1e0b7a6d5c4b3a2918f7e6d5c4b3a2918f7e",
            "pass the salt",
            "https://github.com/prj786/ewe-companion",
            "monitor=,preferred,auto,1",
            "font_size 11",
        ] {
            assert_eq!(line(l), l, "{l}");
        }
    }

    #[test]
    fn the_final_passes_finds_are_dotted() {
        // the final adversarial pass (2026-12-14): each keeps no canary
        for l in [
            "nmcli device wifi connect Home password CANARYwifi1",
            "machine example.com login bob password CANARYnetrc2",
            "pass CANARY_pass3",
            "curl -u bob:CANARYcurl4 https://x/",
            "curl --user=bob:CANARYcurl5 https://x/",
            "smbclient //h/s -U bob%CANARYsmb6",
            "redis-cli -a CANARYredis7 ping",
            "7z x a.7z -pCANARY7z8",
            "unzip -P CANARYzip9 a.zip",
            "htpasswd -b /etc/x bob CANARYht10",
            "htpasswd -bc /etc/x bob CANARYht11",
            "echo CANARYsudo12 | sudo -S pacman -Syu",
            "printf '%s\\n' CANARYsudo13 | sudo --stdin true",
            "wtype CANARYtype14",
            "wtype -d 10 CANARY type15",
            "ydotool type CANARYtype16",
            r#"hl.exec_once("mysql -pCANARYmysql17 db")"#,
            "0123456789abcdef0123456789abcdef",
            "  0123456789abcdef0123456789abcdef0123456789abcdef  ",
        ] {
            let r = line(l);
            assert!(
                !r.contains("CANARY") && !r.contains("0123456789abcdef0123456789abcdef"),
                "{l} -> {r}"
            );
        }
        // and the user part stays (it says which login)
        assert_eq!(
            line("curl -u bob:CANARY4 https://x/"),
            "curl -u bob:•••• https://x/"
        );
        assert_eq!(
            line("smbclient //h/s -U bob%CANARY6"),
            "smbclient //h/s -U bob%••••"
        );
        // what must still pass
        for l in [
            "pass the salt",
            "Wrong password, try again",
            "curl -s https://example.com",
            "echo hello world",
            "unzip -l a.zip",
        ] {
            assert_eq!(line(l), l, "{l}");
        }
    }
}
