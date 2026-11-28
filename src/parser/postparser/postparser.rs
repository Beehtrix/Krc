use super::super::cfg::parser::TreeNode;
use super::super::cfg::rules::RULES;
use super::super::cfg::structs::NTerm;
use super::super::parser_token::ParserTokenKind;
use super::functions::items;
use super::post_parse_error::PostParseError;
use super::structs::Program;
use crate::lexer::span::Span;

/// The parse tree of `Parser::run` (its `StartSymbol` root, holding `Items`) as an AST. Each
/// function of this folder converts one non-terminal: the rules it handles are in its comment,
/// and the children it gets follow their right side. One file per part of the grammar: functions,
/// types, statements, call chains, expressions. A program the grammar accepts but the AST cannot hold (`부호 없는 소수`,
/// `반환해요` with two values…) is an error at the first such place; a tree that does not follow
/// the rules panics
pub fn convert_to_ast_tree(tree: &TreeNode) -> Result<Program, PostParseError> {
    let [items_node] = branch(tree).1 else {
        unreachable!();
    };
    Ok(Program {
        functions: items(items_node)?,
    })
}

/// The left side of the rule of a branch, and its children
pub(super) fn branch<'t>(node: &'t TreeNode) -> (NTerm, &'t [TreeNode]) {
    match node {
        TreeNode::Node { rule, children } => (RULES[*rule].left, children),
        TreeNode::Leaf(token) => panic!("a rule was expected, found the token {:?}", token.kind),
    }
}

/// The token of a leaf
pub(super) fn token(node: &TreeNode) -> &ParserTokenKind {
    match node {
        TreeNode::Leaf(token) => &token.kind,
        TreeNode::Node { rule, .. } => {
            panic!("a token was expected, found {:?}", RULES[*rule].left)
        }
    }
}

/// The source of a node that is not empty
pub(super) fn span(node: &TreeNode) -> Span {
    node.span().expect("an empty rule has no span")
}

pub(super) fn name(node: &TreeNode) -> String {
    match token(node) {
        ParserTokenKind::Name(name) => name.clone(),
        kind => panic!("a name was expected, found {kind:?}"),
    }
}

pub(super) fn verb(node: &TreeNode) -> String {
    match token(node) {
        ParserTokenKind::Verb { infinitive, .. } => infinitive.clone(),
        kind => panic!("a verb was expected, found {kind:?}"),
    }
}
