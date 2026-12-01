pub(crate) fn predicate_problem(predicate: &str) -> Option<String> {
    let trimmed = predicate.trim();
    if trimmed.is_empty() {
        return Some("empty version predicate".to_owned());
    }
    trimmed.split_whitespace().find_map(term_problem)
}

fn term_problem(term: &str) -> Option<String> {
    if term == "*" {
        return None;
    }
    let version = ["^", "~", ">=", "<=", ">", "<", "="]
        .iter()
        .find_map(|operator| term.strip_prefix(operator))
        .unwrap_or(term);
    if version.is_empty() {
        return Some(format!("operator without version in {term:?}"));
    }
    let valid = version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '*'));
    if valid { None } else { Some(format!("invalid characters in version predicate {term:?}")) }
}

#[cfg(test)]
mod tests {
    use super::predicate_problem;

    #[test]
    fn accepts_spec_examples() {
        for predicate in ["*", ">=0.16.0", "~1.21.1", "^1.2.3", "1.21.x", ">=1.20 <1.21", "1.21.11", "0.141.6+1.21.11"] {
            assert_eq!(predicate_problem(predicate), None, "{predicate}");
        }
    }

    #[test]
    fn rejects_malformed_predicates() {
        for predicate in ["", ">=", "1.21 || 1.22", "~ 1.0", "1.0;rm"] {
            assert!(predicate_problem(predicate).is_some(), "{predicate}");
        }
    }
}
