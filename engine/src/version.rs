//! Comparing versions as projects really write them: `v3.65.1`, `694a`, `700-future-01`, `2.0-rc1`.

use std::cmp::Ordering;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    /// A test build: comes before the version it leads to.
    Pre(String),
    End,
    /// A letter right after the number, such as `694a`: a hotfix, which comes after.
    Hotfix(String),
    Number(u64),
}

const PRE_WORDS: [&str; 12] =
    ["alpha", "beta", "rc", "pre", "preview", "dev", "nightly", "canary", "future", "test", "snapshot", "experimental"];

fn parts(version: &str) -> Vec<Part> {
    let lower = version.trim().to_lowercase();
    // Skips what comes before the number: `v`, `release-`, `app-name-`.
    let start = lower.find(|c: char| c.is_ascii_digit()).unwrap_or(0);
    // Build details after `+` don't make a version newer.
    let core = lower[start..].split('+').next().unwrap_or_default();
    let mut parts = Vec::new();
    let mut rest = core;
    let mut after_number = false;
    while let Some(first) = rest.chars().next() {
        if first.is_ascii_digit() {
            let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
            parts.push(Part::Number(rest[..end].parse().unwrap_or(u64::MAX)));
            rest = &rest[end..];
            after_number = true;
        } else if first.is_alphabetic() {
            let end = rest.find(|c: char| !c.is_alphabetic()).unwrap_or(rest.len());
            let word = &rest[..end];
            let next_is_digit = rest[end..].starts_with(|c: char| c.is_ascii_digit());
            let single_letter = word.chars().count() == 1;
            // `694a` is a hotfix, but `1.0a1` and `1.0b2` are how Python projects write alphas and betas.
            let hotfix = after_number && single_letter && !(next_is_digit && matches!(word, "a" | "b"));
            if hotfix {
                parts.push(Part::Hotfix(word.to_owned()));
            } else if PRE_WORDS.contains(&word) || matches!(word, "a" | "b") {
                parts.push(Part::Pre(word.to_owned()));
            }
            // Other words, such as `windows` or `final`, say nothing about age.
            rest = &rest[end..];
            after_number = false;
        } else {
            rest = &rest[first.len_utf8()..];
            after_number = false;
        }
    }
    // `1.0-rc1` leads to `1`, so zeros only count when another number follows them.
    let mut kept: Vec<Part> = Vec::new();
    for part in parts.into_iter().rev() {
        let more_numbers = matches!(kept.last(), Some(Part::Number(_)));
        if part != Part::Number(0) || more_numbers {
            kept.push(part);
        }
    }
    kept.reverse();
    kept
}

pub fn compare(left: &str, right: &str) -> Ordering {
    let (left, right) = (parts(left), parts(right));
    for index in 0..left.len().max(right.len()) {
        let ordering = left.get(index).unwrap_or(&Part::End).cmp(right.get(index).unwrap_or(&Part::End));
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    Ordering::Equal
}

pub fn is_newer(candidate: &str, installed: &str) -> bool {
    compare(candidate, installed) == Ordering::Greater
}

/// Whether the version itself says it's a test build, for projects that don't mark them on GitHub.
pub fn looks_like_pre_release(version: &str) -> bool {
    parts(version).iter().any(|part| matches!(part, Part::Pre(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_real_versions() {
        let ascending = [
            ["694", "694a"],
            ["694a", "694b"],
            ["694a", "695"],
            ["693a", "694"],
            ["v700-future-01", "v700"],
            ["v700-future-01", "v700-future-02"],
            ["699", "700-future-01"],
            ["v3.64.0", "3.65.1"],
            ["1.9", "1.10"],
            ["2.0-rc1", "2.0"],
            ["2.0.0-beta.2", "2.0.0-beta.10"],
            ["1.0a1", "1.0b1"],
            ["1.0b2", "1.0"],
            ["1.2", "1.2.1"],
            ["1.0.2k", "1.0.2l"],
        ];
        for [older, newer] in ascending {
            assert!(is_newer(newer, older), "{newer} > {older}");
            assert!(!is_newer(older, newer), "{older} < {newer}");
        }
    }

    #[test]
    fn knows_the_same_version_written_differently() {
        for [left, right] in
            [["v1.2.0", "1.2"], ["release-1.2", "1.2.0"], ["1.2+build5", "1.2"], ["V694A", "694a"], ["1.0.0.0", "1.0"]]
        {
            assert_eq!(compare(left, right), Ordering::Equal, "{left} = {right}");
        }
    }

    #[test]
    fn spots_test_builds() {
        assert!(looks_like_pre_release("v700-future-01"));
        assert!(looks_like_pre_release("1.0b2"));
        assert!(!looks_like_pre_release("694a"));
        assert!(!looks_like_pre_release("3.65.1"));
    }
}
