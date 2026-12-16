//! Shared per-rule YAML parsing for CLI commands (validate, list).
//!
//! Mirrors the analyze command's `RuleEngine` loading semantics: each rule
//! entry is parsed independently (equivalent to `RuleParser::new()` non-strict
//! mode used by `RuleEngine::load_rules_from_yaml`), so one malformed rule
//! does not discard its siblings. Unlike the engine loader, parse failures
//! are reported per rule instead of being skipped silently.

use astgrep_rules::{Rule, RuleParser};

/// Outcome of parsing a single rule entry from a `rules:` YAML document.
#[derive(Debug)]
pub struct RuleEntry {
    /// Zero-based index of the rule within the `rules` array.
    pub index: usize,
    /// Parsed rule, or the parser error for this entry.
    pub result: Result<Rule, String>,
}

/// Parse every rule declared in a `rules:` YAML document, one entry at a
/// time. Returns `Err` only for document-level failures (YAML syntax errors,
/// missing `rules` key, or `rules` not being an array).
pub fn parse_rule_entries(content: &str) -> Result<Vec<RuleEntry>, String> {
    let value: serde_yaml::Value =
        serde_yaml::from_str(content).map_err(|e| format!("YAML syntax error: {}", e))?;

    let rules_seq = value
        .get("rules")
        .and_then(|v| v.as_sequence())
        .ok_or_else(|| "Missing 'rules' array in rule file".to_string())?;

    // Strict mode is used on single-rule documents so each entry reports its
    // own parse error; applied per entry this is equivalent to the non-strict
    // whole-document parse used by RuleEngine (which only skips failed rules).
    let parser = RuleParser::strict();
    let mut entries = Vec::with_capacity(rules_seq.len());

    for (index, rule_value) in rules_seq.iter().enumerate() {
        let mut doc = serde_yaml::Mapping::new();
        doc.insert(
            serde_yaml::Value::String("rules".to_string()),
            serde_yaml::Value::Sequence(vec![rule_value.clone()]),
        );
        let single_doc = serde_yaml::to_string(&serde_yaml::Value::Mapping(doc))
            .map_err(|e| format!("Failed to serialize rule {}: {}", index, e))?;

        let result = parser
            .parse_yaml(&single_doc)
            .map_err(|e| e.to_string())
            .and_then(|mut rules| {
                rules
                    .pop()
                    .ok_or_else(|| "Rule entry produced no rule".to_string())
            });

        entries.push(RuleEntry { index, result });
    }

    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_rule_entries_mixed_file() {
        let content = r#"
rules:
  - id: good-rule
    name: Good Rule
    message: A valid rule
    severity: ERROR
    languages: [java]
    patterns:
      - pattern: "foo()"
  - id: bad-rule
    name: Bad Rule
    severity: NOT_A_SEVERITY
    languages: [java]
"#;

        let entries = parse_rule_entries(content).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries[0].result.is_ok());
        assert_eq!(entries[0].result.as_ref().unwrap().id, "good-rule");
        assert!(entries[1].result.is_err());
    }

    #[test]
    fn test_parse_rule_entries_document_errors() {
        assert!(parse_rule_entries("not: [valid").is_err());
        assert!(parse_rule_entries("foo: bar").is_err());
        assert!(parse_rule_entries("rules: not-an-array").is_err());
    }

    #[test]
    fn test_parse_rule_entries_empty_rules() {
        let entries = parse_rule_entries("rules: []").unwrap();
        assert!(entries.is_empty());
    }
}
