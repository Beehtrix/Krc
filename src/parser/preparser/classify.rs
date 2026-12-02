use super::super::parser_token::{Keyword, ParserToken, ParserTokenKind, Particle, Type};
use crate::hangeul::syllable::Syllable;
use crate::lexer::lexer_token::{LexerToken, LexerTokenKind, Operator, Punctuation};
use crate::lexer::span::Span;

use super::pre_parse_error::PreParseError;
use super::pre_parse_warning::{PreParseWarning, PreParseWarningKind};
use super::pre_parser::PreParser;
use super::words::{
    expected_form, has_particule, is_bool, is_counter, is_keyword, is_name_particle, is_particle,
    is_type,
};

/// One lexer token into parser tokens, before the declared names are known
impl PreParser<'_> {
    /// One lexer token gives one parser token, or two for a split word (정수를 → 정수 + 를);
    /// `prev` is the lexer token before it, if any
    pub(super) fn transform_token(
        &mut self,
        token: &LexerToken,
        prev: Option<&LexerTokenKind>,
    ) -> Result<Vec<ParserToken>, PreParseError> {
        let kind = match &token.kind {
            LexerTokenKind::HangulWord(word) => return self.hangul_word(word, token.span, prev),
            LexerTokenKind::LatinWord(name) => ParserTokenKind::Name(name.clone()),
            LexerTokenKind::Float(value) => ParserTokenKind::Float(*value),
            LexerTokenKind::Int(value) => ParserTokenKind::Int(*value),
            LexerTokenKind::Str(value) => ParserTokenKind::Str(value.clone()),
            LexerTokenKind::Punctuation(punctuation) => ParserTokenKind::Punctuation(*punctuation),
            LexerTokenKind::Operator(Operator::AndAnd) => ParserTokenKind::Keyword(Keyword::And),
            LexerTokenKind::Operator(Operator::OrOr) => ParserTokenKind::Keyword(Keyword::Or),
            LexerTokenKind::Operator(operator) => ParserTokenKind::Operator(*operator),
            LexerTokenKind::Eof => ParserTokenKind::Eof,
        };
        Ok(vec![ParserToken::new(kind, token.span)])
    }

    /// After a number, a string, `)` or a Latin name, `word` is a particle alone (42를, 0이에요,
    /// printf를); after a number, a warning when it does not fit the 받침 of the number read in
    /// Sino-Korean. None when `word` is no particle there
    fn check_solo_particule(
        &mut self,
        word: &str,
        span: Span,
        prev: Option<&LexerTokenKind>,
    ) -> Option<Vec<ParserToken>> {
        let particle = is_particle(word)?;
        match prev? {
            // the 받침 of the last syllable read: the last digit, or 십 백 천… (영 for 0) when
            // it is 0, which all have one like 영; (으)로 and 의 have no rule here
            LexerTokenKind::Int(n) if is_name_particle(word).is_some() => {
                let read = Syllable::char_from_number(n % 10)?.to_string();
                self.check_batchim(&n.to_string(), &read, word, &particle, span);
            }
            LexerTokenKind::Int(_)
            | LexerTokenKind::Float(_)
            | LexerTokenKind::Str(_)
            | LexerTokenKind::LatinWord(_) => {}
            LexerTokenKind::Punctuation(Punctuation::RParen)
            | LexerTokenKind::Punctuation(Punctuation::RBrack) => {
                // the last thing read before the `)`s: (가 + 나)를 → 나, ((가 + 3))를 → 3
                let tokens = self.tokens;
                let last = tokens[..self.pos - 1]
                    .iter()
                    .rev()
                    .find(|t| t.kind != LexerTokenKind::Punctuation(Punctuation::RParen))
                    .map(|t| &t.kind);
                match last {
                    Some(LexerTokenKind::Int(_)) => {
                        return self.check_solo_particule(word, span, last);
                    }
                    Some(LexerTokenKind::HangulWord(name)) if is_name_particle(word).is_some() => {
                        self.check_batchim(name, name, word, &particle, span);
                    }
                    _ => {}
                }
            }

            _ => return None,
        }
        Some(vec![ParserToken::new(
            ParserTokenKind::Particle(particle),
            span,
        )])
    }

    /// Classifies a Hangul word, in this order:
    /// 1. the whole word is a keyword, a type, a boolean, a counter before a type or a verb form:
    ///    반환하는, 정수, 참, 두 (정수), 더해서 (반환하는 is not 반환하 + 는)
    /// 2. after a number, a string, `)` or a Latin name, the whole word is a particle: 42를,
    ///    0이에요, printf를
    /// 3. a keyword, a type or a boolean followed by a particle: 정수를, 값이에요, 10개예요, 참이면
    /// 4. anything else is an identifier, left whole: 나를, 결과
    fn hangul_word(
        &mut self,
        word: &str,
        span: Span,
        prev: Option<&LexerTokenKind>,
    ) -> Result<Vec<ParserToken>, PreParseError> {
        let whole = |kind| Ok(vec![ParserToken::new(kind, span)]);

        if let Some(keyword) = is_keyword(word) {
            return whole(ParserTokenKind::Keyword(keyword));
        }
        if let Some(ty) = is_type(word) {
            return whole(ParserTokenKind::Type(ty));
        }
        if let Some(value) = is_bool(word) {
            return whole(ParserTokenKind::Bool(value));
        }
        if let Some(count) = is_counter(word)
            && self.type_follows()
        {
            return whole(ParserTokenKind::Counter(count));
        }
        if let Some((infinitive, ending)) = self.verbs.get(word) {
            return whole(ParserTokenKind::Verb {
                infinitive: infinitive.clone(),
                ending: *ending,
            });
        }

        if let Some(particle) = self.check_solo_particule(word, span, prev) {
            return Ok(particle);
        }

        if let Some((stem, particle)) = has_particule(word) {
            let stem_kind = is_keyword(stem)
                .map(ParserTokenKind::Keyword)
                .or_else(|| is_type(stem).map(ParserTokenKind::Type))
                .or_else(|| is_bool(stem).map(ParserTokenKind::Bool));
            if let Some(stem_kind) = stem_kind {
                self.check_batchim(stem, stem, &word[stem.len()..], &particle, span);
                // byte offsets, like Span: 정수를 0..9 → 정수 0..6, 를 6..9
                let cut = span.start + stem.len();
                return Ok(vec![
                    ParserToken::new(stem_kind, Span::new(span.start, cut)),
                    ParserToken::new(
                        ParserTokenKind::Particle(particle),
                        Span::new(cut, span.end),
                    ),
                ]);
            }
        }

        // not split here: 결과 is a name, not 결 + 과, and only the declared names can tell
        whole(ParserTokenKind::Ident(word.to_string()))
    }

    /// A warning when `written`, the particle after `shown`, is not the form the 받침 of `read`
    /// asks for: `shown` is the stem as written (42, 정수), `read` how it sounds (이, 정수)
    pub(super) fn check_batchim(
        &mut self,
        shown: &str,
        read: &str,
        written: &str,
        particle: &Particle,
        span: Span,
    ) {
        let expected = expected_form(read, particle);
        let form = &expected[read.len()..];
        if written != form {
            self.warnings.push(PreParseWarning::new(
                PreParseWarningKind::BadBatchim {
                    found: format!("{shown}{written}"),
                    expected: format!("{shown}{form}"),
                },
                span,
            ));
        }
    }

    /// Whether the next lexer token starts a type: 정수, or 짧은 / 부호 (없는) before it. A counter
    /// is only one before a type: 세 and 열 stay free as names
    fn type_follows(&self) -> bool {
        let LexerTokenKind::HangulWord(next) = &self.peek().kind else {
            return false;
        };
        is_type(next).is_some() || next == "짧은" || next == "부호"
    }

    /// `부호 없는` is two lexer tokens for one keyword: reads both, gives one `Unsigned` spanning
    /// them; None, reading nothing more, for anything else
    pub(super) fn merge_unsigned(&mut self, token: &LexerToken) -> Option<ParserToken> {
        let LexerTokenKind::HangulWord(first) = &token.kind else {
            return None;
        };
        let LexerTokenKind::HangulWord(second) = &self.peek().kind else {
            return None;
        };
        if first != "부호" || second != "없는" {
            return None;
        }
        let end = self.bump().span.end;
        Some(ParserToken::new(
            ParserTokenKind::Keyword(Keyword::Unsigned),
            Span::new(token.span.start, end),
        ))
    }

    /// `@` right before a type is `주소` after it: `@정수` → Type(Int) + Type(Address), `@@정수`
    /// two addresses, `@짧은 정수` waits for 정수. Each `@` is held in `ats` until the next word
    /// shows whether a type follows; anywhere else `@` stays the operator, the address of a
    /// variable. Before the declared names, so that `@정수 가)` declares 가
    pub(super) fn at_before_a_type(
        parsed: Vec<ParserToken>,
        ats: &mut Vec<Span>,
    ) -> Vec<ParserToken> {
        if let [
            ParserToken {
                kind: ParserTokenKind::Operator(Operator::At),
                span,
            },
        ] = parsed.as_slice()
        {
            ats.push(*span);
            return Vec::new();
        }
        if ats.is_empty() {
            return parsed;
        }
        let base = parsed.iter().position(
            |token| matches!(token.kind, ParserTokenKind::Type(ty) if ty != Type::Address),
        );
        let modifier = matches!(
            parsed.first().map(|token| &token.kind),
            Some(ParserTokenKind::Keyword(Keyword::Short | Keyword::Unsigned))
        );
        match base {
            // `짧은`, `부호 없는` alone: the base type is in the next word
            None if modifier => parsed,
            Some(base) if base == 0 || modifier => {
                let addresses = ats
                    .drain(..)
                    .map(|span| ParserToken::new(ParserTokenKind::Type(Type::Address), span));
                let mut tokens = parsed;
                tokens.splice(base + 1..base + 1, addresses);
                tokens
            }
            _ => ats
                .drain(..)
                .map(|span| ParserToken::new(ParserTokenKind::Operator(Operator::At), span))
                .chain(parsed)
                .collect(),
        }
    }
}
