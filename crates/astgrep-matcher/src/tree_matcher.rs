//! Tree-to-tree structural pattern matching engine.
//!
//! Matches a `PatternTree` (produced by `PatternTreeParser`) against target
//! AST nodes using recursive structural comparison.  This replaces the
//! text-token matching approach with proper AST-level matching inspired by
//! semgrep's `Pattern_vs_code.ml`.
//!
//! ## Phases
//!
//! - **Phase B**: Deep ellipsis chain matching — flatten nested
//!   member_expression / call_expression into flat lists for ellipsis matching
//!   in method chains.
//! - **Phase C**: Associative binary chain matching — flatten and / or / +
//!   chains so ellipsis and metavars match across nesting levels.
//! - **Phase D**: Equivalence matching — var / let / const keyword
//!   equivalence, unordered object child matching, basic constant propagation.

use astgrep_core::{AstNode, Language, MatchBinding, SemgrepMatchResult};
use astgrep_parser::pattern_tree::{PatternTree, PatternTreeParser};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

// ---------------------------------------------------------------------------
// Chain-flattening constants (Phase B)
// ---------------------------------------------------------------------------

/// Node kinds that form chains (member access / call / subscript).
const CHAIN_NODE_KINDS: &[&str] = &[
    "member_expression",
    "call_expression",
    "subscript_expression",
    "field_access",
    "method_invocation",
    "method_reference",
    "attribute",
    "scoped_identifier",
    "selector_expression",
];

/// Node kinds to skip when flattening chains.
const CHAIN_SKIP_KINDS: &[&str] = &[
    "arguments",
    "argument_list",
    "parenthesized_expression",
    "parenthesis",
    "type_arguments",
    "type_argument_list",
];

/// Node kinds that represent dot-separated qualified names (e.g. `a.b.C`).
/// Used by import resolution to detect when a pattern has a fully-qualified
/// name and the target uses a short name imported from elsewhere.

// ---------------------------------------------------------------------------
// Binary-chain constants (Phase C)
// ---------------------------------------------------------------------------

/// Tree-sitter kinds that represent binary / logical expressions.
fn is_binary_expression_kind(kind: &str) -> bool {
    matches!(
        kind,
        "binary_expression"
            | "binary_operator"
            | "boolean_operator"
            | "boolean_operation"
            | "logical_expression"
    )
}

// ---------------------------------------------------------------------------
// Qualified-name constants (Import resolution)
// ---------------------------------------------------------------------------

/// Node kinds that represent qualified/dotted names across languages.
/// Used for import resolution — matching short names (e.g. `Cipher`) to
/// fully-qualified names (e.g. `javax.crypto.Cipher`).
const QUALIFIED_NAME_KINDS: &[&str] = &[
    "scoped_identifier",
    "scoped_type_identifier",
    "attribute",
    "member_expression",
    "nested_identifier",
    "dotted_name",
    "field_access",
];

/// Operators that are associative (can be re-grouped arbitrarily).
fn is_associative_operator(op: &str) -> bool {
    matches!(
        op.trim(),
        "and" | "&&" | "or" | "||" | "+" | "*" | "&" | "|"
    )
}

fn is_commutative_operator(op: &str) -> bool {
    matches!(op.trim(), "+" | "*" | "&" | "|")
}

// ---------------------------------------------------------------------------
// Chain helpers (Phase B)
// ---------------------------------------------------------------------------

fn is_chain_kind(kind: &str) -> bool {
    CHAIN_NODE_KINDS.contains(&kind)
}

fn should_skip_in_chain(kind: &str, node: &dyn AstNode) -> bool {
    if CHAIN_SKIP_KINDS.contains(&kind) {
        return true;
    }
    if let Some(t) = node.text() {
        let t = t.trim();
        if t.is_empty()
            || t == "."
            || t == "("
            || t == ")"
            || t == "{"
            || t == "}"
            || t == "["
            || t == "]"
            || t == ";"
            || t == ","
            || t == ":"
            || t == "()"
        {
            return true;
        }
    } else {
        return true;
    }
    if kind == "comment" || kind == "line_comment" || kind == "block_comment" {
        return true;
    }
    false
}

fn pattern_contains_ellipsis(tree: &PatternTree) -> bool {
    match tree {
        PatternTree::Ellipsis | PatternTree::EllipsisMetavar { .. } => true,
        PatternTree::Node { children, .. } => children.iter().any(pattern_contains_ellipsis),
        PatternTree::DeepExpr(inner) => pattern_contains_ellipsis(inner),
        PatternTree::Metavar { .. } | PatternTree::TypedMetavar { .. } => false,
    }
}

fn is_pattern_chain_node(tree: &PatternTree) -> bool {
    match tree {
        PatternTree::Node { kind, .. } => is_chain_kind(kind),
        _ => false,
    }
}

/// Flatten a target AST node chain into a flat list of elements.
///
/// For `o.foo().m().bar()` returns `[identifier("o"), prop("foo"), prop("m"), prop("bar")]`.
fn flatten_node_chain(node: &dyn AstNode) -> Vec<&dyn AstNode> {
    let kind = node.get_attribute("ts_kind").unwrap_or(node.node_type());
    if is_chain_kind(kind) {
        let mut result = Vec::new();
        for i in 0..node.child_count() {
            if let Some(child) = node.child(i) {
                let child_kind = child.get_attribute("ts_kind").unwrap_or(child.node_type());
                if should_skip_in_chain(child_kind, child) {
                    continue;
                }
                if is_chain_kind(child_kind) {
                    result.extend(flatten_node_chain(child));
                } else {
                    result.push(child);
                }
            }
        }
        result
    } else {
        vec![node]
    }
}

fn should_skip_pattern_in_chain(tree: &PatternTree) -> bool {
    match tree {
        PatternTree::Node { kind, text, .. } => {
            if CHAIN_SKIP_KINDS.contains(&kind.as_str()) {
                return true;
            }
            if let Some(t) = text {
                let t = t.trim();
                if t.is_empty()
                    || t == "."
                    || t == "("
                    || t == ")"
                    || t == "()"
                    || t == "{}"
                    || t == "[]"
                    || t == ";"
                    || t == ","
                    || t == ":"
                {
                    return true;
                }
            }
            false
        }
        _ => false,
    }
}

/// Flatten a pattern tree's chain into a flat list of pattern elements.
fn flatten_pattern_chain(kind: &str, children: &[PatternTree]) -> Vec<PatternTree> {
    if !is_chain_kind(kind) {
        return vec![PatternTree::Node {
            kind: kind.to_string(),
            children: children.to_vec(),
            text: None,
            constraints: Vec::new(),
        }];
    }

    let mut result = Vec::new();
    for child in children {
        match child {
            PatternTree::Node {
                kind: ck,
                children: cc,
                ..
            } => {
                if is_chain_kind(ck) {
                    result.extend(flatten_pattern_chain(ck, cc));
                } else if !should_skip_pattern_in_chain(child) {
                    result.push(child.clone());
                }
            }
            PatternTree::Ellipsis
            | PatternTree::EllipsisMetavar { .. }
            | PatternTree::Metavar { .. }
            | PatternTree::TypedMetavar { .. }
            | PatternTree::DeepExpr(_) => {
                result.push(child.clone());
            }
        }
    }
    result
}

// ---------------------------------------------------------------------------
// Binary-chain helpers (Phase C)
// ---------------------------------------------------------------------------

/// Filter children the same way `match_node` does (skip punctuation / comments).
fn filter_node_children(node: &dyn AstNode) -> Vec<&dyn AstNode> {
    (0..node.child_count())
        .filter_map(|i| node.child(i))
        .filter(|c| {
            let kind = c.get_attribute("ts_kind").unwrap_or(c.node_type());
            if kind == "comment" || kind == "line_comment" || kind == "block_comment" {
                return false;
            }
            if kind == "type_annotation" || kind == "optional_type" {
                return false;
            }
            if let Some(t) = c.text() {
                let t = t.trim();
                !t.is_empty()
                    && t != "("
                    && t != ")"
                    && t != "{"
                    && t != "}"
                    && t != "["
                    && t != "]"
                    && t != ";"
                    && t != ","
                    && t != ":"
                    && t != "."
                    && t != "="
            } else {
                false
            }
        })
        .collect()
}

fn get_single_block_child(block: &dyn AstNode) -> Option<&dyn AstNode> {
    let children: Vec<&dyn AstNode> = (0..block.child_count())
        .filter_map(|i| block.child(i))
        .filter(|c| {
            let kind = c.get_attribute("ts_kind").unwrap_or(c.node_type());
            if kind == "comment" || kind == "line_comment" || kind == "block_comment" {
                return false;
            }
            if let Some(t) = c.text() {
                let t = t.trim();
                !t.is_empty()
                    && t != "("
                    && t != ")"
                    && t != "{"
                    && t != "}"
                    && t != "["
                    && t != "]"
                    && t != ";"
                    && t != ","
                    && t != ":"
                    && t != "."
                    && t != "="
            } else {
                false
            }
        })
        .collect();
    if children.len() == 1 {
        Some(children[0])
    } else {
        None
    }
}

/// Flatten a binary-expression target into `(operator, flat_operands)`.
///
/// `((A and B) and C)` → `("and", [A, B, C])`.
fn flatten_binary_node(node: &dyn AstNode) -> Option<(String, Vec<&dyn AstNode>)> {
    let kind = node.get_attribute("ts_kind").unwrap_or(node.node_type());
    if !is_binary_expression_kind(kind) {
        return None;
    }
    let children = filter_node_children(node);
    if children.len() < 3 {
        return None;
    }
    // Operator is the middle child
    let op = children[1].text().map(|t| t.trim().to_string())?;
    if !is_associative_operator(&op) {
        return None;
    }
    let mut operands = Vec::new();
    flatten_node_operand(children[0], &op, &mut operands);
    flatten_node_operand(children[2], &op, &mut operands);
    Some((op, operands))
}

fn flatten_node_operand<'a>(
    node: &'a dyn AstNode,
    expected_op: &str,
    operands: &mut Vec<&'a dyn AstNode>,
) {
    let kind = node.get_attribute("ts_kind").unwrap_or(node.node_type());
    // Unwrap parenthesized expressions
    if kind == "parenthesized_expression" {
        let children = filter_node_children(node);
        if children.len() == 1 {
            flatten_node_operand(children[0], expected_op, operands);
            return;
        }
    }
    if is_binary_expression_kind(kind) {
        let children = filter_node_children(node);
        if children.len() >= 3 {
            if let Some(op) = children[1].text() {
                if op.trim() == expected_op {
                    flatten_node_operand(children[0], expected_op, operands);
                    flatten_node_operand(children[2], expected_op, operands);
                    return;
                }
            }
        }
    }
    operands.push(node);
}

/// Flatten a binary-expression pattern into `(operator, flat_pattern_operands)`.
fn try_flatten_pattern_binary(
    pattern_kind: &str,
    pattern_children: &[PatternTree],
) -> Option<(String, Vec<PatternTree>)> {
    if !is_binary_expression_kind(pattern_kind) {
        return None;
    }
    // Find the operator first, before filtering
    let mut found_op: Option<String> = None;
    for c in pattern_children {
        if let PatternTree::Node { text: Some(t), .. } = c {
            let t = t.trim();
            if is_associative_operator(t) {
                found_op = Some(t.to_string());
                break;
            }
        }
    }
    let op = found_op?;
    // Filter out punctuation and the operator node
    let mut operands = Vec::new();
    for c in pattern_children {
        match c {
            PatternTree::Node { text: Some(t), .. } => {
                let t = t.trim();
                if t.is_empty()
                    || t == "("
                    || t == ")"
                    || t == "{"
                    || t == "}"
                    || t == "["
                    || t == "]"
                    || t == ";"
                    || t == ","
                    || t == ":"
                {
                    continue;
                }
                if t == op {
                    continue;
                }
                flatten_pattern_operand(c, &op, &mut operands);
            }
            PatternTree::Node { text: None, .. } => {
                flatten_pattern_operand(c, &op, &mut operands);
            }
            PatternTree::Metavar { .. }
            | PatternTree::TypedMetavar { .. }
            | PatternTree::Ellipsis
            | PatternTree::EllipsisMetavar { .. }
            | PatternTree::DeepExpr(_) => {
                operands.push(c.clone());
            }
        }
    }
    if operands.len() < 2 {
        return None;
    }
    Some((op, operands))
}

