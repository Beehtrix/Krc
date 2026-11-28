use super::super::cfg::parser::TreeNode;
use super::super::cfg::structs::NTerm;
use super::super::parser_token::ParserTokenKind;
use super::post_parse_error::{PostParseError, PostParseErrorKind};
use super::postparser::{branch, name, span, token, verb};
use super::statements::block;
use super::structs::{Function, Param, Type};
use super::types::type_spec;
use crate::lexer::span::Span;

/// Items → Items Item | ε
pub(super) fn items(node: &TreeNode) -> Result<Vec<Function>, PostParseError> {
    match branch(node).1 {
        [] => Ok(Vec::new()),
        [before, item] => {
            let mut functions = items(before)?;
            functions.push(function(item)?);
            Ok(functions)
        }
        _ => unreachable!(),
    }
}

fn mangle_name(name: String, params: &[Param], is_variadic: bool, is_libc: bool) -> String {
    if is_libc {
        return name;
    }
    let mut fullname = name.clone();
    let p = params
        .iter()
        .map(|p| format!("${}", p.ty))
        .collect::<String>();

    fullname += &p;
    if is_variadic {
        fullname += "$...";
    }
    fullname
}

/// Item → Function | ExternFunction
pub(super) fn function(node: &TreeNode) -> Result<Function, PostParseError> {
    let [inner] = branch(node).1 else {
        unreachable!()
    };
    let (head, params, body, external) = match branch(inner) {
        // Function → VERB-고 TypeSpec 를 반환 Block
        (NTerm::Function, [name @ TreeNode::Leaf(_), return_type, _, _, body]) => {
            return Ok(Function {
                name: verb(name),
                mangled_name: mangle_name(verb(name), &[], false, true),
                span: span(name),
                return_type: Some(type_spec(return_type)?),
                params: Vec::new(),
                variadic: false,
                body: Some(block(body)?),
                external: false,
            });
        }
        // Function → VERB-다 Block
        (NTerm::Function, [name, body]) => {
            return Ok(Function {
                name: verb(name),
                mangled_name: mangle_name(verb(name), &[], false, false),
                span: span(name),
                return_type: None,
                params: Vec::new(),
                variadic: false,
                body: Some(block(body)?),
                external: false,
            });
        }
        // Function → FunctionHead ( Parameters ) Block
        (NTerm::Function, [head, _, params, _, body]) => (head, params, Some(block(body)?), false),
        // Function → FunctionHead ( Parameters ): a function of another file
        (NTerm::Function, [head, _, params, _]) => (head, params, None, false),
        // ExternFunction → 외부 FunctionHead ( Parameters )
        (NTerm::ExternFunction, [_, head, _, params, _]) => (head, params, None, true),
        // Function → SentenceParameters 받아 VERB-고 TypeSpec 를 반환 Block
        (NTerm::Function, [params, _, name, return_type, _, _, body]) => {
            let params = sentence_parameters(params)?;
            return Ok(Function {
                name: verb(name),
                mangled_name: mangle_name(verb(name), &params, false, false),
                span: span(name),
                return_type: Some(type_spec(return_type)?),
                params,
                variadic: false,
                body: Some(block(body)?),
                external: false,
            });
        }
        _ => unreachable!(),
    };
    let (name, name_span, return_type) = function_head(head)?;
    let (params, variadic) = parameters(params)?;
    // `외부` and `main`: the libc symbols, their name as is for the linker
    let is_libc = external || name == "main";
    Ok(Function {
        name: name.clone(),
        mangled_name: mangle_name(name, &params, variadic, is_libc),
        span: name_span,
        return_type,
        params,
        variadic,
        body,
        external,
    })
}

/// FunctionHead → ReturnType FunctionName | FunctionName
/// ReturnType → TypeSpec 를 반환하는
/// FunctionName → VERB-다 | Name
fn function_head(node: &TreeNode) -> Result<(String, Span, Option<Type>), PostParseError> {
    let (return_type, function_name) = match branch(node).1 {
        [return_type, function_name] => {
            (Some(type_spec(&branch(return_type).1[0])?), function_name)
        }
        [function_name] => (None, function_name),
        _ => unreachable!(),
    };
    let [leaf] = branch(function_name).1 else {
        unreachable!()
    };
    let name = match token(leaf) {
        ParserTokenKind::Verb { infinitive, .. } => infinitive.clone(),
        _ => name(leaf),
    };
    Ok((name, span(leaf), return_type))
}

