//! Decides whether a copy looks like a secret, and says why.
//! Password managers mark their copies with special clipboard formats; everything else is matched on its text.

use std::sync::OnceLock;

use regex::Regex;

struct Pattern {
    why: &'static str,
    re: Regex,
}

fn patterns() -> &'static [Pattern] {
    static P: OnceLock<Vec<Pattern>> = OnceLock::new();
    P.get_or_init(|| {
        [
            ("a private key", r"-----BEGIN [A-Z ]*PRIVATE KEY-----"),
            ("an AWS access key", r"\b(AKIA|ASIA)[0-9A-Z]{16}\b"),
            (
                "a GitHub token",
                r"\b(gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{40,})\b",
            ),
            ("an Anthropic API key", r"\bsk-ant-[A-Za-z0-9_\-]{20,}"),
            (
                "an OpenAI style API key",
                r"\bsk-(proj-)?[A-Za-z0-9_\-]{20,}",
            ),
            ("a Slack token", r"\bxox[abprs]-[A-Za-z0-9\-]{10,}"),
            ("a Stripe key", r"\b[sr]k_(live|test)_[A-Za-z0-9]{16,}"),
            ("a Google API key", r"\bAIza[0-9A-Za-z_\-]{35}\b"),
            (
                "a JSON web token",
                r"\beyJ[A-Za-z0-9_\-]{8,}\.eyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}",
            ),
            (
                "a connection string with a password",
                r"(?i)\b[a-z][a-z0-9+]*://[^\s:/@]+:[^\s@/]+@",
            ),
            (
                "a password field",
                r#"(?i)\b(password|passwd|pwd|secret|api[_-]?key|token)\s*[:=]\s*["']?[^\s"']{6,}"#,
            ),
        ]
        .into_iter()
        .map(|(why, re)| Pattern {
            why,
            re: Regex::new(re).expect("valid pattern"),
        })
        .collect()
    })
}

/// Why this text looks like a secret, or None.
pub fn check_text(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Some(p) = patterns().iter().find(|p| p.re.is_match(text)) {
        return Some(format!("looks like {}", p.why));
    }
    if card_number(text) {
        return Some("looks like a card number".into());
    }
    if password_like(text) {
        return Some("looks like a password".into());
    }
    None
}

/// 13 to 19 digits (spaces and dashes allowed) that pass the Luhn check.
fn card_number(text: &str) -> bool {
    if text.len() > 30
        || !text
            .chars()
            .all(|c| c.is_ascii_digit() || c == ' ' || c == '-')
    {
        return false;
    }
    let digits: Vec<u32> = text.chars().filter_map(|c| c.to_digit(10)).collect();
    if !(13..=19).contains(&digits.len()) {
        return false;
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &d)| {
            if i % 2 == 1 {
                if d * 2 > 9 {
                    d * 2 - 9
                } else {
                    d * 2
                }
            } else {
                d
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

/// One word of 10 to 128 characters mixing at least three of lower, upper, digits and symbols, with no
/// obvious structure (paths, addresses, identifiers). That is what a generated password or a raw key looks like.
fn password_like(text: &str) -> bool {
    let n = text.chars().count();
    if !(10..=128).contains(&n) || text.chars().any(char::is_whitespace) {
        return false;
    }
    if text.contains("://")
        || text.contains('\\')
        || text.contains('/')
        || text.starts_with('#')
        || text.contains("..")
    {
        return false;
    }
    // GUIDs, hex hashes and plain identifiers are everyday copies
    if text.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return false;
    }
    let lower = text.chars().any(|c| c.is_lowercase());
    let upper = text.chars().any(|c| c.is_uppercase());
    let digit = text.chars().any(|c| c.is_ascii_digit());
    let symbol = text
        .chars()
        .any(|c| !c.is_alphanumeric() && !"_.-:".contains(c));
    let classes = [lower, upper, digit, symbol].iter().filter(|b| **b).count();
    if classes < 3 {
        return false;
    }
    // camelCase or snake_case words with a digit are code, not passwords: ask for a symbol or a high mix
    symbol
        || (digit
            && upper
            && lower
            && n >= 16
            && !text.contains('_')
            && changes_of_class(text) * 3 >= n)
}

/// How often consecutive characters switch between letter case and digit: high for random strings.
fn changes_of_class(text: &str) -> usize {
    let class = |c: char| {
        if c.is_ascii_digit() {
            0
        } else if c.is_uppercase() {
            1
        } else {
            2
        }
    };
    text.chars()
        .zip(text.chars().skip(1))
        .filter(|(a, b)| class(*a) != class(*b))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_caught() {
        for s in [
            "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
            "AKIAIOSFODNN7EXAMPLE",
            "sk-ant-api03-abcdefghijklmnopqrstuvwxyz",
            "-----BEGIN OPENSSH PRIVATE KEY-----\nabc",
            "postgres://user:hunter22@db.local/app",
            "password = correcthorse",
            "4111 1111 1111 1111",
            "Tr0ub4dor&3xyz",
            "kH8#pQ2!vL9z",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghijklmnop",
        ] {
            assert!(check_text(s).is_some(), "should be sensitive: {s}");
        }
    }

    #[test]
    fn everyday_copies_are_not() {
        for s in [
            "hello world",
            "H:\\Software\\ClipboardJunkie",
            "https://github.com/AaronTrotter/WindowFinder",
            "3f2504e0-4f89-11d3-9a0c-0305e82c3301",
            "d41d8cd98f00b204e9800998ecf8427e",
            "getClipboardData2",
            "UMyComponent::Method",
            "fn main() { println!(\"hi\"); }",
            "1234567890123",
            "my_variable_name_v2",
            "README.md",
        ] {
            assert!(
                check_text(s).is_none(),
                "should not be sensitive: {s} ({:?})",
                check_text(s)
            );
        }
    }
}