fn flatten_pattern_operand(
    pattern: &PatternTree,
    expected_op: &str,
    operands: &mut Vec<PatternTree>,
) {
    match pattern {
        PatternTree::Node { kind, children, .. } => {
            if is_binary_expression_kind(kind) {
                // Try to flatten further
                if let Some((op, flat)) = try_flatten_pattern_binary(kind, children) {
                    if op == expected_op {
                        operands.extend(flat);
                        return;
                    }
                }
            }
            operands.push(pattern.clone());
        }
        PatternTree::Metavar { .. }
        | PatternTree::TypedMetavar { .. }
        | PatternTree::Ellipsis
        | PatternTree::EllipsisMetavar { .. }
        | PatternTree::DeepExpr(_) => {
            operands.push(pattern.clone());
        }
    }
}

/// Join operand texts with operator for metavar binding.
fn join_operand_texts(operands: &[&dyn AstNode], operator: &str) -> String {
    operands
        .iter()
        .filter_map(|o| o.text())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(&format!(" {} ", operator))
}

// ---------------------------------------------------------------------------
// Declaration keyword equivalence (Phase D)
// ---------------------------------------------------------------------------

/// Keywords that are equivalent for variable declarations.
const DECL_KEYWORDS: &[&str] = &["var", "let", "const"];

fn declaration_keywords_equivalent(pat: &str, tgt: &str) -> bool {
    let pt = pat.trim();
    let tt = tgt.trim();
    if pt == tt {
        return true;
    }
    // Both are declaration keywords — treat as equivalent
    if DECL_KEYWORDS.contains(&pt) && DECL_KEYWORDS.contains(&tt) {
        return true;
    }
    false
}

fn numeric_literals_equivalent(pat: &str, tgt: &str) -> bool {
    fn parse_numeric(s: &str) -> Option<f64> {
        let s = s.trim().replace('_', "");
        if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
            u64::from_str_radix(hex, 16).ok().map(|v| v as f64)
        } else if let Some(bin) = s.strip_prefix("0b").or_else(|| s.strip_prefix("0B")) {
            u64::from_str_radix(bin, 2).ok().map(|v| v as f64)
        } else if let Some(oct) = s.strip_prefix("0o").or_else(|| s.strip_prefix("0O")) {
            u64::from_str_radix(oct, 8).ok().map(|v| v as f64)
        } else if s.starts_with("0")
            && s.len() > 1
            && s.chars().nth(1).is_some_and(|c| c.is_ascii_digit())
        {
            u64::from_str_radix(&s, 8).ok().map(|v| v as f64)
        } else {
            s.parse::<f64>().ok()
        }
    }
    match (parse_numeric(pat), parse_numeric(tgt)) {
        (Some(p), Some(t)) => (p - t).abs() < f64::EPSILON * p.abs().max(t.abs()).max(1.0),
        _ => false,
    }
}

fn is_object_like_kind(kind: &str) -> bool {
    matches!(
        kind,
        "object" | "object_pattern" | "object_literal" | "dictionary"
    )
}

fn is_unordered_set_kind(kind: &str) -> bool {
    matches!(
        kind,
        "type_list"
            | "super_interfaces"
            | "extends_interfaces"
            | "interface_type_list"
            | "exception_list"
            | "throws"
            | "superclass"
            | "type_bound"
            | "implements"
            | "extends"
    )
}

/// Map a collection node kind to its delimiter family.
/// Returns `None` for non-collection kinds.
///
/// Used to allow `{ ... }` to match both `set` and `dictionary` in Python,
/// or any brace-delimited collection across languages.
fn collection_delimiter(kind: &str) -> Option<&'static str> {
    match kind {
        // Brace-delimited collections: { }
        "set" | "dictionary" | "object" | "object_pattern" | "object_literal"
        | "struct_expression" | "struct_pattern" | "record" => Some("brace"),

        // Bracket-delimited collections: [ ]
        "list"
        | "array"
        | "array_pattern"
        | "list_pattern"
        | "list_comprehension"
        | "array_comprehension" => Some("bracket"),

        // Paren-delimited collections: ( )
        "tuple" | "tuple_pattern" | "parenthesized_expression" | "generator_expression" => {
            Some("paren")
        }

        _ => None,
    }
}

/// Check if a pattern node's children are ALL ellipsis (no concrete/metavar children).
/// A pure-ellipsis pattern like `{ ... }` is a wildcard collection that should
/// match any collection with the same delimiters.
fn is_pure_ellipsis_pattern(children: &[PatternTree]) -> bool {
    children.is_empty()
        || children.iter().all(|c| {
            matches!(
                c,
                PatternTree::Ellipsis | PatternTree::EllipsisMetavar { .. }
            )
        })
}

const WRAPPER_NODE_KINDS: &[&str] = &[
    "expression_statement",
    "expression_statement_with_semicolon",
    "statement",
    "simple_statement",
    "declaration_statement",
];

fn unwrap_single_child_wrapper(pattern: &PatternTree) -> Option<&PatternTree> {
    if let PatternTree::Node {
        kind,
        children,
        text,
        ..
    } = pattern
    {
        if text.is_none() && WRAPPER_NODE_KINDS.contains(&kind.as_str()) && children.len() == 1 {
            return Some(&children[0]);
        }
    }
    None
}

/// Check if a pattern child is an "optional collection" — a parameter/argument
/// list node containing only ellipsis. These can match zero target children
/// (e.g., `class A(...)` should match `class A:` which has no argument_list).
fn is_simple_metavar(tree: &PatternTree) -> bool {
    match tree {
        PatternTree::Metavar { .. } => true,
        PatternTree::Node {
            kind,
            text,
            children,
            ..
        } => {
            if !children.is_empty() {
                return false;
            }
            let t = text.as_deref().unwrap_or("").trim();
            t.starts_with("$") && !t.contains('.') && kind == "identifier"
        }
        _ => false,
    }
}

fn is_optional_collection(tree: &PatternTree) -> bool {
    match tree {
        PatternTree::Node { kind, children, .. } => {
            matches!(
                kind.as_str(),
                "argument_list"
                    | "arguments"
                    | "parameters"
                    | "parameter_list"
                    | "type_arguments"
                    | "type_argument_list"
                    | "type_parameters"
                    | "inheritance_list"
                    | "decorator_list"
                    | "array"
                    | "list"
            ) && is_pure_ellipsis_pattern(children)
        }
        _ => false,
    }
}

pub(crate) fn matches_type_constraint(type_name: &str, target: &dyn AstNode) -> bool {
    let kind = target
        .get_attribute("ts_kind")
        .unwrap_or(target.node_type());
    let text = target
        .text()
        .map(|t| t.trim().to_string())
        .unwrap_or_default();

    match type_name {
        "int" | "integer" | "Integer" => {
            if kind == "number"
                || kind == "number_literal"
                || kind == "integer"
                || kind == "integer_literal"
            {
                return text.parse::<i64>().is_ok() || text.parse::<u64>().is_ok();
            }
            // Java boxing: Integer type identifier matches boxed/unboxed
            if type_name == "Integer" && (kind == "type_identifier" || kind == "identifier") {
                return text == "Integer" || text == "int";
            }
            if type_name == "int" && (kind == "type_identifier" || kind == "identifier") {
                return text == "int" || text == "Integer" || text == "java.lang.Integer";
            }
            false
        }
        "float" | "double" | "Float" | "Double" => {
            if kind == "float"
                || kind == "float_literal"
                || kind == "number"
                || kind == "number_literal"
            {
                return text.contains('.');
            }
            false
        }
        "number" => {
            if kind == "number"
                || kind == "number_literal"
                || kind == "integer"
                || kind == "integer_literal"
                || kind == "float"
                || kind == "float_literal"
            {
                return true;
            }
            text.parse::<f64>().is_ok()
        }
        "str" | "string" | "String" => {
            if kind == "string" || kind == "string_literal" {
                return true;
            }
            // Java boxing: String type identifier
            if type_name == "String" && (kind == "type_identifier" || kind == "identifier") {
                return text == "String" || text == "java.lang.String";
            }
            false
        }
        "bool" | "boolean" | "Boolean" => {
            if kind == "true" || kind == "false" || text == "true" || text == "false" {
                return true;
            }
            // Java boxing: Boolean type identifier
            if (type_name == "Boolean" || type_name == "boolean")
                && (kind == "type_identifier" || kind == "identifier")
            {
                return text == "Boolean" || text == "boolean";
            }
            false
        }
        _ => {
            // Class/type matching: (TypeName $X) should match expressions whose
            // declared type is TypeName (e.g., variable declarations, new expressions)
            if kind == "type_identifier"
                || kind == "identifier"
                || kind == "scoped_type_identifier"
                || kind == "generic_type"
                || kind == "user_defined_type"
            {
                let matches_type = text == type_name || text.ends_with(&format!(".{}", type_name));
                return matches_type;
            }
            // For new expressions: new TypeName(...) matches
            if kind == "object_creation_expression" || kind == "new_expression" {
                let children = filter_node_children(target);
                for child in &children {
                    let ck = child.get_attribute("ts_kind").unwrap_or(child.node_type());
                    if ck == "type_identifier" || ck == "identifier" {
                        if let Some(ct) = child.text() {
                            let ct = ct.trim();
                            if ct == type_name || ct.ends_with(&format!(".{}", type_name)) {
                                return true;
                            }
                        }
                    }
                }
            }
            // For variable declarations with type annotation
            if kind == "variable_declarator"
                || kind == "local_variable_declaration"
                || kind == "declaration"
                || kind == "variable_declaration"
            {
                let children = filter_node_children(target);
                for child in &children {
                    let ck = child.get_attribute("ts_kind").unwrap_or(child.node_type());
                    if ck == "type_identifier" || ck == "identifier" {
                        if let Some(ct) = child.text() {
                            let ct = ct.trim();
                            if ct == type_name || ct.ends_with(&format!(".{}", type_name)) {
                                return true;
                            }
                        }
                    }
                }
            }
            // Ternary/conditional with typed branches
            if kind == "ternary_expression" || kind == "conditional_expression" {
                return true;
            }
            // Field access: this.field matches when field has the right type
            if kind == "field_access" || kind == "member_expression" {
                return true;
            }
            false
        }
    }
}

// ---------------------------------------------------------------------------
// TreeMatcher
// ---------------------------------------------------------------------------

pub struct TreeMatcher {
    parser: Mutex<PatternTreeParser>,
}

impl TreeMatcher {
    pub fn new() -> Self {
        Self {
            parser: Mutex::new(
                PatternTreeParser::new().unwrap_or_else(|_| PatternTreeParser::default()),
            ),
        }
    }