/// Parameters → ε | ParameterList | ParameterList , …
/// ParameterList → Parameter | ParameterList , Parameter
/// Parameter → TypeSpec Name
fn parameters(node: &TreeNode) -> Result<(Vec<Param>, bool), PostParseError> {
    match branch(node).1 {
        [] => Ok((Vec::new(), false)),
        [list] => Ok((parameter_list(list)?, false)),
        [list, _, _] => Ok((parameter_list(list)?, true)),
        _ => unreachable!(),
    }
}

fn parameter_list(node: &TreeNode) -> Result<Vec<Param>, PostParseError> {
    let (mut params, last) = match branch(node).1 {
        [last] => (Vec::new(), last),
        [before, _, last] => (parameter_list(before)?, last),
        _ => unreachable!(),
    };
    params.push(parameter(last)?);
    Ok(params)
}

/// Parameter → TypeSpec Name
fn parameter(node: &TreeNode) -> Result<Param, PostParseError> {
    let [ty, param_name] = branch(node).1 else {
        unreachable!()
    };
    Ok(Param {
        ty: type_spec(ty)?,
        name: name(param_name),
        span: span(param_name),
    })
}

/// SentenceParameters → SentenceList 를
/// A name alone takes the type of the group before it, which must have a counter: `두 정수 가와
/// 나를` is 가 and 나, both 정수. The counter must announce as many names as its group has
fn sentence_parameters(node: &TreeNode) -> Result<Vec<Param>, PostParseError> {
    let [list, _] = branch(node).1 else {
        unreachable!()
    };
    let mut items = Vec::new();
    sentence_list(list, &mut items);
    let mut params = Vec::new();
    let mut group: Option<Group> = None;
    for item in items {
        match branch_or_leaf(item) {
            // SentenceGroup → Parameter | Counter Parameter
            Some((NTerm::SentenceGroup, children)) => {
                if let Some(group) = group {
                    group.check()?;
                }
                let (counter, param_node) = match children {
                    [param_node] => (None, param_node),
                    [counter, param_node] => match token(counter) {
                        ParserTokenKind::Counter(count) => (Some(*count), param_node),
                        kind => panic!("a counter was expected, found {kind:?}"),
                    },
                    _ => unreachable!(),
                };
                let [ty, _] = branch(param_node).1 else {
                    unreachable!()
                };
                group = Some(Group {
                    counter,
                    ty,
                    names: 1,
                    span: span(item),
                });
                params.push(parameter(param_node)?);
            }
            // SentenceItem → Name
            None => {
                let name = name(item);
                let Some(group) = group.as_mut().filter(|group| group.counter.is_some()) else {
                    return Err(PostParseError::new(
                        PostParseErrorKind::ParameterWithoutType(name),
                        span(item),
                    ));
                };
                group.names += 1;
                group.span = Span::new(group.span.start, span(item).end);
                params.push(Param {
                    ty: type_spec(group.ty)?,
                    name,
                    span: span(item),
                });
            }
            Some(_) => unreachable!(),
        }
    }
    if let Some(group) = group {
        group.check()?;
    }
    Ok(params)
}

/// SentenceList → SentenceGroup | SentenceList 와 SentenceItem
/// SentenceItem → SentenceGroup | Name
/// Each parameter in order: a `SentenceGroup` node, or the leaf of a name alone
fn sentence_list<'t>(node: &'t TreeNode, items: &mut Vec<&'t TreeNode>) {
    match branch(node).1 {
        [group] => items.push(group),
        [before, _, item] => {
            sentence_list(before, items);
            match item {
                TreeNode::Node { children, .. } => items.push(&children[0]),
                TreeNode::Leaf(_) => unreachable!(),
            }
        }
        _ => unreachable!(),
    }
}

/// The left side and the children of a branch, `None` for a leaf
fn branch_or_leaf<'t>(node: &'t TreeNode) -> Option<(NTerm, &'t [TreeNode])> {
    match node {
        TreeNode::Node { .. } => Some(branch(node)),
        TreeNode::Leaf(_) => None,
    }
}

/// The parameters that share one type in a sentence declaration: `두 정수 가와 나`
struct Group<'t> {
    /// `두` → 2; `None` for a parameter alone, with its own type
    counter: Option<usize>,
    /// The `TypeSpec` of the first parameter, that the names alone take too
    ty: &'t TreeNode,
    names: usize,
    /// From the counter (or the type) to the last name
    span: Span,
}

impl Group<'_> {
    /// The counter announces as many names as the group has
    fn check(&self) -> Result<(), PostParseError> {
        match self.counter {
            Some(expected) if expected != self.names => Err(PostParseError::new(
                PostParseErrorKind::CounterMismatch {
                    expected,
                    found: self.names,
                },
                self.span,
            )),
            _ => Ok(()),
        }
    }
}
