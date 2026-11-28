use crate::lexer::span::Span;
use crate::parser::{
    cfg::{
        parsing_table::parsing_table::{Action, ParsingTable},
        rulesorganiser::rulesorganiser::RuleOrganiser,
        structs::ParserNode,
    },
    parser_token::ParserToken,
};

/// The grammar starts with its start rule
const START_RULE: usize = 0;

pub struct Parser {
    pub rules: RuleOrganiser,
    table: ParsingTable,
}

#[derive(Debug, PartialEq)]
pub enum TreeNode {
    Leaf(ParserToken),
    /// `rule` is an index of the grammar; a nullable one can have no children
    Node {
        rule: usize,
        children: Vec<TreeNode>,
    },
}

impl TreeNode {
    /// From the start of the first token to the end of the last one; `None` for an empty rule (ε)
    pub fn span(&self) -> Option<Span> {
        let first = self.first_token()?;
        let last = self.last_token()?;
        Some(Span::new(first.span.start, last.span.end))
    }

    fn first_token(&self) -> Option<&ParserToken> {
        match self {
            TreeNode::Leaf(token) => Some(token),
            TreeNode::Node { children, .. } => children.iter().find_map(TreeNode::first_token),
        }
    }

    fn last_token(&self) -> Option<&ParserToken> {
        match self {
            TreeNode::Leaf(token) => Some(token),
            TreeNode::Node { children, .. } => children.iter().rev().find_map(TreeNode::last_token),
        }
    }
}

impl Parser {
    pub fn new(rules: RuleOrganiser) -> Result<Self, String> {
        let table = ParsingTable::new(&rules, START_RULE)?;
        Ok(Parser { rules, table })
    }

    /// The tree of `tokens`, which end with `Eof` as `pre_parse` gives them; else the first token
    /// the grammar does not expect there
    pub fn run<'a>(&self, tokens: &'a [ParserToken]) -> Result<TreeNode, &'a ParserToken> {
        let mut stack: Vec<TreeNode> = vec![];
        let mut pos: usize = 0;
        let mut stack_state: Vec<usize> = vec![0];

        loop {
            // Eof is never shifted: `pos` stays on it
            let token = &tokens[pos];
            let tok = ParserNode::Term(token.kind.clone());
            match self.table.map.get(&(*stack_state.last().unwrap(), tok)) {
                // the Eof of the start rule is never shifted: it is not in the tree
                Some(Action::Accept) => {
                    return Ok(TreeNode::Node {
                        rule: START_RULE,
                        children: stack,
                    });
                }
                Some(Action::Reduce(rulendx)) => {
                    let Some(r) = self.rules.get(*rulendx) else {
                        unreachable!("the table only reduces by rules of the grammar");
                    };
                    let children = stack.split_off(stack.len() - r.right.len());
                    stack_state.truncate(stack_state.len() - r.right.len());
                    let Some(Action::Goto(newstate)) = self
                        .table
                        .map
                        .get(&(*stack_state.last().unwrap(), ParserNode::NTerm(r.left)))
                    else {
                        unreachable!();
                    };
                    stack.push(TreeNode::Node {
                        rule: *rulendx,
                        children,
                    });
                    stack_state.push(*newstate);
                }
                Some(Action::Shift(newstate)) => {
                    stack_state.push(*newstate);
                    stack.push(TreeNode::Leaf(token.clone()));
                    pos += 1;
                }
                Some(Action::Goto(_)) => unreachable!(),
                None => return Err(token),
            }
        }
    }
}
