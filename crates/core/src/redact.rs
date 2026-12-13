//! What a command printed, made safe to show on the island and to tell a
//! model (`daemon/jobs.rs`): secrets are dotted out, and a line that says
//! it holds one is left out whole.
//!
//! Command output is not the user's words: version strings
//! (`7.3.8-arch1-1`), UUIDs, hashes, timestamps and unit names must pass,
//! so the user-text check (`memory::looks_secret`) is too eager here. This
//! one looks for what secrets look like:
//!
//! - a token by its maker's prefix (`ghp_`, `github_pat_`, `glpat-`,
//!   `sk-…`, `xoxb-`, `AKIA…`, `AIza…`, `ya29.`, a JWT `eyJ….….…`, a PEM
//!   `-----BEGIN … PRIVATE KEY-----`);
//! - a long random-looking word: 20 characters or more, mixed upper and
//!   lower case and digits, mostly letters and digits (paths and links
//!   excepted);
//! - a card number (13 to 19 digits that pass the Luhn check, spaces or
//!   dashes between groups allowed);
//! - an assignment of a secret (`password: …`, `token=…`, `api_key …:`):
//!   the whole line goes.

/// Words that, followed by `:` or `=` and a value, say a secret follows.
const SECRET_KEYS: &[&str] = &[
    "password",
    "passwd",
    "passphrase",
    "token",
    "secret",
    "api_key",
    "apikey",
    "api-key",
    "access_key",
    "private_key",
    "client_secret",
    "auth",
    "authorization",
    "bearer",
    "cookie",
    "session",
    "pin",
    "otp",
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

/// One word that looks like a secret.
pub fn secret_word(w: &str) -> bool {
    let t = w.trim_matches(|c: char| "\"'`,;()[]{}<>".contains(c));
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
    if t.starts_with(['/', '~', '.']) || t.contains("://") || t.contains('@') {
        return false;
    }
    // a value after `=` (`KEY=…`) is judged by itself
    let t = t.rsplit_once('=').map(|(_, v)| v).unwrap_or(t);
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

/// A line that assigns a secret: `password: x`, `token = x`, `API_KEY=x`.
fn assigns_secret(line: &str) -> bool {
    let low = line.to_lowercase();
    SECRET_KEYS.iter().any(|k| {
        low.match_indices(k).any(|(at, _)| {
            let before = low[..at].chars().next_back();
            let whole = before.is_none_or(|c| !c.is_ascii_alphanumeric());
            let rest = low[at + k.len()..].trim_start_matches(['_', '-', ' ', '"', '\'']);
            let rest = rest.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
            whole && (rest.starts_with(':') || rest.starts_with('=')) && rest[1..].trim().len() >= 4
        })
    })
}

/// One line of output, safe to show and to tell: a secret assignment left
/// out whole, secret-looking words and card numbers dotted.
pub fn line(l: &str) -> String {
    if assigns_secret(l) {
        return "(a line that looked like a secret was left out)".into();
    }
    let words: Vec<String> = l
        .split(' ')
        .map(|w| {
            if secret_word(w) {
                "••••".to_string()
            } else {
                w.to_string()
            }
        })
        .collect();
    cards(&words.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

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
            "ewe-companion.service - Shaun, the ewe companion",
            "https://github.com/prj786/ewe-companion/releases/tag/v0.4.0-beta",
            "/home/you/.local/share/ewe/VERSION",
            "pin-entry 1.3.0",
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
        assert_eq!(
            line("Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abcdefghij"),
            "(a line that looked like a secret was left out)"
        );
        for l in [
            "API token: ghp_x8K2aZ9qL4mN7pR1sT3uV5wY",
            "password=hunter2",
            "DB_PASSWORD = correct-horse",
            "client_secret: 8f8a7c6b5d4e",
        ] {
            assert_eq!(
                line(l),
                "(a line that looked like a secret was left out)",
                "{l}"
            );
        }
        assert_eq!(
            line("card 4111 1111 1111 1111 on file"),
            "card •••• on file"
        );
        assert_eq!(
            line("AWS key AKIAIOSFODNN7EXAMPLE and wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY"),
            "AWS key •••• and ••••"
        );
    }
}
