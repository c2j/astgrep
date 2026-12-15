//! List command for showing available rules

use crate::OutputFormatCli;
use anyhow::Result;
use astgrep_rules::Rule;
use std::path::PathBuf;
use tracing::{info, warn};

/// Result of scanning a rules path: parsed rules plus per-file load errors.
#[derive(Debug, Default)]
pub struct RuleListing {
    pub rules: Vec<Rule>,
    pub errors: Vec<String>,
}

/// List available rules and their information
pub async fn run(
    rules_dir: Option<PathBuf>,
    language_filter: Option<String>,
    category_filter: Option<String>,
    detailed: bool,
    format: OutputFormatCli,
) -> Result<()> {
    let rules_path = rules_dir.unwrap_or_else(|| PathBuf::from("rules"));

    info!("Scanning rules from: {}", rules_path.display());

    // Load all rules from the directory
    let listing = load_rules_from_directory(&rules_path).await?;

    if listing.rules.is_empty() && listing.errors.is_empty() {
        warn!("No rules found in {}", rules_path.display());
        return Ok(());
    }

    // Apply filters
    let filtered_rules = apply_filters(&listing.rules, &language_filter, &category_filter);

    // Generate output
    let output = match format {
        OutputFormatCli::Table => generate_table_output(&filtered_rules, &listing.errors, detailed),
        OutputFormatCli::Json => generate_json_output(&filtered_rules, &listing.errors, detailed)?,
        OutputFormatCli::Markdown => {
            generate_markdown_output(&filtered_rules, &listing.errors, detailed)
        }
        OutputFormatCli::Text => generate_text_output(&filtered_rules, &listing.errors, detailed),
        _ => generate_table_output(&filtered_rules, &listing.errors, detailed),
    };

    println!("{}", output);
    Ok(())
}

async fn load_rules_from_directory(dir: &PathBuf) -> Result<RuleListing> {
    let mut listing = RuleListing::default();

    if !dir.exists() {
        return Ok(listing);
    }

    if dir.is_file() {
        load_rules_from_file(dir, &mut listing);
    } else {
        load_rules_recursively(dir, &mut listing)?;
    }

    Ok(listing)
}

fn load_rules_from_file(path: &PathBuf, listing: &mut RuleListing) {
    let validator = astgrep_rules::RuleValidator::new();
    match std::fs::read_to_string(path) {
        Ok(content) => match crate::commands::rule_parse::parse_rule_entries(&content) {
            Ok(entries) => {
                for entry in entries {
                    match entry.result {
                        Ok(rule) => match validator.validate_rule(&rule) {
                            Ok(()) => listing.rules.push(rule),
                            Err(e) => listing.errors.push(format!(
                                "{}: rule '{}' failed validation: {}",
                                path.display(),
                                rule.id,
                                e
                            )),
                        },
                        Err(e) => listing.errors.push(format!(
                            "{}: rule #{} failed to parse: {}",
                            path.display(),
                            entry.index,
                            e
                        )),
                    }
                }
            }
            Err(e) => listing.errors.push(format!("{}: {}", path.display(), e)),
        },
        Err(e) => listing
            .errors
            .push(format!("{}: failed to read file: {}", path.display(), e)),
    }
}

fn load_rules_recursively(dir: &PathBuf, listing: &mut RuleListing) -> Result<()> {
    use std::fs;

    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();

        if path.is_dir() {
            load_rules_recursively(&path, listing)?;
        } else if is_rule_file(&path) {
            load_rules_from_file(&path, listing);
        }
    }

    Ok(())
}

fn is_rule_file(path: &PathBuf) -> bool {
    if let Some(extension) = path.extension() {
        let ext = extension.to_string_lossy().to_lowercase();
        ext == "yaml" || ext == "yml"
    } else {
        false
    }
}

fn apply_filters<'a>(
    rules: &'a [Rule],
    language_filter: &Option<String>,
    category_filter: &Option<String>,
) -> Vec<&'a Rule> {
    rules
        .iter()
        .filter(|rule| {
            if let Some(ref lang) = language_filter {
                let lang_lower = lang.to_lowercase();
                let matches_name = rule.name.to_lowercase().contains(&lang_lower);
                let matches_lang = rule.languages.iter().any(|l| l.as_str() == lang_lower);
                if !matches_name && !matches_lang {
                    return false;
                }
            }

            if let Some(ref category) = category_filter {
                if !rule
                    .description
                    .to_lowercase()
                    .contains(&category.to_lowercase())
                {
                    return false;
                }
            }

            true
        })
        .collect()
}

