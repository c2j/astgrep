//! CLI-level regression tests for issue #50:
//! validate/list must report real rule counts consistent with
//! `analyze --metrics` rules_executed, `--version` must report the
//! workspace version, and validate must exit non-zero on invalid input.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn astgrep_cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_astgrep-cli"))
}

fn run_cli(args: &[&str]) -> Output {
    astgrep_cli()
        .args(args)
        .output()
        .expect("failed to run astgrep-cli")
}

fn write_file(path: &Path, content: &str) {
    std::fs::write(path, content).unwrap();
}

/// Extract the first JSON value from stdout. The astgrep-cli binary logs
/// INFO messages to stdout, so the JSON payload is embedded in log output.
fn parse_json_output(output: &Output) -> serde_json::Value {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let start = stdout
        .find("\n{")
        .map(|i| i + 1)
        .or_else(|| stdout.starts_with('{').then_some(0))
        .expect("no JSON object found in stdout");
    serde_json::Deserializer::from_str(&stdout[start..])
        .into_iter::<serde_json::Value>()
        .next()
        .expect("no JSON value parsed")
        .expect("stdout JSON is invalid")
}

fn json_body(output: &Output) -> serde_json::Value {
    assert!(
        output.status.success(),
        "command failed: {:?}\nstdout: {}\nstderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    parse_json_output(output)
}

const TWO_VALID_RULES: &str = r#"
rules:
  - id: cli-test-rule-one
    name: CLI Test Rule One
    message: First CLI test rule
    severity: ERROR
    languages: [java]
    patterns:
      - pattern: "foo()"
  - id: cli-test-rule-two
    name: CLI Test Rule Two
    message: Second CLI test rule
    severity: WARNING
    languages: [java]
    patterns:
      - pattern: "bar()"
"#;

const MIXED_RULES: &str = r#"
rules:
  - id: cli-test-good-rule
    name: CLI Test Good Rule
    message: A valid rule
    severity: ERROR
    languages: [java]
    patterns:
      - pattern: "foo()"
  - id: cli-test-bad-rule
    name: CLI Test Bad Rule
    severity: NOT_A_SEVERITY
    languages: [java]
"#;

// Second rule parses fine but fails RuleValidator (id contains illegal chars).
const VALIDATION_INVALID_RULES: &str = r#"
rules:
  - id: cli-test-good-rule-v2
    name: CLI Test Good Rule V2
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
"#;

fn setup_case(dir: &Path, rules_yaml: &str) -> (PathBuf, PathBuf) {
    let rules_dir = dir.join("rules");
    std::fs::create_dir_all(&rules_dir).unwrap();
    let rules_file = rules_dir.join("rules.yml");
    write_file(&rules_file, rules_yaml);

    let target = dir.join("Target.java");
    write_file(&target, "class Target { void m() { foo(); } }\n");

    (rules_dir, target)
}

#[test]
fn test_counts_consistent_across_analyze_list_validate() {
    let temp_dir = tempfile::tempdir().unwrap();
    let (rules_dir, target) = setup_case(temp_dir.path(), TWO_VALID_RULES);

    let rules_dir_s = rules_dir.to_string_lossy().to_string();
    let target_s = target.to_string_lossy().to_string();

    // analyze --metrics reports rules_executed
    let analyze_out = run_cli(&[
        "analyze",
        &target_s,
        "--rules",
        &rules_dir_s,
        "--metrics",
        "-f",
        "json",
    ]);
    let analyze_json = json_body(&analyze_out);
    let rules_executed = analyze_json["summary"]["rules_executed"]
        .as_u64()
        .expect("rules_executed missing") as usize;

    // list reports total_rules
    let list_out = run_cli(&["list", "--rules", &rules_dir_s, "-f", "json"]);
    let list_json = json_body(&list_out);
    let list_total = list_json["total_rules"].as_u64().unwrap() as usize;

    // validate reports summary.total_rules / valid_rules
    let validate_out = run_cli(&["validate", &rules_dir_s, "-f", "json"]);
    let validate_json = json_body(&validate_out);
    let validate_total = validate_json["summary"]["total_rules"].as_u64().unwrap() as usize;
    let validate_valid = validate_json["summary"]["valid_rules"].as_u64().unwrap() as usize;

    assert_eq!(rules_executed, 2, "analyze rules_executed");
    assert_eq!(list_total, rules_executed);
    assert_eq!(validate_total, rules_executed);
    assert_eq!(validate_valid, rules_executed);
    assert_eq!(validate_json["summary"]["success"], true);
}

#[test]
fn test_mixed_file_counts_match_analyze_loaded_rules() {
    let temp_dir = tempfile::tempdir().unwrap();
    let (rules_dir, target) = setup_case(temp_dir.path(), MIXED_RULES);

    let rules_dir_s = rules_dir.to_string_lossy().to_string();
    let target_s = target.to_string_lossy().to_string();

    let analyze_out = run_cli(&[
        "analyze",
        &target_s,
        "--rules",
        &rules_dir_s,
        "--metrics",
        "-f",
        "json",
    ]);
    let analyze_json = json_body(&analyze_out);
    let rules_executed = analyze_json["summary"]["rules_executed"]
        .as_u64()
        .expect("rules_executed missing") as usize;

    let list_out = run_cli(&["list", "--rules", &rules_dir_s, "-f", "json"]);
    let list_json = json_body(&list_out);
    let list_total = list_json["total_rules"].as_u64().unwrap() as usize;
    let list_errors = list_json["errors"].as_array().unwrap().len();

    let validate_out = run_cli(&["validate", &rules_dir_s, "-f", "json"]);
    assert!(
        !validate_out.status.success(),
        "validate should exit non-zero for a mixed file"
    );
    let validate_json = parse_json_output(&validate_out);
    let validate_total = validate_json["summary"]["total_rules"].as_u64().unwrap() as usize;
    let validate_valid = validate_json["summary"]["valid_rules"].as_u64().unwrap() as usize;
    let validate_invalid = validate_json["summary"]["invalid_rules"].as_u64().unwrap() as usize;

    // analyze loads only the parseable rule; list/validate agree on it
    assert_eq!(rules_executed, 1);
    assert_eq!(list_total, rules_executed);
    assert_eq!(list_errors, 1);
    assert_eq!(validate_total, 2);
    assert_eq!(validate_valid, rules_executed);
    assert_eq!(validate_invalid, 1);
}

/// Regression for review: a rule that parses but fails validation must be
/// skipped by analyze (rules_executed counts only runnable rules), excluded
/// from list output, and counted as invalid by validate.
#[test]
fn test_validation_invalid_rule_consistent_across_commands() {
    let temp_dir = tempfile::tempdir().unwrap();
    let (rules_dir, target) = setup_case(temp_dir.path(), VALIDATION_INVALID_RULES);

    let rules_dir_s = rules_dir.to_string_lossy().to_string();
    let target_s = target.to_string_lossy().to_string();

    let analyze_out = run_cli(&[
        "analyze",
        &target_s,
        "--rules",
        &rules_dir_s,
        "--metrics",
        "-f",
        "json",
    ]);
    let analyze_json = json_body(&analyze_out);
    let rules_executed = analyze_json["summary"]["rules_executed"]
        .as_u64()
        .expect("rules_executed missing") as usize;

    let list_out = run_cli(&["list", "--rules", &rules_dir_s, "-f", "json"]);
    let list_json = json_body(&list_out);
    let list_total = list_json["total_rules"].as_u64().unwrap() as usize;
    let list_errors = list_json["errors"].as_array().unwrap().len();

    let validate_out = run_cli(&["validate", &rules_dir_s, "-f", "json"]);
    assert!(
        !validate_out.status.success(),
        "validate should exit non-zero when a rule fails validation"
    );
    let validate_json = parse_json_output(&validate_out);
    let summary = &validate_json["summary"];
    let validate_total = summary["total_rules"].as_u64().unwrap() as usize;
    let validate_valid = summary["valid_rules"].as_u64().unwrap() as usize;
    let validate_invalid = summary["invalid_rules"].as_u64().unwrap() as usize;

    assert_eq!(rules_executed, 1, "analyze should run only the valid rule");
    assert_eq!(list_total, rules_executed);
    assert_eq!(list_errors, 1, "list should report the invalid rule");
    assert_eq!(validate_total, 2);
    assert_eq!(validate_valid, rules_executed);
    assert_eq!(validate_invalid, 1);
    // Invariant: total == valid + invalid
    assert_eq!(validate_valid + validate_invalid, validate_total);
}

#[test]
fn test_version_reports_workspace_version() {
    let output = run_cli(&["--version"]);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("0.4.14"),
        "--version should report workspace version 0.4.14, got: {}",
        stdout
    );
}

#[test]
fn test_validate_missing_file_exits_nonzero() {
    let output = run_cli(&["validate", "/nonexistent/missing-rules.yml"]);
    assert!(
        !output.status.success(),
        "validate on a missing file must exit non-zero"
    );
}

#[test]
fn test_validate_invalid_yaml_exits_nonzero() {
    let temp_dir = tempfile::tempdir().unwrap();
    let bad_file = temp_dir.path().join("broken.yml");
    write_file(&bad_file, "rules:\n  - id: broken\n    name: \"unclosed\n");

    let output = run_cli(&["validate", bad_file.to_str().unwrap()]);
    assert!(
        !output.status.success(),
        "validate on invalid YAML must exit non-zero"
    );
}