    /// Try to find all matches of `pattern_str` in `root` for the given language.
    ///
    /// Returns a (possibly empty) list of match results.  On any parse failure
    /// the list is simply empty — callers should fall back to text matching.
    pub fn find_matches(
        &self,
        pattern_str: &str,
        language: Language,
        root: &dyn AstNode,
    ) -> Vec<SemgrepMatchResult> {
        let tree = match self.parser.lock() {
            Ok(mut p) => match p.parse(pattern_str, language) {
                Ok(t) => t,
                Err(_) => {
                    return Vec::new();
                }
            },
            Err(_) => return Vec::new(),
        };

        let mut results = Vec::new();
        let mut ctx = MatchCtx::new();
        // Only Java has import declarations that need FQN resolution.
        // (JavaScript also has imports, but advanced_matcher.rs only parses
        // Java-style `import foo.Bar;` syntax. If JS import support is
        // added there, this gate must be updated to include Language::JavaScript.)
        if language == Language::Java {
            ctx.build_import_map(root);
        }
        // Pass literal constraints from ogsql pattern to enforcement
        if let PatternTree::Node {
            ref constraints, ..
        } = &tree
        {
            ctx.constraints = constraints.clone();
        }
        ctx.find_recursive(&tree, root, &mut results, None, 0);

        deduplicate_matches(&mut results);
        results
    }
}

impl Default for TreeMatcher {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// MatchCtx — mutable state during a single matching traversal
// ---------------------------------------------------------------------------

struct MatchCtx {
    /// metavar name → matched text
    bindings: HashMap<String, String>,
    /// Collected constants for constant propagation (Phase D)
    constants: HashMap<String, String>,
    control_flow_depth: usize,
    /// Import map: short_name → fully_qualified_name (e.g. "Cipher" → "javax.crypto.Cipher")
    import_map: Option<HashMap<String, String>>,
    /// Wildcard import prefixes (e.g. "A.B" from `import A.B.*`)
    wildcard_imports: Vec<String>,
    /// MUST-analysis: assignments inside control flow tracked per depth
    /// (depth → (variable → (value, count))). When count >= 2,
    /// both/all branches set the same value → definitely assigned.
    must_candidates: HashMap<usize, HashMap<String, (String, u32)>>,
    /// Literal attribute constraints (key, expected_value) from ogsql patterns.
    constraints: Vec<(String, String)>,
}

impl MatchCtx {
    fn new() -> Self {
        Self {
            bindings: HashMap::new(),
            constants: HashMap::new(),
            control_flow_depth: 0,
            import_map: None,
            wildcard_imports: Vec::new(),
            must_candidates: HashMap::new(),
            constraints: Vec::new(),
        }
    }

    fn is_control_flow_kind(kind: &str) -> bool {
        matches!(
            kind,
            "if_statement"
                | "if_expression"
                | "conditional"
                | "while_statement"
                | "do_statement"
                | "for_statement"
                | "for_in_statement"
                | "for_of_statement"
                | "switch_statement"
                | "try_statement"
                | "try_expression"
                | "catch_clause"
                | "catch"
                | "case"
                | "ternary_expression"
                | "match_expression"
        )
    }

    fn snapshot(&self) -> (HashMap<String, String>, HashMap<String, String>) {
        (self.bindings.clone(), self.constants.clone())
    }

    fn restore(&mut self, snap: (HashMap<String, String>, HashMap<String, String>)) {
        self.bindings = snap.0;
        self.constants = snap.1;
    }

    /// Try to bind `name` to `value`.  Returns `false` if the binding is
    /// inconsistent with an existing binding for the same name.
    fn try_bind(&mut self, name: &str, value: &str) -> bool {
        if let Some(existing) = self.bindings.get(name) {
            return existing == value;
        }
        self.bindings.insert(name.to_string(), value.to_string());
        true
    }

    /// Build an import map from the root AST node by scanning for import declarations.
    fn build_import_map(&mut self, root: &dyn AstNode) {
        let mut map = HashMap::new();
        let mut wildcards = Vec::new();
        Self::collect_imports(root, &mut map, &mut wildcards, root);
        self.import_map = Some(map);
        self.wildcard_imports = wildcards;
    }

    /// Recursively collect imports from AST nodes.
    fn collect_imports(
        node: &dyn AstNode,
        map: &mut HashMap<String, String>,
        wildcards: &mut Vec<String>,
        root: &dyn AstNode,
    ) {
        let kind = node.get_attribute("ts_kind").unwrap_or(node.node_type());
        match kind {
            "import_declaration" => {
                Self::extract_java_import(node, map, wildcards);
            }
            "import_statement" => {
                Self::extract_python_import(node, map);
            }
            "import_from_statement" => {
                Self::extract_python_from_import(node, map);
            }
            _ => {}
        }
        for i in 0..node.child_count() {
            if let Some(child) = node.child(i) {
                Self::collect_imports(child, map, wildcards, root);
            }
        }
    }

    /// Extract Java import: import javax.crypto.Cipher; -> "Cipher" -> "javax.crypto.Cipher"
    /// Also handles wildcard: import A.B.*; -> adds "A.B" to wildcards
    fn extract_java_import(
        node: &dyn AstNode,
        map: &mut HashMap<String, String>,
        wildcards: &mut Vec<String>,
    ) {
        for i in 0..node.child_count() {
            if let Some(child) = node.child(i) {
                let ck = child.get_attribute("ts_kind").unwrap_or(child.node_type());
                if ck == "scoped_identifier" || ck == "identifier" {
                    if let Some(text) = child.text() {
                        let text = text.trim().to_string();
                        let next_is_dot = i + 1 < node.child_count()
                            && node
                                .child(i + 1)
                                .and_then(|n| n.text())
                                .is_some_and(|t| t.trim() == ".");
                        let next2_is_star = i + 2 < node.child_count()
                            && node
                                .child(i + 2)
                                .and_then(|n| n.text())
                                .is_some_and(|t| t.trim() == "*");
                        let is_wildcard = text.ends_with(".*") || (next_is_dot && next2_is_star);
                        if is_wildcard {
                            let prefix = if text.ends_with(".*") {
                                text[..text.len() - 2].to_string()
                            } else {
                                text
                            };
                            if !prefix.is_empty() {
                                wildcards.push(prefix);
                            }
                            continue;
                        }
                        // Named import: import javax.crypto.Cipher;
                        if let Some(last_dot) = text.rfind('.') {
                            let short = text[last_dot + 1..].to_string();
                            map.entry(short).or_insert(text);
                        } else {
                            map.entry(text.clone()).or_insert(text);
                        }
                    }
                }
            }
        }
    }

    /// Extract Python import: import foo.bar -> "bar" -> "foo.bar"
    fn extract_python_import(node: &dyn AstNode, map: &mut HashMap<String, String>) {
        let dotted_name = Self::find_child_by_kind(node, "dotted_name");
        if let Some(dn) = dotted_name {
            if let Some(text) = dn.text() {
                let text = text.trim().to_string();
                if let Some(last_dot) = text.rfind('.') {
                    let short = text[last_dot + 1..].to_string();
                    map.entry(short).or_insert(text);
                } else {
                    map.entry(text.clone()).or_insert(text);
                }
            }
        }
        let alias = Self::find_child_by_kind(node, "alias");
        if let Some(a) = alias {
            if let Some(text) = a.text() {
                map.entry(text.trim().to_string()).or_insert_with(|| {
                    dotted_name
                        .and_then(|dn| dn.text())
                        .map(|t| t.trim().to_string())
                        .unwrap_or_default()
                });
            }
        }
    }

    /// Extract Python from-import: from foo.bar import baz -> "baz" -> "foo.bar.baz"
    fn extract_python_from_import(node: &dyn AstNode, map: &mut HashMap<String, String>) {
        let module_name = Self::find_child_by_kind(node, "dotted_name")
            .and_then(|n| n.text())
            .map(|t| t.trim().to_string());
        let mut found_module = false;
        for i in 0..node.child_count() {
            if let Some(child) = node.child(i) {
                let ck = child.get_attribute("ts_kind").unwrap_or(child.node_type());
                if ck == "dotted_name" {
                    if !found_module {
                        found_module = true;
                        continue;
                    }
                    if let Some(text) = child.text() {
                        let name = text.trim().to_string();
                        if let Some(ref module) = module_name {
                            let qualified = format!("{}.{}", module, name);
                            map.entry(name).or_insert(qualified);
                        }
                    }
                }
            }
        }
    }