fn format_languages(rule: &Rule) -> String {
    rule.languages
        .iter()
        .map(|l| l.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn generate_table_output(rules: &[&Rule], errors: &[String], detailed: bool) -> String {
    let mut output = String::new();

    output.push_str(&format!("Found {} rule(s):\n\n", rules.len()));

    if detailed {
        output.push_str("┌─────────────────────┬─────────────────────┬──────────────┬─────────────────────┬─────────────────────────────────────────────────────────────┐\n");
        output.push_str("│ ID                  │ Name                │ Severity     │ Languages           │ Description                                                     │\n");
        output.push_str("├─────────────────────┼─────────────────────┼──────────────┼─────────────────────┼─────────────────────────────────────────────────────────────┤\n");

        for rule in rules {
            output.push_str(&format!(
                "│ {:<19} │ {:<19} │ {:<12} │ {:<19} │ {:<63} │\n",
                truncate_text(&rule.id, 19),
                truncate_text(&rule.name, 19),
                truncate_text(rule.severity.as_str(), 12),
                truncate_text(&format_languages(rule), 19),
                truncate_text(&rule.description, 63)
            ));
        }

        output.push_str("└─────────────────────┴─────────────────────┴──────────────┴─────────────────────┴─────────────────────────────────────────────────────────────┘\n");
    } else {
        for (i, rule) in rules.iter().enumerate() {
            output.push_str(&format!("{}. {} ({})\n", i + 1, rule.name, rule.id));
            output.push_str(&format!(
                "   Severity: {} | Languages: {}\n",
                rule.severity.as_str(),
                format_languages(rule)
            ));
            output.push_str(&format!("   Description: {}\n\n", rule.description));
        }
    }

    append_errors(&mut output, errors);
    output
}

fn generate_json_output(rules: &[&Rule], errors: &[String], _detailed: bool) -> Result<String> {
    use serde_json::json;

    let rules_json: Vec<serde_json::Value> = rules
        .iter()
        .map(|rule| {
            json!({
                "id": rule.id,
                "name": rule.name,
                "description": rule.description,
                "severity": rule.severity.as_str(),
                "languages": rule.languages.iter().map(|l| l.as_str()).collect::<Vec<_>>(),
            })
        })
        .collect();

    let output = json!({
        "total_rules": rules.len(),
        "rules": rules_json,
        "errors": errors,
    });

    Ok(serde_json::to_string_pretty(&output)?)
}

fn generate_markdown_output(rules: &[&Rule], errors: &[String], detailed: bool) -> String {
    let mut output = String::new();

    output.push_str(&format!("# Available Rules ({} total)\n\n", rules.len()));

    for rule in rules {
        output.push_str(&format!("## {}\n\n", rule.name));
        output.push_str(&format!("- **ID:** `{}`\n", rule.id));
        output.push_str(&format!("- **Severity:** {}\n", rule.severity.as_str()));
        output.push_str(&format!("- **Languages:** {}\n", format_languages(rule)));
        output.push_str(&format!("- **Description:** {}\n", rule.description));

        if detailed {
            output.push_str("- **Type:** Static Analysis Rule\n");
            output.push_str("- **Status:** Active\n");
        }

        output.push('\n');
    }

    if !errors.is_empty() {
        output.push_str("## Errors\n\n");
        for error in errors {
            output.push_str(&format!("- ❌ {}\n", error));
        }
        output.push('\n');
    }

    output
}

fn generate_text_output(rules: &[&Rule], errors: &[String], detailed: bool) -> String {
    let mut output = String::new();

    output.push_str(&format!("Found {} rule(s):\n\n", rules.len()));

    for (i, rule) in rules.iter().enumerate() {
        output.push_str(&format!("{}. {} ({})\n", i + 1, rule.name, rule.id));
        output.push_str(&format!(
            "   Severity: {} | Languages: {}\n",
            rule.severity.as_str(),
            format_languages(rule)
        ));
        output.push_str(&format!("   Description: {}\n", rule.description));

        if detailed {
            output.push_str(&"   Type: Rule\n".to_string());
            output.push_str(&"   Status: Active\n".to_string());
        }

        output.push('\n');
    }

    append_errors(&mut output, errors);
    output
}

fn append_errors(output: &mut String, errors: &[String]) {
    if errors.is_empty() {
        return;
    }

    output.push_str(&format!("Errors ({}):\n", errors.len()));
    for error in errors {
        output.push_str(&format!("  - {}\n", error));
    }
}

fn truncate_text(text: &str, max_len: usize) -> String {
    if text.len() <= max_len {
        text.to_string()
    } else {
        format!("{}...", &text[..max_len.saturating_sub(3)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use astgrep_core::{Confidence, Language, Severity};

    const REAL_RULE_YAML: &str = r#"
rules:
  - id: real-rule-id-001
    name: Real Rule Name
    message: Detects something real
    severity: ERROR
    confidence: HIGH
    languages: [java, python]
    patterns:
      - pattern: "dangerous()"
"#;

    fn create_test_rule() -> Rule {
        Rule::new(
            "test-rule-001".to_string(),
            "Test Rule".to_string(),
            "A test rule for unit testing".to_string(),
            Severity::Warning,
            Confidence::High,
            vec![Language::Java, Language::Python],
        )
    }

    #[test]
    fn test_apply_filters_no_filter() {
        let rules = vec![create_test_rule()];
        let filtered = apply_filters(&rules, &None, &None);
        assert_eq!(filtered.len(), 1);
    }

    #[test]
    fn test_apply_filters_language() {
        let rules = vec![create_test_rule()];
        let filtered = apply_filters(&rules, &Some("java".to_string()), &None);
        assert_eq!(filtered.len(), 1);

        let filtered = apply_filters(&rules, &Some("javascript".to_string()), &None);
        assert_eq!(filtered.len(), 0);
    }

    #[test]
    fn test_apply_filters_category() {
        let rules = vec![create_test_rule()];
        let filtered = apply_filters(&rules, &None, &Some("test".to_string()));
        assert_eq!(filtered.len(), 1);

        let filtered = apply_filters(&rules, &None, &Some("security".to_string()));
        assert_eq!(filtered.len(), 0);
    }

    #[test]
    fn test_truncate_text() {
        assert_eq!(truncate_text("short", 10), "short");
        assert_eq!(truncate_text("this is a very long text", 10), "this is...");
    }

    #[tokio::test]
    async fn test_load_rules_from_directory_parses_real_rule_ids() {
        let temp_dir = tempfile::tempdir().unwrap();
        std::fs::write(temp_dir.path().join("real.yml"), REAL_RULE_YAML).unwrap();

        let listing = load_rules_from_directory(&temp_dir.path().to_path_buf())
            .await
            .unwrap();

        assert!(listing.errors.is_empty());
        assert_eq!(listing.rules.len(), 1);
        assert_eq!(listing.rules[0].id, "real-rule-id-001");
        assert_eq!(listing.rules[0].name, "Real Rule Name");
        assert_eq!(listing.rules[0].severity, Severity::Error);
        assert_eq!(
            listing.rules[0].languages,
            vec![Language::Java, Language::Python]
        );
    }

    #[tokio::test]
    async fn test_load_rules_from_single_file() {
        let temp_dir = tempfile::tempdir().unwrap();
        let rule_file = temp_dir.path().join("single.yml");
        std::fs::write(&rule_file, REAL_RULE_YAML).unwrap();

        let listing = load_rules_from_directory(&rule_file).await.unwrap();

        assert!(listing.errors.is_empty());
        assert_eq!(listing.rules.len(), 1);
        assert_eq!(listing.rules[0].id, "real-rule-id-001");
    }

    #[tokio::test]
    async fn test_load_rules_reports_unparseable_files() {
        let temp_dir = tempfile::tempdir().unwrap();
        std::fs::write(temp_dir.path().join("good.yml"), REAL_RULE_YAML).unwrap();
        std::fs::write(
            temp_dir.path().join("bad.yml"),
            "rules:\n  - id: broken\n    severity: NOT_A_SEVERITY\n    languages: [java]\n",
        )
        .unwrap();

        let listing = load_rules_from_directory(&temp_dir.path().to_path_buf())
            .await
            .unwrap();

        assert_eq!(listing.rules.len(), 1);
        assert_eq!(listing.rules[0].id, "real-rule-id-001");
        assert_eq!(listing.errors.len(), 1);
        assert!(listing.errors[0].contains("bad.yml"));
    }

    #[tokio::test]
    async fn test_load_rules_mixed_file_keeps_valid_rules() {
        let temp_dir = tempfile::tempdir().unwrap();
        let rule_file = temp_dir.path().join("mixed.yml");
        std::fs::write(
            &rule_file,
            r#"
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
"#,
        )
        .unwrap();

        let listing = load_rules_from_directory(&rule_file).await.unwrap();

        assert_eq!(listing.rules.len(), 1);
        assert_eq!(listing.rules[0].id, "good-rule");
        assert_eq!(listing.errors.len(), 1);
        assert!(listing.errors[0].contains("mixed.yml"));
    }

    #[tokio::test]
    async fn test_load_rules_excludes_validation_failures() {
        let temp_dir = tempfile::tempdir().unwrap();
        let rule_file = temp_dir.path().join("invalid-id.yml");
        std::fs::write(
            &rule_file,
            r#"
rules:
  - id: good-rule
    name: Good Rule
    message: A valid rule
    severity: ERROR
    languages: [java]
    patterns:
      - pattern: "foo()"
  - id: "bad id!"
    name: Bad Id Rule
    message: Parses but fails validation
    severity: ERROR
    languages: [java]
    patterns:
      - pattern: "baz()"
"#,
        )
        .unwrap();

        let listing = load_rules_from_directory(&rule_file).await.unwrap();

        assert_eq!(listing.rules.len(), 1);
        assert_eq!(listing.rules[0].id, "good-rule");
        assert_eq!(listing.errors.len(), 1);
        assert!(listing.errors[0].contains("bad id!"));
    }
}
