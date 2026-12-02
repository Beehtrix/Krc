use super::super::cfg::parser::TreeNode;
use super::super::parser_token::{Keyword, ParserTokenKind, Type as TokenType};
use super::post_parse_error::{PostParseError, PostParseErrorKind};
use super::postparser::{branch, span, token};
use super::structs::Type;
use crate::lexer::span::Span;

/// TypeSpec → BaseType | 짧은 BaseType | 부호 없는 BaseType | TypeSpec & | TypeSpec N 개
pub(super) fn type_spec(node: &TreeNode) -> Result<Type, PostParseError> {
    match branch(node).1 {
        [base] => base_type(base, None, span(node)),
        [TreeNode::Leaf(modifier), base] => base_type(base, Some(&modifier.kind), span(node)),
        [inner, _] => Ok(Type::Address(Box::new(type_spec(inner)?))),
        [inner, count, count_word] => match token(count) {
            ParserTokenKind::Int(n) => {
                let element = type_spec(inner)?;
                // C refuses an array of 0 elements: nothing to read or write
                if *n == 0 {
                    let ty = format!("{} 0개", element.source_name());
                    let zero = Span::new(span(count).start, span(count_word).end);
                    return Err(PostParseError::new(
                        PostParseErrorKind::ArrayOfSizeZero(ty),
                        zero,
                    ));
                }
                Ok(Type::Array(Box::new(element), *n as usize))
            }
            kind => panic!("a count was expected, found {kind:?}"),
        },
        _ => unreachable!(),
    }
}

/// BaseType → 정수 | 소수 | 논리 | 문자 | 바이트, with its `짧은` or `부호 없는`; `type_span` is the
/// source of the whole type, modifier included
fn base_type(
    node: &TreeNode,
    modifier: Option<&ParserTokenKind>,
    type_span: Span,
) -> Result<Type, PostParseError> {
    let [leaf] = branch(node).1 else {
        unreachable!()
    };
    let short = matches!(modifier, Some(ParserTokenKind::Keyword(Keyword::Short)));
    let unsigned = matches!(modifier, Some(ParserTokenKind::Keyword(Keyword::Unsigned)));
    let error = |kind| Err(PostParseError::new(kind, type_span));
    match (token(leaf), short, unsigned) {
        (ParserTokenKind::Type(TokenType::Int), _, _) => Ok(Type::Int { short, unsigned }),
        (ParserTokenKind::Type(TokenType::Float), _, false) => Ok(Type::Float { short }),
        (ParserTokenKind::Type(TokenType::Bool), false, false) => Ok(Type::Bool),
        (ParserTokenKind::Type(TokenType::Char), false, false) => Ok(Type::Char),
        (ParserTokenKind::Type(TokenType::Byte), false, false) => Ok(Type::Byte),
        (ParserTokenKind::Type(_), true, _) => error(PostParseErrorKind::ShortType),
        (ParserTokenKind::Type(_), _, true) => error(PostParseErrorKind::UnsignedType),
        (kind, _, _) => panic!("a base type was expected, found {kind:?}"),
    }
}