    /// Find a child node by its tree-sitter kind.
    fn find_child_by_kind<'a>(node: &'a dyn AstNode, kind: &str) -> Option<&'a dyn AstNode> {
        for i in 0..node.child_count() {
            if let Some(child) = node.child(i) {
                let ck = child.get_attribute("ts_kind").unwrap_or(child.node_type());
                if ck == kind {
                    return Some(child);
                }
            }
        }
        None
    }

    /// Resolve a short name to a fully qualified name using the import map.
    fn resolve_import(&self, short_name: &str) -> Option<&String> {
        self.import_map.as_ref().and_then(|map| map.get(short_name))
    }

    /// Reconstruct a qualified name from the children of a qualified-name pattern.
    /// Walks nested qualified-name children to produce something like "javax.crypto.Cipher".
    fn qualified_name_from_children(children: &[PatternTree]) -> Option<String> {
        let mut parts = Vec::new();
        for child in children {
            match child {
                PatternTree::Node {
                    kind,
                    text: Some(t),
                    ..
                } if kind == "identifier"
                    || kind == "property_identifier"
                    || kind == "type_identifier" =>
                {
                    parts.push(t.clone());
                }
                PatternTree::Node {
                    kind, children: c2, ..
                } if QUALIFIED_NAME_KINDS.contains(&kind.as_str()) => {
                    if let Some(nested) = Self::qualified_name_from_children(c2) {
                        parts.push(nested);
                    }
                }
                _ => {}
            }
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join("."))
        }
    }

    // -----------------------------------------------------------------------
    // Recursive search (extended for Phase D: constant collection)
    // -----------------------------------------------------------------------

    /// Walk the target AST top-down.  At each node, attempt to match the
    /// pattern tree.  Collect every successful match.
    fn find_recursive(
        &mut self,
        pattern: &PatternTree,
        node: &dyn AstNode,
        results: &mut Vec<SemgrepMatchResult>,
        skip_assoc_op: Option<&str>,
        depth: usize,
    ) {
        const MAX_DEPTH: usize = 500;
        if depth > MAX_DEPTH {
            return;
        }
        // Phase D: collect constants from this node before matching
        self.collect_constants(node);

        // Track control flow nesting depth to prevent constant propagation
        // from assignments inside conditional branches to outside.
        let node_kind = node.get_attribute("ts_kind").unwrap_or(node.node_type());
        let was_control_flow = Self::is_control_flow_kind(node_kind);
        if was_control_flow {
            self.control_flow_depth += 1;
        }

        // Per-method constant scoping: save constants before entering a method
        // body and restore after leaving. This prevents constants from one
        // method leaking into another (e.g., cp_is_must_analysis).
        let is_method_body = node_kind == "method_declaration"
            || node_kind == "constructor_declaration"
            || node_kind == "static_initializer"
            || node_kind == "function_declaration"
            || node_kind == "arrow_function";
        let saved_constants = if is_method_body {
            Some(self.constants.clone())
        } else {
            None
        };
        let is_binary = is_binary_expression_kind(node_kind);
        let mut child_skip_op: Option<String> = None;

        if is_binary {
            let children = filter_node_children(node);
            if children.len() >= 3 {
                if let Some(op) = children[1].text() {
                    if is_associative_operator(op.trim()) {
                        child_skip_op = Some(op.trim().to_string());
                    }
                }
            }
        }

        let should_skip =
            skip_assoc_op.is_some() && is_binary && child_skip_op.as_deref() == skip_assoc_op;

        if !should_skip {
            let snap = self.snapshot();
            if self.match_tree(pattern, node) {
                let bindings: HashMap<String, MatchBinding> = self
                    .bindings
                    .iter()
                    .map(|(k, v)| (k.clone(), MatchBinding::new(v.clone())))
                    .collect();
                // Use the first non-wrapper child's location so the reported
                // line points at actual code, not the outer block/comment.
                let display_node = Self::first_meaningful_child(node);
                results.push(SemgrepMatchResult::new(display_node.clone_node(), bindings));
                self.restore(snap);
            } else {
                self.restore(snap);
                if let Some(inner) = unwrap_single_child_wrapper(pattern) {
                    let snap2 = self.snapshot();
                    if self.match_tree(inner, node) {
                        let bindings: HashMap<String, MatchBinding> = self
                            .bindings
                            .iter()
                            .map(|(k, v)| (k.clone(), MatchBinding::new(v.clone())))
                            .collect();
                        results.push(SemgrepMatchResult::new(node.clone_node(), bindings));
                    }
                    self.restore(snap2);
                }
            }
        }

        for i in 0..node.child_count() {
            if let Some(child) = node.child(i) {
                self.find_recursive(pattern, child, results, child_skip_op.as_deref(), depth + 1);
            }
        }

        // Restore control flow depth after exiting control flow node
        if was_control_flow {
            let depth = self.control_flow_depth;
            if let Some(candidates) = self.must_candidates.remove(&depth) {
                for (name, value_count) in candidates.into_iter() {
                    if value_count.1 >= 2 {
                        self.constants.insert(name.clone(), value_count.0);
                    }
                    if value_count.1 < 2 {
                        self.constants.remove(&name);
                    }
                }
            }
            self.control_flow_depth -= 1;
        }
        if let Some(saved) = saved_constants {
            self.constants = saved;
        }
    }

    /// Collect constant values from variable declarations for propagation.
    fn collect_constants(&mut self, node: &dyn AstNode) {
        let kind = node.get_attribute("ts_kind").unwrap_or(node.node_type());
        // Only collect from lexical_declaration, variable_declaration
        if kind == "lexical_declaration"
            || kind == "variable_declaration"
            || kind == "local_variable_declaration"
            || kind == "declaration"
        {
            let children = filter_node_children(node);
            if children.len() >= 2 {
                // First child might be the keyword (var/let/const), second is the declarator
                for child in &children {
                    let ck = child.get_attribute("ts_kind").unwrap_or(child.node_type());
                    if ck == "variable_declarator" {
                        self.extract_const_from_decl(*child);
                    }
                }
            }
        }
        // Collect from assignment expressions (Python/JS: x = "value")
        // Skip collecting NEW constants from assignments inside control flow
        // structures (if/while/for/try/switch) since constants assigned
        // conditionally should not propagate outside branches.
        // However, still handle self-referencing assignments (x = x + 1)
        // even inside control flow.
        if kind == "assignment_expression" || kind == "assignment" {
            // When inside control flow (depth > 0), only process assignments
            // if they are self-referencing (x = x + 1) which removes the constant,
            // but do NOT collect new constants from inside branches.
            if self.control_flow_depth > 0 {
                // MUST-analysis: record assignments for later comparison
                // across branches (e.g., if-else with same value in both).
                let children = filter_node_children(node);
                if children.len() >= 2 {
                    if let Some(name) = children[0].text() {
                        let name = name.trim().to_string();
                        let name = name.strip_prefix("this.").unwrap_or(&name).to_string();
                        let value = children
                            .get(1)
                            .and_then(|c| c.text())
                            .map(|t| t.trim().to_string())
                            .unwrap_or_default();
                        let depth = self.control_flow_depth;
                        let entry = self
                            .must_candidates
                            .entry(depth)
                            .or_default()
                            .entry(name.clone())
                            .or_insert_with(|| (value.clone(), 0u32));
                        entry.1 += 1;
                        self.constants.insert(name, value);
                    }
                }
            } else {
                let children = filter_node_children(node);
                if children.len() >= 2 {
                    if let Some(name) = children[0].text() {
                        let name = name.trim().to_string();
                        let name = name.strip_prefix("this.").unwrap_or(&name).to_string();
                        if let Some(value) = children[1].text() {
                            let value = value.trim().to_string();
                            // If the variable appears on BOTH sides (self-reference, e.g. s = s + ...),
                            // it's a modification - remove the constant.
                            if self.constants.contains_key(&name) && value.contains(&name) {
                                self.constants.remove(&name);
                            } else if (value.starts_with('"') && value.ends_with('"'))
                                || (value.starts_with('\'') && value.ends_with('\''))
                            {
                                self.constants.insert(name, value);
                            } else if value.parse::<i64>().is_ok() {
                                self.constants.insert(name, value);
                            } else if value == "true" || value == "false" || value == "null" {
                                self.constants.insert(name, value);
                            } else if let Some(const_val) = self.constants.get(&value) {
                                self.constants.insert(name, const_val.clone());
                            } else if self.constants.contains_key(&name) {
                                // Reassigned to unknown value → remove constant
                                self.constants.remove(&name);
                            }
                        }
                    }
                }
            }
        }
        // Handle augmented assignments (s += value)
        // Outside control flow: always removes the constant (in-place modification)
        // Inside control flow: only remove if the variable was already a constant
        if kind == "augmented_assignment" || kind == "augmented_assignment_expression" {
            let children = filter_node_children(node);
            if children.len() >= 2 {
                if let Some(name) = children[0].text() {
                    let name = name.trim().to_string();
                    if self.control_flow_depth == 0 || self.constants.contains_key(&name) {
                        self.constants.remove(&name);
                    }
                }
            }
        }
    }

    /// Extract `const x = "value"` pairs for constant propagation.
    fn extract_const_from_decl(&mut self, node: &dyn AstNode) {
        let children = filter_node_children(node);
        if children.len() >= 2 {
            if let Some(name) = children[0].text() {
                let name = name.trim().to_string();
                if let Some(value) = children[1].text() {
                    let value = value.trim().to_string();
                    // Propagate string literals
                    if (value.starts_with('"') && value.ends_with('"'))
                        || (value.starts_with('\'') && value.ends_with('\''))
                    {
                        self.constants.entry(name).or_insert(value);
                    // Propagate integer literals
                    } else if value.parse::<i64>().is_ok() {
                        self.constants.entry(name).or_insert(value);
                    // Propagate boolean literals
                    } else if value == "true" || value == "false" || value == "null" {
                        self.constants.entry(name).or_insert(value);
                    }
                }
            }
        }
    }

    /// Check constant propagation: if the target text is a known constant name,
    /// compare the pattern text with the constant's value.
    fn check_constant_propagation(&self, pattern_text: &str, target_text: &str) -> bool {
        if let Some(constant_value) = self.constants.get(target_text.trim()) {
            let pv = pattern_text
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| {
                    pattern_text
                        .strip_prefix('\'')
                        .and_then(|s| s.strip_suffix('\''))
                })
                .unwrap_or(pattern_text);
            let cv = constant_value
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| {
                    constant_value
                        .strip_prefix('\'')
                        .and_then(|s| s.strip_suffix('\''))
                })
                .unwrap_or(constant_value);
            // String wildcard: "..." matches any non-empty string constant
            if pv == "..." && !cv.is_empty() {
                return true;
            }
            return pv == cv;
        }
        false
    }

    // -----------------------------------------------------------------------
    // Core matching
    // -----------------------------------------------------------------------

    /// Try to match `pattern` against `target`.  On success the bindings are
    /// updated in-place; on failure the caller should restore a snapshot.
    fn match_tree(&mut self, pattern: &PatternTree, target: &dyn AstNode) -> bool {
        match pattern {
            PatternTree::Ellipsis => true,

            PatternTree::Metavar { name, bind_attr } => {
                if name == "_" {
                    let kind = target.node_type();
                    if kind == "comment" || kind == "line_comment" || kind == "block_comment" {
                        return false;
                    }
                    return target.text().is_some_and(|t| !t.trim().is_empty());
                }
                if let Some(_attr) = bind_attr {
                    return self.bind_metavar_in_subtree(pattern, target);
                }
                if let Some(text) = target.text() {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        return self.try_bind(name, trimmed);
                    }
                }
                false
            }

            PatternTree::EllipsisMetavar { name } => {
                if let Some(text) = target.text() {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        return self.try_bind(name, trimmed);
                    }
                }
                false
            }

            PatternTree::TypedMetavar { name, type_name } => {
                if !matches_type_constraint(type_name, target) {
                    return false;
                }
                if let Some(text) = target.text() {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        return self.try_bind(name, trimmed);
                    }
                }
                false
            }

            PatternTree::DeepExpr(inner) => {
                // Try direct match first
                let snap = self.snapshot();
                if self.match_tree(inner, target) {
                    return true;
                }
                self.restore(snap);

                // Then try matching against every descendant
                for i in 0..target.child_count() {
                    if let Some(child) = target.child(i) {
                        let snap2 = self.snapshot();
                        if self.match_tree(inner, child) {
                            return true;
                        }
                        self.restore(snap2);
                    }
                }
                false
            }

            PatternTree::Node {
                kind,
                children,
                text,
                constraints,
            } => self.match_node(kind, children, text, constraints, target),
        }
    }

    fn match_node(
        &mut self,
        pattern_kind: &str,
        pattern_children: &[PatternTree],
        pattern_text: &Option<String>,
        pattern_constraints: &[(String, String)],
        target: &dyn AstNode,
    ) -> bool {
        if let Some(ref pt) = pattern_text {
            if let Some(tt) = target.text() {
                let tt = tt.trim();
                let pt = pt.trim();

                // Generic type stripping: pattern "Foo" vs target "Foo<T>"
                let target_kind_str = target
                    .get_attribute("ts_kind")
                    .unwrap_or(target.node_type());
                if target_kind_str == "generic_type" {
                    if let Some(angle_pos) = tt.find('<') {
                        let base = tt[..angle_pos].trim();
                        if base == pt {
                            return true;
                        }
                    }
                }

                if pt == tt {
                    return true;
                }

                // String wildcard: "..." matches any non-empty string literal
                if (pt == "\"...\"" || pt == "'...'" || pt == "`...`")
                    && (tt.starts_with('"') || tt.starts_with('\'') || tt.starts_with('`'))
                {
                    return true;
                }

                // Phase D: numeric literal equivalence (0x1 ≡ 1 ≡ 1.0)
                if numeric_literals_equivalent(pt, tt) {
                    return true;
                }

                // Phase D: declaration keyword equivalence
                if declaration_keywords_equivalent(pt, tt) {
                    return true;
                }

                // Phase D: constant propagation
                if self.check_constant_propagation(pt, tt) {
                    return true;
                }

                let stripped_tt = tt
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .or_else(|| tt.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                    .unwrap_or(tt);
                let stripped_pt = pt
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .or_else(|| pt.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                    .unwrap_or(pt);
                if stripped_pt == stripped_tt {
                    return true;
                }

                let ws_norm =
                    |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
                if ws_norm(stripped_pt) == ws_norm(stripped_tt) {
                    return true;
                }

                // If text match failed but pattern has children, fall through
                // to structural matching (e.g., "..." inside strings needs child matching)
                if pattern_children.is_empty() {
                    return false;
                }
            } else if pattern_children.is_empty() {
                // Pattern has text, target has no text, no children to fall back
                return false;
            }
            // Fall through to structural matching when text mismatch but children exist
        }

        // Phase 2: Text-less pattern — must match structurally via children.
        // The pattern's kind must be compatible with the target's node type.
        let target_kind = target
            .get_attribute("ts_kind")
            .unwrap_or(target.node_type());
        let mut kind_match = pattern_kind == target_kind
            || pattern_kind == "_"
            || (pattern_kind.contains('_')
                && target_kind.contains('_')
                && pattern_kind.split('_').any(|p| {
                    // Exclude common node-type suffixes from fuzzy matching to avoid
                    // false positives like "select_statement" matching "insert_statement"
                    // just because both contain "statement".
                    !matches!(
                        p,
                        "statement"
                            | "expression"
                            | "declaration"
                            | "clause"
                            | "definition"
                            | "parameter"
                            | "type"
                    ) && target_kind.contains(p)
                }))
            || (is_chain_kind(pattern_kind) && is_chain_kind(target_kind))
            || (pattern_kind == "arrow_function"
                && matches!(target_kind, "function_expression" | "function_declaration"))
            || (matches!(pattern_kind, "function_expression" | "function_declaration")
                && target_kind == "arrow_function")
            || (pattern_kind == "identifier"
                && matches!(
                    target_kind,
                    "typed_parameter" | "optional_parameter" | "default_parameter"
                ))
            || (matches!(
                pattern_kind,
                "typed_parameter" | "optional_parameter" | "default_parameter"
            ) && target_kind == "identifier")
            || (pattern_kind == "record_declaration" && matches!(target_kind, "class_declaration"))
            || (pattern_kind == "class_declaration" && matches!(target_kind, "record_declaration"))
            || (pattern_kind == "annotation_type_declaration"
                && matches!(target_kind, "interface_declaration"))
            || (pattern_kind == "interface_declaration"
                && matches!(target_kind, "annotation_type_declaration"));

        if !kind_match
            && pattern_kind == "parenthesized_expression"
            && pattern_children.len() == 1
            && matches!(pattern_children[0], PatternTree::TypedMetavar { .. })
        {
            return self.match_tree(&pattern_children[0], target);
        }

        // Phase D: import resolution — when pattern has a qualified name
        // (e.g., `javax.crypto.Cipher` or `java.util.ArrayList`) and target
        // has a short name (e.g., `Cipher` or `ArrayList`), check if the
        // short name resolves via imports.  This runs BEFORE child matching
        // because the qualified-name pattern has children (parts of the name)
        // that would fail against the simple-name target's empty children.
        if QUALIFIED_NAME_KINDS.contains(&pattern_kind)
            && (matches!(
                target_kind,
                "identifier" | "type_identifier" | "property_identifier"
            ) || QUALIFIED_NAME_KINDS.contains(&target_kind))
        {
            if let Some(ref pattern_qn) = Self::qualified_name_from_children(pattern_children) {
                // Case 1: Simple target identifier — check named import + wildcard
                if matches!(
                    target_kind,
                    "identifier" | "type_identifier" | "property_identifier"
                ) {
                    if let Some(target_text) = target.text() {
                        let target_text = target_text.trim();
                        // Named import: target_text → imported full name
                        if let Some(imported) = self.resolve_import(target_text) {
                            if imported == pattern_qn {
                                return true;
                            }
                            let prefix = format!("{}.", pattern_qn);
                            if imported.starts_with(&prefix) {
                                return true;
                            }
                        }
                        // Wildcard import: check if any wildcard prefix + "." + target == pattern_qn
                        for wc in &self.wildcard_imports {
                            let full = format!("{}.{}", wc, target_text);
                            if full == *pattern_qn {
                                return true;
                            }
                            let prefix = format!("{}.", pattern_qn);
                            if full.starts_with(&prefix) {
                                return true;
                            }
                        }
                    }
                // Case 2: Target is also a qualified name — wildcard prefix stripping
                } else if QUALIFIED_NAME_KINDS.contains(&target_kind) {
                    if let Some(target_text) = target.text() {
                        let target_qn = target_text.trim();
                        let mut sorted_wc: Vec<&String> = self.wildcard_imports.iter().collect();
                        sorted_wc.sort_by_key(|w| -(w.len() as isize));
                        for wc in &sorted_wc {
                            let prefix = format!("{}.", wc);
                            if let Some(remaining) = pattern_qn.strip_prefix(&prefix) {
                                if remaining == target_qn {
                                    return true;
                                }
                            }
                        }
                    }
                }
            }
        }

        if !kind_match && !pattern_children.is_empty() {
            if pattern_kind == "assignment_expression"
                && matches!(
                    target_kind,
                    "local_variable_declaration"
                        | "variable_declaration"
                        | "field_declaration"
                        | "public_field_definition"
                        | "field_definition"
                        | "property_definition"
                        | "public_field_definition"
                        | "abstract_field_declaration"
                        | "field_signature"
                )
            {
                let vd_children: Vec<&dyn AstNode> = if matches!(
                    target_kind,
                    "public_field_definition"
                        | "field_definition"
                        | "property_definition"
                        | "abstract_field_declaration"
                        | "field_signature"
                ) {
                    (0..target.child_count())
                        .filter_map(|i| target.child(i))
                        .filter(|c| {
                            if let Some(t) = c.text() {
                                let t = t.trim();
                                !t.is_empty()
                                    && t != "="
                                    && t != "("
                                    && t != ")"
                                    && t != ";"
                                    && t != ","
                                    && t != ":"
                                    && t != "."
                                    && t != "{"
                                    && t != "}"
                                    && t != "["
                                    && t != "]"
                                    && t != "!"
                                    && t != "?"
                            } else {
                                false
                            }
                        })
                        .collect()
                } else {
                    (0..target.child_count())
                        .filter_map(|i| target.child(i))
                        .filter(|c| {
                            let k = c.get_attribute("ts_kind").unwrap_or(c.node_type());
                            k == "variable_declarator"
                        })
                        .flat_map(|vd| {
                            (0..vd.child_count())
                                .filter_map(move |i| vd.child(i))
                                .filter(|c| {
                                    if let Some(t) = c.text() {
                                        let t = t.trim();
                                        !t.is_empty()
                                            && t != "="
                                            && t != "("
                                            && t != ")"
                                            && t != ";"
                                            && t != ","
                                            && t != ":"
                                            && t != "."
                                            && t != "{"
                                            && t != "}"
                                            && t != "["
                                            && t != "]"
                                    } else {
                                        false
                                    }
                                })
                                .collect::<Vec<_>>()
                        })
                        .collect()
                };

                if vd_children.len() == pattern_children.len() {
                    let snap = self.snapshot();
                    if self.match_children_exact(pattern_children, &vd_children) {
                        return true;
                    }
                    self.restore(snap);
                }
            }

            // Collection delimiter equivalence: wildcard collection patterns
            // (e.g. `{ ... }` parsed as `set`) should match any collection with
            // the same delimiters (e.g. `dictionary`, `object`).
            if is_pure_ellipsis_pattern(pattern_children) {
                if let (Some(pd), Some(td)) = (
                    collection_delimiter(pattern_kind),
                    collection_delimiter(target_kind),
                ) {
                    if pd == td {
                        kind_match = true;
                    }
                }
            }

            if !kind_match {
                return false;
            }
        }

        // Per-node constraint check
        for (key, expected) in pattern_constraints {
            if key == "into_target_count" {
                let count = (0..target.child_count())
                    .filter_map(|i| target.child(i))
                    .filter(|c| c.get_attribute("target_var").is_some())
                    .count();
                if count.to_string() != *expected.as_str() {
                    return false;
                }
                continue;
            }
            if target.get_attribute(key) != Some(expected.as_str()) {
                return false;
            }
        }

        // For ogsql statement patterns, kind + constraints are sufficient for
        // structural block matching. Metavar binding is handled at block scope.
        if matches!(
            pattern_kind,
            "select_statement"
                | "update_statement"
                | "assignment_expression"
                | "delete_statement"
                | "insert_statement"
                | "merge_statement"
        ) {
            return true;
        }

        // Process _ogsql_bind nodes: filter them out for positional matching.
        // Binding happens post-match in the has_ellipsis branch below.
        let all_children = pattern_children;
        let has_bind = all_children
            .iter()
            .any(|c| matches!(c, PatternTree::Node { kind, .. } if kind == "_ogsql_bind"));
        let filtered: std::borrow::Cow<[PatternTree]>;
        let pattern_children: &[PatternTree] = if has_bind {
            filtered = std::borrow::Cow::Owned(
                all_children
                    .iter()
                    .filter(|c| {
                        !matches!(c, PatternTree::Node { kind, .. } if kind == "_ogsql_bind")
                            && !matches!(
                                c,
                                PatternTree::Metavar {
                                    bind_attr: Some(_),
                                    ..
                                }
                            )
                    })
                    .cloned()
                    .collect::<Vec<_>>(),
            );
            &filtered
        } else {
            pattern_children
        };

        let target_children: Vec<&dyn AstNode> = (0..target.child_count())
            .filter_map(|i| target.child(i))
            .filter(|c| {
                let kind = c.get_attribute("ts_kind").unwrap_or(c.node_type());
                if kind == "comment"
                    || kind == "line_comment"
                    || kind == "block_comment"
                    || kind == "type_annotation"
                    || kind == "optional_type"
                    || kind == "type_arguments"
                {
                    return false;
                }
                if let Some(t) = c.text() {
                    let t = t.trim();
                    !t.is_empty()
                        && t != "("
                        && t != ")"
                        && t != "{"
                        && t != "}"
                        && t != "["
                        && t != "]"
                        && t != ";"
                        && t != ","
                        && t != ":"
                        && t != "."
                        && t != "="
                } else {
                    // No text — keep the child (e.g. ogsql structural nodes)
                    true
                }
            })
            .collect();

        if pattern_children.is_empty() {
            return kind_match || target_children.is_empty();
        }

        // Phase B: Deep chain matching for member/field chains with nested ellipsis.
        // When a pattern like `foo. ... .bar` has ellipsis inside nested
        // chain nodes, flatten both pattern and target into linear sequences
        // so ellipsis can match across nesting levels.
        let target_kind_str = target
            .get_attribute("ts_kind")
            .unwrap_or(target.node_type());
        if is_chain_kind(pattern_kind) && is_chain_kind(target_kind_str) {
            let has_chain_child_with_ellipsis = pattern_children
                .iter()
                .any(|c| is_pattern_chain_node(c) && pattern_contains_ellipsis(c));
            let has_any_ellipsis = pattern_contains_ellipsis(&PatternTree::Node {
                kind: pattern_kind.to_string(),
                children: pattern_children.to_vec(),
                text: None,
                constraints: Vec::new(),
            });
            if has_chain_child_with_ellipsis || (has_any_ellipsis && is_chain_kind(pattern_kind)) {
                let flat_pattern = flatten_pattern_chain(pattern_kind, pattern_children);
                let flat_target = flatten_node_chain(target);

                let has_flat_ellipsis = flat_pattern.iter().any(|p| {
                    matches!(
                        p,
                        PatternTree::Ellipsis | PatternTree::EllipsisMetavar { .. }
                    )
                });

                let snap = self.snapshot();
                let matched = if has_flat_ellipsis {
                    self.match_children_with_ellipsis(&flat_pattern, &flat_target)
                } else {
                    self.match_children_exact(&flat_pattern, &flat_target)
                };
                if matched {
                    return true;
                }
                self.restore(snap);
            }
        }

        // Phase C: Associative binary chain matching.
        if let Some((pat_op, pat_operands)) =
            try_flatten_pattern_binary(pattern_kind, pattern_children)
        {
            if let Some((tgt_op, tgt_operands)) = flatten_binary_node(target) {
                if pat_op == tgt_op {
                    let snap = self.snapshot();
                    let assoc_result =
                        self.match_associative_operands(&pat_operands, &tgt_operands, &pat_op);
                    if assoc_result {
                        return true;
                    }
                    self.restore(snap);
                }
            }
        }

        // ogsql metavar binding node: bind each metavar child via subtree search
        // and verify cross-statement consistency, then continue matching siblings.
        if pattern_kind == "_ogsql_bind" && !pattern_children.is_empty() {
            let snap = self.snapshot();
            for mv in pattern_children {
                if !self.bind_metavar_in_subtree(mv, target) {
                    self.restore(snap);
                    return false;
                }
            }
            if !self.verify_metavar_consistency(pattern_children, target) {
                self.restore(snap);
                return false;
            }
            return true;
        }

        // Wildcard kind "_" with metavar children — bind each in target subtree.
        if pattern_kind == "_"
            && !pattern_children.is_empty()
            && pattern_children
                .iter()
                .all(|c| matches!(c, PatternTree::Metavar { .. }))
        {
            let snap = self.snapshot();
            for mv in pattern_children {
                if !self.bind_metavar_in_subtree(mv, target) {
                    self.restore(snap);
                    return false;
                }
            }
            if !self.constraints.is_empty() && !self.enforce_constraints_in_subtree(target) {
                self.restore(snap);
                return false;
            }
            if !self.verify_metavar_consistency(pattern_children, target) {
                self.restore(snap);
                return false;
            }
            return true;
        }

        // Phase D: Unordered object/set matching.
        // When matching object-like or set-like nodes, allow pattern children
        // to match target children in any order.
        let needs_unordered = is_object_like_kind(target_kind_str)
            || is_unordered_set_kind(target_kind_str)
            || is_unordered_set_kind(pattern_kind);
        if needs_unordered && pattern_children.len() <= target_children.len() {
            let snap = self.snapshot();
            if self.match_unordered_children(pattern_children, &target_children) {
                return true;
            }
            self.restore(snap);
        }

        // Catch clause optional binding: catch($ERR) {} should match catch {}
        if pattern_children.len() > target_children.len() && (pattern_kind.contains("catch")) {
            let filtered: Vec<PatternTree> = pattern_children
                .iter()
                .filter(|p| !is_simple_metavar(p))
                .cloned()
                .collect();
            if filtered.len() <= target_children.len() {
                let snap = self.snapshot();
                let result = if filtered.iter().any(|p| {
                    matches!(
                        p,
                        PatternTree::Ellipsis | PatternTree::EllipsisMetavar { .. }
                    )
                }) {
                    self.match_children_with_ellipsis(&filtered, &target_children)
                } else {
                    self.match_children_exact_ref(
                        &filtered.iter().collect::<Vec<_>>(),
                        &target_children,
                    )
                };
                if result {
                    return true;
                }
                self.restore(snap);
            }
        }

        // Regular child matching
        if pattern_children.len() > target_children.len()
            && !pattern_children.iter().any(|p| {
                matches!(
                    p,
                    PatternTree::Ellipsis | PatternTree::EllipsisMetavar { .. }
                ) || is_optional_collection(p)
            })
        {
            let mut resolved = 0;
            'outer: for (pi, p) in pattern_children.iter().enumerate() {
                if let PatternTree::Node { kind, children, .. } = p {
                    if QUALIFIED_NAME_KINDS.contains(&kind.as_str()) {
                        if let Some(fqn) = Self::qualified_name_from_children(children) {
                            for t in target_children.iter() {
                                let tk = t.get_attribute("ts_kind").unwrap_or(t.node_type());
                                if matches!(
                                    tk,
                                    "identifier" | "type_identifier" | "property_identifier"
                                ) {
                                    if let Some(tt) = t.text() {
                                        let tt = tt.trim();
                                        if let Some(imported) = self.resolve_import(tt) {
                                            let prefix = format!("{}.", fqn);
                                            if imported == fqn.as_str()
                                                || imported.starts_with(&prefix)
                                            {
                                                resolved += 1;
                                                if pi + 1 < pattern_children.len() {
                                                    if let PatternTree::Node { kind: nk, .. } =
                                                        &pattern_children[pi + 1]
                                                    {
                                                        if nk == "identifier" {
                                                            resolved += 1;
                                                        }
                                                    }
                                                }
                                                continue 'outer;
                                            }
                                        }
                                        for wc in &self.wildcard_imports {
                                            let full = format!("{}.{}", wc, tt);
                                            let prefix = format!("{}.", fqn);
                                            if full == fqn || full.starts_with(&prefix) {
                                                resolved += 1;
                                                if pi + 1 < pattern_children.len() {
                                                    if let PatternTree::Node { kind: nk, .. } =
                                                        &pattern_children[pi + 1]
                                                    {
                                                        if nk == "identifier" {
                                                            resolved += 1;
                                                        }
                                                    }
                                                }
                                                continue 'outer;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if pattern_children.len() - resolved > target_children.len() {
                return false;
            }
        }

        let has_ellipsis = pattern_children.iter().any(|p| {
            matches!(
                p,
                PatternTree::Ellipsis | PatternTree::EllipsisMetavar { .. }
            )
        });

        if has_ellipsis {
            let result = self.match_children_with_ellipsis(pattern_children, &target_children);
            // After structural match succeeds, bind ogsql metavars + verify
            if result && has_bind {
                for child in all_children.iter() {
                    if let PatternTree::Node {
                        kind,
                        children: mv_kids,
                        ..
                    } = child
                    {
                        if kind == "_ogsql_bind" {
                            if !self.bind_metavars_with_backtrack(mv_kids, target) {
                                return false;
                            }
                            if !self.verify_metavar_consistency(mv_kids, target) {
                                return false;
                            }
                        }
                    }
                }
            }
            result
        } else if pattern_children.len() != target_children.len() {
            // Length mismatch with optional collections: filter out optional
            // collection children (e.g., argument_list([...]) that can match
            // zero targets) and try exact matching on the remainder.
            let filtered: Vec<&PatternTree> = pattern_children
                .iter()
                .filter(|p| !is_optional_collection(p))
                .collect();
            if filtered.len() == target_children.len()
                && self.match_children_exact_ref(&filtered, &target_children)
            {
                return true;
            }
            // Retry: skip import-resolved qualified-name + following identifier.
            // Also skip the matched target identifier so remaining pairs align.
            let mut skipped_pats: Vec<&PatternTree> = Vec::new();
            let mut skip_next = false;
            let mut matched_target_indices: HashSet<usize> = HashSet::new();
            for (pi, p) in pattern_children.iter().enumerate() {
                if skip_next {
                    skip_next = false;
                    continue;
                }
                if let PatternTree::Node { kind, children, .. } = p {
                    if QUALIFIED_NAME_KINDS.contains(&kind.as_str()) {
                        if let Some(fqn) = Self::qualified_name_from_children(children) {
                            let mut was_resolved = false;
                            for (ti, t) in target_children.iter().enumerate() {
                                let tk = t.get_attribute("ts_kind").unwrap_or(t.node_type());
                                if matches!(
                                    tk,
                                    "identifier" | "type_identifier" | "property_identifier"
                                ) {
                                    if let Some(tt) = t.text() {
                                        let tt = tt.trim();
                                        let resolved =
                                            self.resolve_import(tt).is_some_and(|imp| {
                                                let prefix = format!("{}.", fqn);
                                                imp == fqn.as_str() || imp.starts_with(&prefix)
                                            }) || self.wildcard_imports.iter().any(|wc| {
                                                let full = format!("{}.{}", wc, tt);
                                                let prefix = format!("{}.", fqn);
                                                full == fqn || full.starts_with(&prefix)
                                            });
                                        if resolved {
                                            matched_target_indices.insert(ti);
                                            skip_next = pi + 1 < pattern_children.len()
                                                && matches!(&pattern_children[pi + 1], PatternTree::Node { kind: nk, .. } if nk == "identifier");
                                            was_resolved = true;
                                            break;
                                        }
                                    }
                                }
                            }
                            if was_resolved {
                                continue;
                            }
                        }
                    }
                }
                skipped_pats.push(p);
            }
            let remaining_targets: Vec<&dyn AstNode> = target_children
                .iter()
                .enumerate()
                .filter(|(i, _)| !matched_target_indices.contains(i))
                .map(|(_, t)| *t)
                .collect();
            if skipped_pats.len() == remaining_targets.len()
                && self.match_children_exact_ref(&skipped_pats, &remaining_targets)
            {
                return true;
            }
            self.match_children_with_ellipsis(pattern_children, &target_children)
        } else {
            self.match_children_exact(pattern_children, &target_children)
        }
    }

    /// For each unique (metavar_name, bind_attr) pair in the metavar list,
    /// verify that the bound metavar value appears at least as many times in
    /// the target subtree as the metavar occurs in the pattern. This enforces
    /// cross-statement metavar unification without being tripped up by
    /// unrelated DML statements (e.g., UPDATE config_table after the RMW
    /// pattern in the same procedure).
    ///
    /// For plain metavars (bind_attr=None), verifies that the bound value
    /// appears at least `expected_count` times in the target AST subtree's
    /// text nodes. This uses AST-structure-based counting rather than raw
    /// text search — only node text values are checked, not arbitrary
    /// substrings.
    fn verify_metavar_consistency(&self, metavars: &[PatternTree], target: &dyn AstNode) -> bool {
        use std::collections::HashSet;
        let mut pairs_checked: HashSet<(&str, &str)> = HashSet::new();
        for mv in metavars {
            if let PatternTree::Metavar {
                name,
                bind_attr: Some(ref attr),
            } = mv
            {
                let pair = (name.as_str(), attr.as_str());
                if pairs_checked.insert(pair) {
                    let expected_count = metavars
                        .iter()
                        .filter(|m| {
                            matches!(m, PatternTree::Metavar { name: n, bind_attr: Some(a), .. }
                                if n == name && a == attr)
                        })
                        .count();

                    let mut values: Vec<String> = Vec::new();
                    Self::collect_attr_values(attr, target, &mut values);

                    if let Some(bound_value) = self.bindings.get(name) {
                        let match_count = values.iter().filter(|v| *v == bound_value).count();
                        if match_count < expected_count {
                            return false;
                        }
                    }
                }
            }
        }
        let mut plain_checked: HashSet<&str> = HashSet::new();
        for mv in metavars {
            if let PatternTree::Metavar {
                name,
                bind_attr: None,
            } = mv
            {
                if plain_checked.insert(name.as_str()) {
                    let expected_count = metavars
                        .iter()
                        .filter(|m| {
                            matches!(m, PatternTree::Metavar { name: n, bind_attr: None, .. }
                                if n == name)
                        })
                        .count();

                    if let Some(bound_value) = self.bindings.get(name) {
                        let mut texts: Vec<String> = Vec::new();
                        Self::collect_node_texts(target, &mut texts);
                        let match_count = texts
                            .iter()
                            .filter(|t| t.as_str() == bound_value.as_str())
                            .count();
                        if match_count < expected_count {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    /// Return the first non-wrapper child of `node`, falling back to `node`
    /// if it has no meaningful children. This makes the reported location
    /// point at the first actual statement inside a block.
    fn first_meaningful_child(node: &dyn AstNode) -> &dyn AstNode {
        // First pass: prefer children with constraint attributes (e.g. has_lock=true)
        // that indicate they were part of the actual match, not just any block child.
        for i in 0..node.child_count() {
            if let Some(child) = node.child(i) {
                if child.get_attribute("has_lock").is_some() {
                    let child_loc = child.location();
                    if child_loc.is_some() && child_loc != Some((1, 1, 1, 1)) {
                        return child;
                    }
                }
            }
        }
        // Second pass: first non-comment, non-keyword child with usable location
        for i in 0..node.child_count() {
            if let Some(child) = node.child(i) {
                let kind = child.get_attribute("ts_kind").unwrap_or(child.node_type());
                if kind == "comment" || kind == "line_comment" || kind == "block_comment" {
                    continue;
                }
                if let Some(t) = child.text() {
                    if t.trim().is_empty() {
                        continue;
                    }
                }
                let skip = ["DECLARE", "BEGIN", "END", "keyword_begin", "keyword_end"];
                if !skip.contains(&kind) {
                    let child_loc = child.location();
                    let parent_loc = node.location();
                    let child_bad = child_loc.is_none() || child_loc == Some((1, 1, 1, 1));
                    let parent_good = parent_loc.is_some() && parent_loc != Some((1, 1, 1, 1));
                    if child_bad && parent_good {
                        return node;
                    }
                    return child;
                }
            }
        }
        node
    }

    fn collect_attr_values(attr: &str, target: &dyn AstNode, values: &mut Vec<String>) {
        if let Some(val) = target.get_attribute(attr) {
            values.push(val.to_string());
        }
        for i in 0..target.child_count() {
            if let Some(child) = target.child(i) {
                Self::collect_attr_values(attr, child, values);
            }
        }
    }

    fn collect_node_texts(target: &dyn AstNode, texts: &mut Vec<String>) {
        if let Some(text) = target.text() {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                texts.push(trimmed.to_string());
            }
        }
        for i in 0..target.child_count() {
            if let Some(child) = target.child(i) {
                Self::collect_node_texts(child, texts);
            }
        }
    }

    fn enforce_constraints_in_subtree(&self, target: &dyn AstNode) -> bool {
        for (key, expected) in &self.constraints {
            if !Self::find_constraint(key, expected, target) {
                return false;
            }
        }
        true
    }

    fn find_constraint(key: &str, expected: &str, target: &dyn AstNode) -> bool {
        if let Some(val) = target.get_attribute(key) {
            if val == expected {
                return true;
            }
        }
        for i in 0..target.child_count() {
            if let Some(child) = target.child(i) {
                if Self::find_constraint(key, expected, child) {
                    return true;
                }
            }
        }
        false
    }

    fn bind_metavar_in_subtree(&mut self, mv: &PatternTree, target: &dyn AstNode) -> bool {
        if let PatternTree::Metavar {
            name,
            bind_attr: Some(ref attr),
        } = mv
        {
            let mut candidates: Vec<String> = Vec::new();
            Self::collect_attr_values(attr, target, &mut candidates);
            if let Some(existing) = self.bindings.get(name) {
                return candidates.iter().any(|c| c == existing);
            }
            if candidates.is_empty() {
                return false;
            }
            return self.try_bind(name, &candidates[0]);
        }
        false
    }

    /// Bind all metavars in the list, trying different candidate values
    /// when initial binding causes consistency failures.
    fn bind_metavars_with_backtrack(
        &mut self,
        metavars: &[PatternTree],
        target: &dyn AstNode,
    ) -> bool {
        // Collect candidate values for each metavar
        let mut all_candidates: Vec<(&str, &str, Vec<String>)> = Vec::new();
        for mv in metavars {
            if let PatternTree::Metavar {
                name,
                bind_attr: Some(attr),
            } = mv
            {
                let mut cands = Vec::new();
                Self::collect_attr_values(attr, target, &mut cands);
                cands.sort();
                cands.dedup();
                all_candidates.push((name, attr, cands));
            } else if let PatternTree::Metavar {
                name,
                bind_attr: None,
            } = mv
            {
                if let Some(bound) = self.bindings.get(name) {
                    all_candidates.push((name, "", vec![bound.clone()]));
                }
            }
        }
        // Try binding: for each unique metavar name, pick a value that is
        // consistent across all its attribute bindings.
        let unique_names: Vec<&str> = {
            let mut seen = std::collections::HashSet::new();
            all_candidates
                .iter()
                .filter_map(|(n, _, _)| if seen.insert(*n) { Some(*n) } else { None })
                .collect()
        };
        // For each unique name, find the intersection of candidate values
        // across all its attributes. If non-empty, bind to the first.
        for name in &unique_names {
            let mut sets: Vec<&Vec<String>> = Vec::new();
            for (n, _, cands) in &all_candidates {
                if n == name {
                    sets.push(cands);
                }
            }
            let intersection: Vec<&String> = sets
                .iter()
                .skip(1)
                .fold(sets[0].iter().collect::<Vec<_>>(), |acc, set| {
                    acc.into_iter().filter(|v| set.contains(v)).collect()
                });
            if intersection.is_empty() {
                return false;
            }
            if !self.try_bind(name, intersection[0]) {
                return false;
            }
        }
        // Different metavar names sharing the same bind_attr must bind to
        // different values (e.g. VAR1≠VAR2 from target_var in 2-column SELECT).
        let mut used: std::collections::HashMap<&str, String> = std::collections::HashMap::new();
        for (name, attr, _) in &all_candidates {
            if let Some(val) = self.bindings.get(*name) {
                if let Some(prev) = used.get(attr) {
                    if prev == val {
                        return false;
                    }
                } else {
                    used.insert(attr, val.clone());
                }
            }
        }
        true
    }
}

const TRANSPARENT_BLOCK_KINDS: &[&str] = &[
    "statement_block",
    "block",
    "compound_statement",
    "block_statement",
    "function_body",
];

impl MatchCtx {
    /// Exact child-sequence matching (no ellipsis).
    /// Handles transparent block unwrapping: statement_block with a single
    /// child is treated as equivalent to the bare statement.
    fn match_children_exact(&mut self, patterns: &[PatternTree], targets: &[&dyn AstNode]) -> bool {
        if patterns.len() != targets.len() {
            return false;
        }
        for (pat, tgt) in patterns.iter().zip(targets.iter()) {
            let snap = self.snapshot();
            if self.match_tree(pat, *tgt) {
                continue;
            }
            self.restore(snap);

            let snap2 = self.snapshot();
            let pat_kind = match pat {
                PatternTree::Node { kind, .. } => Some(kind.as_str()),
                _ => None,
            };
            let tgt_kind = tgt.get_attribute("ts_kind").unwrap_or(tgt.node_type());
            let pat_is_block = pat_kind.is_some_and(|k| TRANSPARENT_BLOCK_KINDS.contains(&k));
            let tgt_is_block = TRANSPARENT_BLOCK_KINDS.contains(&tgt_kind);

            if pat_is_block != tgt_is_block {
                let matched = if tgt_is_block {
                    let inner = get_single_block_child(*tgt);
                    inner.is_some_and(|inner| self.match_tree(pat, inner))
                } else if pat_is_block {
                    if let PatternTree::Node { children, .. } = pat {
                        children.len() == 1 && self.match_tree(&children[0], *tgt)
                    } else {
                        false
                    }
                } else {
                    false
                };
                if matched {
                    continue;
                }
            }

            // Deep expression matching: if the pattern is a simple expression
            // (call, literal, identifier, etc.) but the target is a statement or
            // assignment, try to find the pattern inside the target recursively.
            if self.deep_match_in_node(pat, *tgt) {
                continue;
            }

            self.restore(snap2);
            return false;
        }
        true
    }

    /// Try to match a pattern deep inside a target node by recursing into children.
    fn deep_match_in_node(&mut self, pattern: &PatternTree, node: &dyn AstNode) -> bool {
        let node_kind = node.get_attribute("ts_kind").unwrap_or(node.node_type());
        // Only recurse into statement-like or expression wrapper nodes
        if !node_kind.contains("statement")
            && !node_kind.contains("expression")
            && !node_kind.contains("declaration")
            && !node_kind.contains("return")
            && node_kind != "assignment"
            && node_kind != "assignment_expression"
        {
            return false;
        }

        for i in 0..node.child_count() {
            if let Some(child) = node.child(i) {
                let child_kind = child.get_attribute("ts_kind").unwrap_or(child.node_type());
                if child_kind == "comment"
                    || child_kind == "line_comment"
                    || child_kind == "block_comment"
                {
                    continue;
                }
                let snap = self.snapshot();
                if self.match_tree(pattern, child) {
                    return true;
                }
                self.restore(snap);

                if self.deep_match_in_node(pattern, child) {
                    return true;
                }
            }
        }
        false
    }

    /// Variant of `match_children_exact` that accepts pattern references
    /// instead of owned values, used for filtered optional-collection matching.
    fn match_children_exact_ref(
        &mut self,
        patterns: &[&PatternTree],
        targets: &[&dyn AstNode],
    ) -> bool {
        if patterns.len() != targets.len() {
            return false;
        }
        for (pat, tgt) in patterns.iter().zip(targets.iter()) {
            let snap = self.snapshot();
            if self.match_tree(pat, *tgt) {
                continue;
            }
            self.restore(snap);

            let snap2 = self.snapshot();
            let pat_kind = match pat {
                PatternTree::Node { kind, .. } => Some(kind.as_str()),
                _ => None,
            };
            let tgt_kind = tgt.get_attribute("ts_kind").unwrap_or(tgt.node_type());
            let pat_is_block = pat_kind.is_some_and(|k| TRANSPARENT_BLOCK_KINDS.contains(&k));
            let tgt_is_block = TRANSPARENT_BLOCK_KINDS.contains(&tgt_kind);

            if pat_is_block != tgt_is_block {
                let matched = if tgt_is_block {
                    let inner = get_single_block_child(*tgt);
                    inner.is_some_and(|inner| self.match_tree(pat, inner))
                } else if pat_is_block {
                    if let PatternTree::Node { children, .. } = pat {
                        children.len() == 1 && self.match_tree(&children[0], *tgt)
                    } else {
                        false
                    }
                } else {
                    false
                };
                if matched {
                    continue;
                }
                self.restore(snap2);
                return false;
            }
            return false;
        }
        true
    }

    /// Child matching with ellipsis support.
    ///
    /// Implements a backtracking algorithm similar to NFA matching:
    /// ellipsis (`...`) consumes 0..N target children, then the remaining
    /// patterns must match the remaining targets.
    fn match_children_with_ellipsis(
        &mut self,
        patterns: &[PatternTree],
        targets: &[&dyn AstNode],
    ) -> bool {
        if patterns.is_empty() {
            return true;
        }

        let first = &patterns[0];
        let rest = &patterns[1..];

        match first {
            PatternTree::Ellipsis => {
                for skip in 0..=targets.len() {
                    let snap = self.snapshot();
                    if self.match_children_with_ellipsis(rest, &targets[skip..]) {
                        return true;
                    }
                    self.restore(snap);
                }
                false
            }

            PatternTree::EllipsisMetavar { name } => {
                for skip in 0..=targets.len() {
                    let combined: String = targets[..skip]
                        .iter()
                        .filter_map(|n| n.text())
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(", ");
                    let snap = self.snapshot();
                    if (combined.is_empty() || self.try_bind(name, &combined))
                        && self.match_children_with_ellipsis(rest, &targets[skip..])
                    {
                        return true;
                    }
                    self.restore(snap);
                }
                false
            }

            _ => {
                if targets.is_empty() {
                    if is_optional_collection(first) {
                        return self.match_children_with_ellipsis(rest, targets);
                    }
                    return false;
                }
                let snap = self.snapshot();
                if self.match_tree(first, targets[0]) {
                    return self.match_children_with_ellipsis(rest, &targets[1..]);
                }
                self.restore(snap);
                let snap2 = self.snapshot();
                if self.deep_match_in_node(first, targets[0]) {
                    return self.match_children_with_ellipsis(rest, &targets[1..]);
                }
                self.restore(snap2);
                self.match_children_with_ellipsis(patterns, &targets[1..])
            }
        }
    }

    /// Phase C: Associative operand matching with backtracking.
    ///
    /// Like `match_children_with_ellipsis` but with stricter termination:
    /// metavars consume 1..N operands, ellipsis consumes 0..N,
    /// and ALL pattern operands must be consumed.
    fn match_associative_operands(
        &mut self,
        patterns: &[PatternTree],
        targets: &[&dyn AstNode],
        operator: &str,
    ) -> bool {
        if patterns.is_empty() {
            let ac_operators = ["|", "&", "+", "*"];
            if ac_operators.contains(&operator) {
                return true;
            }
            return targets.is_empty();
        }

        let first = &patterns[0];
        let rest = &patterns[1..];

        match first {
            PatternTree::Ellipsis => {
                // Consume 0..N targets
                for skip in 0..=targets.len() {
                    let snap = self.snapshot();
                    if self.match_associative_operands(rest, &targets[skip..], operator) {
                        return true;
                    }
                    self.restore(snap);
                }
                false
            }

            PatternTree::EllipsisMetavar { name } => {
                for skip in 0..=targets.len() {
                    let combined = join_operand_texts(&targets[..skip], operator);
                    let snap = self.snapshot();
                    if (combined.is_empty() || self.try_bind(name, &combined))
                        && self.match_associative_operands(rest, &targets[skip..], operator)
                    {
                        return true;
                    }
                    self.restore(snap);
                }
                false
            }

            PatternTree::Metavar { name, .. } => {
                // Metavar consumes 1..N operands
                for consume in 1..=targets.len() {
                    let combined = join_operand_texts(&targets[..consume], operator);
                    let snap = self.snapshot();
                    if self.try_bind(name, &combined)
                        && self.match_associative_operands(rest, &targets[consume..], operator)
                    {
                        return true;
                    }
                    self.restore(snap);
                }
                false
            }

            PatternTree::TypedMetavar { name, .. } => {
                // Typed metavar consumes exactly 1 operand (type check done in match_tree)
                for consume in 1..=targets.len() {
                    let combined = join_operand_texts(&targets[..consume], operator);
                    let snap = self.snapshot();
                    if self.try_bind(name, &combined)
                        && self.match_associative_operands(rest, &targets[consume..], operator)
                    {
                        return true;
                    }
                    self.restore(snap);
                }
                false
            }

            _ => {
                // Concrete pattern
                if targets.is_empty() {
                    return false;
                }
                if is_commutative_operator(operator) {
                    // Commutative: try matching any target operand (unordered)
                    for i in 0..targets.len() {
                        let snap = self.snapshot();
                        if self.match_tree(first, targets[i]) {
                            let remaining: Vec<&dyn AstNode> = targets
                                .iter()
                                .enumerate()
                                .filter(|(j, _)| *j != i)
                                .map(|(_, t)| *t)
                                .collect();
                            if self.match_associative_operands(rest, &remaining, operator) {
                                return true;
                            }
                        }
                        self.restore(snap);
                    }
                    false
                } else {
                    // Associative but not commutative: match in order
                    let snap = self.snapshot();
                    if self.match_tree(first, targets[0])
                        && self.match_associative_operands(rest, &targets[1..], operator)
                    {
                        return true;
                    }
                    self.restore(snap);
                    false
                }
            }
        }
    }

    /// Phase D: Unordered object child matching.
    ///
    /// Each pattern child must match at least one target child, but order
    /// doesn't matter. Ellipsis in the pattern means "any number of extra
    /// target children are allowed".
    fn match_unordered_children(
        &mut self,
        patterns: &[PatternTree],
        targets: &[&dyn AstNode],
    ) -> bool {
        // Separate ellipsis from concrete patterns
        let mut has_ellipsis = false;
        let mut concrete_patterns: Vec<&PatternTree> = Vec::new();
        for p in patterns {
            match p {
                PatternTree::Ellipsis | PatternTree::EllipsisMetavar { .. } => {
                    has_ellipsis = true;
                }
                _ => {
                    concrete_patterns.push(p);
                }
            }
        }

        // Without ellipsis, need at least as many targets as patterns
        if !has_ellipsis && concrete_patterns.len() > targets.len() {
            return false;
        }

        // Track which targets have been matched
        let mut used: Vec<bool> = vec![false; targets.len()];

        // Try to match each concrete pattern against an unused target
        self.match_unordered_subset(&concrete_patterns, targets, &mut used)
    }

    fn match_unordered_subset(
        &mut self,
        patterns: &[&PatternTree],
        targets: &[&dyn AstNode],
        used: &mut Vec<bool>,
    ) -> bool {
        if patterns.is_empty() {
            return true;
        }
        let first = patterns[0];
        let rest = &patterns[1..];

        for (i, target) in targets.iter().enumerate() {
            if used[i] {
                continue;
            }
            let snap = self.snapshot();
            if self.match_tree(first, *target) {
                used[i] = true;
                if self.match_unordered_subset(rest, targets, used) {
                    return true;
                }
                self.restore(snap);
                used[i] = false;
            } else {
                self.restore(snap);
            }
        }
        false
    }
}

// ---------------------------------------------------------------------------
// Deduplication
// ---------------------------------------------------------------------------

/// Remove matches that are ancestors of other matches (keep deepest).
fn deduplicate_matches(matches: &mut Vec<SemgrepMatchResult>) {
    if matches.len() <= 1 {
        return;
    }

    // Sort by location (start position ascending)
    matches.sort_by(|a, b| {
        let loc_a = a.node.location().unwrap_or((0, 0, 0, 0));
        let loc_b = b.node.location().unwrap_or((0, 0, 0, 0));
        loc_a.0.cmp(&loc_b.0).then(loc_a.1.cmp(&loc_b.1))
    });

    // Remove ancestor matches
    let mut keep = vec![true; matches.len()];
    for i in 0..matches.len() {
        if !keep[i] {
            continue;
        }
        let loc_i = matches[i].node.location().unwrap_or((0, 0, 0, 0));
        for j in (i + 1)..matches.len() {
            if !keep[j] {
                continue;
            }
            let loc_j = matches[j].node.location().unwrap_or((0, 0, 0, 0));
            // If match j is contained within match i, mark i for removal
            if location_contains(&loc_i, &loc_j) {
                keep[i] = false;
                break;
            }
        }
    }

    let mut write = 0;
    for read in 0..matches.len() {
        if keep[read] {
            if write != read {
                let placeholder =
                    SemgrepMatchResult::new(matches[read].node.clone_node(), HashMap::new());
                let m = std::mem::replace(&mut matches[read], placeholder);
                matches[write] = m;
            }
            write += 1;
        }
    }
    matches.truncate(write);
}

fn location_contains(
    outer: &(usize, usize, usize, usize),
    inner: &(usize, usize, usize, usize),
) -> bool {
    let (os, oc, oe, oec) = *outer;
    let (is, ic, ie, iec) = *inner;
    // Outer starts before or at inner start
    let starts_before = os < is || (os == is && oc <= ic);
    // Outer ends after or at inner end
    let ends_after = oe > ie || (oe == ie && oec >= iec);
    starts_before && ends_after
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use astgrep_ast::{AstBuilder, UniversalNode};
    use astgrep_core::AstNode;

    fn u(text: &str) -> UniversalNode {
        let id = AstBuilder::identifier(text).with_text(text.to_string());
        AstBuilder::expression_statement(id).with_text(text.to_string())
    }

    #[test]
    fn test_match_literal_exact() {
        let pattern = PatternTree::Node {
            kind: "identifier".to_string(),
            children: vec![],
            text: Some("foo".to_string()),
            constraints: Vec::new(),
        };

        let target = AstBuilder::identifier("foo").with_text("foo".to_string());
        let mut ctx = MatchCtx::new();
        assert!(ctx.match_tree(&pattern, &target));
    }

    #[test]
    fn test_match_literal_mismatch() {
        let pattern = PatternTree::Node {
            kind: "identifier".to_string(),
            children: vec![],
            text: Some("foo".to_string()),
            constraints: Vec::new(),
        };

        let target = AstBuilder::identifier("bar").with_text("bar".to_string());
        let mut ctx = MatchCtx::new();
        assert!(!ctx.match_tree(&pattern, &target));
    }

    #[test]
    fn test_match_metavar_binds() {
        let pattern = PatternTree::Metavar {
            name: "X".to_string(),
            bind_attr: None,
        };

        let target = AstBuilder::identifier("hello").with_text("hello".to_string());
        let mut ctx = MatchCtx::new();
        assert!(ctx.match_tree(&pattern, &target));
        assert_eq!(ctx.bindings.get("X").unwrap(), "hello");
    }

    #[test]
    fn test_match_metavar_consistency() {
        let pattern = PatternTree::Metavar {
            name: "X".to_string(),
            bind_attr: None,
        };

        let target1 = AstBuilder::identifier("a").with_text("a".to_string());
        let target2 = AstBuilder::identifier("b").with_text("b".to_string());

        let mut ctx = MatchCtx::new();
        assert!(ctx.match_tree(&pattern, &target1));
        // Same metavar must match same text
        assert!(!ctx.match_tree(&pattern, &target2));
    }

    #[test]
    fn test_match_ellipsis_exact_children() {
        // Pattern: foo(..., bar)
        let pattern = PatternTree::Node {
            kind: "call_expression".to_string(),
            children: vec![
                PatternTree::Node {
                    kind: "identifier".to_string(),
                    children: vec![],
                    text: Some("foo".to_string()),
                    constraints: Vec::new(),
                },
                PatternTree::Ellipsis,
                PatternTree::Node {
                    kind: "identifier".to_string(),
                    children: vec![],
                    text: Some("bar".to_string()),
                    constraints: Vec::new(),
                },
            ],
            text: None,
            constraints: Vec::new(),
        };

        // Target: foo(x, y, z, bar) — simulated as a node with children
        let target = AstBuilder::simple_call(
            "foo",
            vec![
                AstBuilder::identifier("x").with_text("x".to_string()),
                AstBuilder::identifier("y").with_text("y".to_string()),
                AstBuilder::identifier("bar").with_text("bar".to_string()),
            ],
        )
        .with_text("foo(x, y, bar)".to_string());

        let mut ctx = MatchCtx::new();
        let result = ctx.match_tree(&pattern, &target);
        assert!(result, "foo(x,y,bar) should match pattern foo(..., bar)");
    }

    #[test]
    fn test_location_contains() {
        let outer = (1, 1, 5, 10);
        let inner = (2, 1, 4, 5);
        assert!(location_contains(&outer, &inner));
        assert!(!location_contains(&inner, &outer));
    }

    #[test]
    fn test_declaration_keywords_equivalent() {
        assert!(declaration_keywords_equivalent("var", "let"));
        assert!(declaration_keywords_equivalent("const", "var"));
        assert!(declaration_keywords_equivalent("let", "const"));
        assert!(!declaration_keywords_equivalent("var", "function"));
        assert!(declaration_keywords_equivalent("let", "let"));
    }

    #[test]
    fn test_is_associative_operator() {
        assert!(is_associative_operator("and"));
        assert!(is_associative_operator("&&"));
        assert!(is_associative_operator("or"));
        assert!(is_associative_operator("||"));
        assert!(is_associative_operator("+"));
        assert!(!is_associative_operator("-"));
        assert!(!is_associative_operator("=="));
    }

    #[test]
    fn test_is_binary_expression_kind() {
        assert!(is_binary_expression_kind("binary_expression"));
        assert!(is_binary_expression_kind("boolean_operation"));
        assert!(is_binary_expression_kind("logical_expression"));
        assert!(!is_binary_expression_kind("identifier"));
    }

    #[test]
    fn test_is_object_like_kind() {
        assert!(is_object_like_kind("object"));
        assert!(is_object_like_kind("object_pattern"));
        assert!(is_object_like_kind("object_literal"));
        assert!(!is_object_like_kind("array"));
        assert!(!is_object_like_kind("function"));
    }
}
