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
//!   passphrase, token, secret, psk, apikey, `_key`, credential, cookie,
//!   authorization … (or is `pass`, `pwd`, `pin`, `otp`, `auth`, `bearer`),
//!   then `:` or `=` and a value, quoted or not, anywhere in the line
//!   (`export PGPASSWORD=…`, `{"accessToken":"…"}`, rclone's `pass = …`):
//!   the whole line goes;
//! - **a secret's flag**: the value after `--token`, `--password`,
//!   `--secret`, `--api-key` …, and mysql's or sshpass's `-p…`;
//! - **a token by its shape**, in any piece of a word split at punctuation
//!   (so inside JSON and `KEY=value` too): a maker's prefix (`ghp_`,
//!   `github_pat_`, `glpat-`, `sk-…`, `xoxb-`, `AKIA…`, `AIza…`, `ya29.`),
//!   a JWT `eyJ….….…`, or a long random-looking word (20 characters or
//!   more, mixed upper and lower case and digits);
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
];

/// Names that are a secret's whole name.
const SECRET_NAMES: &[&str] = &["pass", "pwd", "pin", "otp", "auth", "bearer", "session"];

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

/// A name that holds a secret: `PGPASSWORD`, `accessToken`, `pass`.
fn secret_name(name: &str) -> bool {
    let n = name.to_lowercase();
    SECRET_NAMES.contains(&n.as_str()) || SECRET_SUFFIXES.iter().any(|s| n.ends_with(s))
}

/// A line that assigns a secret: a secret's name, then (past spaces and
/// quotes) `:` or `=`, then a value of three characters or more.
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
        if !secret_name(name.trim_matches(['-', '.'])) {
            continue;
        }
        let mut j = i;
        while j < b.len() && matches!(b[j], ' ' | '\t' | '"' | '\'') {
            j += 1;
        }
        if j < b.len() && (b[j] == ':' || b[j] == '=') {
            let value: String = b[j + 1..]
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

/// A word with every secret-looking piece in it dotted.
fn dot_pieces(w: &str) -> String {
    let mut out = String::with_capacity(w.len());
    let mut piece = String::new();
    let flush = |piece: &mut String, out: &mut String| {
        if secret_word(piece) {
            out.push_str("••••");
        } else {
            out.push_str(piece);
        }
        piece.clear();
    };
    for c in w.chars() {
        if is_punct(c) {
            flush(&mut piece, &mut out);
            out.push(c);
        } else {
            piece.push(c);
        }
    }
    flush(&mut piece, &mut out);
    out
}

/// One line of output, safe to show and to tell: a secret assignment left
/// out whole, a secret flag's value, secret-looking pieces and card numbers
/// dotted.
pub fn line(l: &str) -> String {
    if assigns_secret(l) {
        return "(a line that looked like a secret was left out)".into();
    }
    let words: Vec<&str> = l.split(' ').collect();
    let low: Vec<String> = words
        .iter()
        .map(|w| w.rsplit('/').next().unwrap_or(w).to_lowercase())
        .collect();
    // mysql -pS3cret, sshpass -p S3cret
    let p_flag = low
        .iter()
        .any(|w| ["mysql", "mariadb", "mysqldump", "mysqladmin", "sshpass"].contains(&w.as_str()));
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    let mut dot_next = false;
    for (i, w) in words.iter().enumerate() {
        if dot_next && !w.is_empty() {
            out.push("••••".into());
            dot_next = false;
            continue;
        }
        let lw = low[i].as_str();
        if SECRET_FLAGS.contains(&lw) || (p_flag && lw == "-p") {
            out.push(w.to_string());
            dot_next = true;
            continue;
        }
        if let Some((flag, _)) = w.split_once('=')
            && SECRET_FLAGS.contains(&flag.to_lowercase().as_str())
        {
            out.push(format!("{flag}=••••"));
            continue;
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
}
