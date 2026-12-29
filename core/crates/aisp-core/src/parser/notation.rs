//! Reader for the full AISP 5.1 notation.
//!
//! `model` gives a structure to the part of AISP that has one reading. This
//! reader covers the rest of the specification
//! (`docs/user-guides/AI_GUIDE.md`: the Σ_512 glossary, `⟦Σ:Grammar⟧` and the
//! notation used throughout) without giving it a meaning. It splits a document
//! into blocks and statements and checks that each statement is well-formed:
//! known symbols, balanced brackets, and operators standing between operands.
//! So it separates notation that is not modelled from text that is not
//! AISP, and locates the latter exactly.
//!
//! The specification applies functions by juxtaposition (`f x`, `cod f`) but does
//! not say how that differs from prose. Here an argument must be a symbol, a
//! number, a group or a call, never a plain word, so `all users are admins` is
//! not AISP.
//!
//! Statements end at `;`, or at a line break where no operator is pending on
//! either side of it.

use std::ops::Range;

/// Bracket and `if` nesting accepted in one statement.
const MAX_DEPTH: usize = 100;

/// Text that is not well-formed, at a byte offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NotationError {
    pub at: usize,
    pub message: String,
}

/// A well-formed statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Statement {
    /// Byte offset of its first token.
    pub at: usize,
    /// Its text without comments, so that later passes need no rule of their own
    /// for what a comment is.
    pub text: String,
    /// It states something, instead of defining a name or naming a logic. So does
    /// one that quotes a block with its content, as `⟦Σ:Template⟧` does.
    pub is_claim: bool,
}

/// A `⟦name⟧{…}` or `⟦name⟧⟨…⟩` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Block {
    /// Text between `⟦` and `⟧`, without whitespace.
    pub name: String,
    /// The whole block, from `⟦`.
    pub span: Range<usize>,
    pub statements: Vec<Statement>,
    pub errors: Vec<NotationError>,
    /// How many statements were left out for an error.
    pub unread: usize,
}

/// What follows a document's header.
#[derive(Debug, Default)]
pub(super) struct Body {
    /// Statements before the first block, such as `γ≔…` and `⊢ND∧CAT`.
    pub preamble: Vec<Statement>,
    pub blocks: Vec<Block>,
    /// Errors outside blocks.
    pub errors: Vec<NotationError>,
    /// How many statements outside blocks were left out.
    pub unread: usize,
}

/// Read `source` from byte `start`, the end of the header.
pub(super) fn read_body(source: &str, start: usize) -> Body {
    let mut reader = Reader::new(source, start);
    let mut body = Body::default();
    let mut block_starts = Vec::new();
    while let Some(token) = reader.peek() {
        if token.kind == Kind::Open('⟦') {
            block_starts.push(reader.next);
            body.blocks.push(reader.block());
        } else if token.kind == Kind::Semicolon {
            reader.next += 1;
        } else {
            let at = token.span.start;
            let first = reader.next;
            let closes_nothing = matches!(token.kind, Kind::Close(_));
            match reader.statement() {
                Ok(statement) if body.blocks.is_empty() => body.preamble.push(statement),
                Ok(_) => {
                    body.unread += 1;
                    body.errors.push(NotationError {
                        at,
                        message: "text outside any block".to_string(),
                    });
                }
                Err(e) => {
                    body.unread += usize::from(!closes_nothing);
                    body.errors.push(e);
                    reader.skip_statement(first);
                    // A closing bracket that closes nothing
                    if reader.next == first {
                        reader.next += 1;
                    }
                }
            }
        }
    }
    // An unfinished statement must not take in the block after it.
    for (i, token) in reader.tokens.iter().enumerate() {
        if is_block_start(&reader.tokens, i) && block_starts.binary_search(&i).is_err() {
            body.errors.push(NotationError {
                at: token.span.start,
                message: "a block cannot stand inside a statement".to_string(),
            });
        }
    }
    body
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// Number or string.
    Literal,
    Name,
    /// Only between operands, such as `∧`.
    Infix,
    /// Only before an operand, such as `¬`.
    Prefix,
    /// Either, such as `-` or `⊢`.
    Either,
    Lambda,
    /// After an operand, such as `?`.
    Postfix,
    /// `|` or `‖`: delimiters, and for `|` also an operator.
    Bar(char),
    /// The line of an inference rule, `─────`.
    RuleLine,
    Comma,
    Semicolon,
    Open(char),
    Close(char),
    If,
    Then,
    Else,
    Let,
    In,
    Unknown(char),
    UnterminatedString,
}

#[derive(Debug, Clone)]
pub(super) struct Token {
    pub kind: Kind,
    pub span: Range<usize>,
    /// First token on its line.
    starts_line: bool,
    /// For a bracket, the index of the one it pairs with.
    partner: Option<usize>,
}

impl Token {
    /// What it adds to the bracket depth. One without a partner is a symbol.
    fn nesting(&self) -> i32 {
        match self.kind {
            Kind::Open(_) if self.partner.is_some() => 1,
            Kind::Close(_) if self.partner.is_some() => -1,
            _ => 0,
        }
    }
}

/// The tokens to the left of the first `≜` or `≔` outside brackets.
fn head<'t>(source: &str, tokens: &'t [Token]) -> Option<&'t [Token]> {
    let mut depth = 0;
    let end = tokens.iter().position(|t| {
        depth += t.nesting();
        depth == 0 && matches!(&source[t.span.clone()], "≜" | "≔")
    })?;
    Some(&tokens[..end])
}

/// Every name that `statement`, which holds no comments, defines: `f` in
/// `f(x)≜…`, `a` and `b` in `(a,b)≜…`, and `T` in `T:Type≜…`.
pub(crate) fn defined_names(statement: &str) -> Vec<String> {
    let tokens = tokenize(statement, 0);
    let mut names = Vec::new();
    let mut depth = 0;
    let mut annotation = None; // the depth of the `:` before it
    let mut parameters = false; // a bracket here would hold them
    let mut previous = "";
    let head = head(statement, &tokens).unwrap_or_default();
    if let [symbol] = head {
        return vec![statement[symbol.span.clone()].to_string()];
    }
    for token in head {
        let text = &statement[token.span.clone()];
        match token.kind {
            Kind::Open(_) | Kind::Close(_) => {
                depth += token.nesting();
                annotation = annotation.filter(|at| *at <= depth);
            }
            Kind::Comma => {
                annotation = annotation.filter(|at| *at < depth);
                parameters &= depth > 0;
            }
            Kind::Bar(_) | Kind::Postfix | Kind::Literal => {}
            _ if text == ":" => annotation = annotation.or(Some(depth)),
            // `a.b` is a part of `a`.
            _ if text == "." || previous == "." => {}
            _ if annotation.is_none() && (depth == 0 || !parameters) => {
                parameters |= depth == 0;
                names.push(text.to_string());
            }
            _ => {}
        }
        previous = text;
    }
    names
}

fn is_arithmetic(symbol: &str) -> bool {
    matches!(
        symbol,
        "+" | "-" | "−" | "*" | "×" | "·" | "/" | "^" | "%" | "∪" | "∩" | "→" | "λ"
    )
}

fn is_name_char(c: char) -> bool {
    c == '_'
        || c.is_ascii_alphanumeric()
        || matches!(c,
            // No other scripts: they contain look-alikes of these letters.
            'Α'..='ω' | 'ϐ'..='ϖ' | 'ϰ' | 'ϱ' | 'ϵ' | 'ŷ'
            | '\u{2100}'..='\u{214F}' // ℕ ℝ ℭ ℋ …
            | '\u{1D400}'..='\u{1D7FF}' // 𝔸 𝕊 𝒫 𝐁 …
            | '½' | '¼' | '¾' | '\u{2150}'..='\u{215E}'
            | '∅' | '⊤' | '⊥' | '⊘' | '∞' | '∎' | '✓' | '✗' | '…'
            // Operators the specification uses as functions.
            | '∂' | '∇' | '⊞' | '✂' | '⊛')
}

fn is_mark(c: char) -> bool {
    matches!(c,
        '\'' | '′' | '²' | '³' | '¹'
        | '\u{2070}'..='\u{209C}' // superscripts and subscripts
        | '\u{02B0}'..='\u{02B8}' | '\u{02E0}'..='\u{02E4}' // ʰ ʲ ˣ …
        | '\u{1D2C}'..='\u{1D6A}' // ᵀ ᵐ ᵢ …
        | '\u{20D0}'..='\u{20FF}') // combining arrows and the like
}

/// Operators of several characters, longest first within a common prefix.
const OPERATORS: &[(&str, Kind)] = &[
    (">>=", Kind::Infix),
    (">=>", Kind::Infix),
    ("<=>", Kind::Infix),
    ("...", Kind::Name),
    ("..", Kind::Infix),
    (".*", Kind::Name), // any text, in `⟦Σ:Grammar⟧`
    ("+=", Kind::Infix),
    ("-=", Kind::Infix),
    ("++", Kind::Infix),
    ("->", Kind::Infix),
    ("=>", Kind::Infix),
    ("==", Kind::Infix),
    ("!=", Kind::Infix),
    ("<=", Kind::Infix),
    (">=", Kind::Infix),
    ("<-", Kind::Infix),
    (":=", Kind::Infix),
    ("&&", Kind::Infix),
    ("||", Kind::Infix),
    ("∃!", Kind::Prefix),
    // Only where they are not comments; see `tokenize`.
    ("//", Kind::Infix),
    ("#", Kind::Infix),
];

const COMPARISONS: &[&str] = &["≤", "≥", "<", ">", "≡", "≢", "=", "≠", "∈", "∉", "⊆"];

fn symbol(c: char) -> Kind {
    match c {
        '≜' | '≔' | '≡' | '≢' | '=' | '≠' | '<' | '>' | '≤' | '≥' | '≪' | '≫' | '≈' | '≃' | '≅'
        | '∼' | '∝' | '∈' | '∉' | '∋' | '∌' | '⊆' | '⊂' | '⊇' | '⊃' | '⊄' | '⊅' | '⊑' | '⊒'
        | '⋢' | '⋣' | '≻' | '≺' | '∧' | '∨' | '⇒' | '⇐' | '→' | '⇔' | '↔' | '⇄' | '⇏' | '↦'
        | '←' | '↣' | '↠' | '⤳' | '⊸' | '⟶' | '⟹' | '∪' | '∩' | '∖' | '△' | '⊎' | '⧺' | '×'
        | '·' | '∙' | '÷' | '/' | '*' | '%' | '^' | '∘' | '⊗' | '⊙' | '⊣' | ':' | '.' | '@'
        | '∥' => Kind::Infix,
        '¬' | '￢' | '∀' | '∃' | '∄' | '□' | '◇' | '◊' | '○' | '◯' | '√' | '∑' | '∏' | '∐'
        | '⋀' | '⋁' | '⋂' | '⋃' | '⨁' | '⨂' | '⨀' | '∴' | '↑' | '↓' => {
            Kind::Prefix
        }
        '+' | '-' | '−' | '±' | '⊕' | '⊖' | '⊢' | '⊨' | '⊬' | '⊭' => Kind::Either,
        '?' => Kind::Postfix,
        '|' | '‖' => Kind::Bar(c),
        ',' => Kind::Comma,
        ';' => Kind::Semicolon,
        '(' | '[' | '{' | '⟨' | '⟦' | '⟪' | '⌈' | '⌊' => Kind::Open(c),
        ')' | ']' | '}' | '⟩' | '⟧' | '⟫' | '⌉' | '⌋' => Kind::Close(c),
        _ => Kind::Unknown(c),
    }
}

fn closing(open: char) -> char {
    match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '⟨' => '⟩',
        '⟦' => '⟧',
        '⟪' => '⟫',
        '⌈' => '⌉',
        _ => '⌋',
    }
}

pub(super) fn tokenize(source: &str, start: usize) -> Vec<Token> {
    let mut tokens: Vec<Token> = Vec::new();
    let mut at = start;
    let mut starts_line = true;
    while let Some(c) = source[at..].chars().next() {
        if c.is_whitespace() {
            starts_line |= c == '\n';
            at += c.len_utf8();
        } else if is_comment(source, at) {
            at = end_of(source, at, |c| c != '\n');
        } else {
            let (kind, end) = lex(source, at, tokens.last());
            tokens.push(Token {
                kind,
                span: at..end,
                starts_line,
                partner: None,
            });
            starts_line = false;
            at = end;
        }
    }
    match_brackets(source, &mut tokens);
    tokens
}

/// The alphabet 𝔄 of the specification (`⟦Ω:Foundation⟧`).
const ALPHABET: &str = "⊤⊥∧∨¬→↔∀∃λΠΣ≜≡≢∈∉⊂⊃∪∩∘⊕⊖⊗⟨⟩⟦⟧⊢⊨↦⇒∎";

/// The share of the tokens of `source` that are symbols of 𝔄, from 0 to 1.
pub(crate) fn alphabet_share(source: &str) -> f64 {
    let tokens = tokenize(source, 0);
    let symbols = tokens
        .iter()
        .filter(|t| source[t.span.clone()].chars().all(|c| ALPHABET.contains(c)))
        .count();
    symbols as f64 / tokens.len().max(1) as f64
}

/// The end of the run of characters from `at` that satisfy `pred`.
fn end_of(source: &str, at: usize, pred: impl Fn(char) -> bool) -> usize {
    source[at..]
        .find(|c| !pred(c))
        .map_or(source.len(), |n| at + n)
}

fn is_comment(source: &str, at: usize) -> bool {
    let rest = &source[at..];
    // `;;` is the specification's comment, `//` and `#` are extensions, which it
    // also uses as symbols, in `{#,//}`.
    let Some(after) = rest.strip_prefix("//").or_else(|| rest.strip_prefix('#')) else {
        return rest.starts_with(";;");
    };
    !(source[..at].ends_with(['{', ',']) && after.starts_with(['}', ',']))
}

/// The token at `at`: its kind and end.
fn lex(source: &str, at: usize, previous: Option<&Token>) -> (Kind, usize) {
    let rest = &source[at..];
    let c = rest.chars().next().unwrap_or(' ');
    let after = at + c.len_utf8();
    let line_end = || end_of(source, at, |c| c != '\n');
    let touches =
        |kinds: fn(Kind) -> bool| previous.is_some_and(|t| t.span.end == at && kinds(t.kind));
    // `(x)²`, `|x|²`, `conf(x)'`
    if is_mark(c)
        && (touches(|k| matches!(k, Kind::Close(_) | Kind::Postfix))
            || (c != '\'' && touches(|k| matches!(k, Kind::Bar(_)))))
    {
        return (Kind::Postfix, end_of(source, at, is_mark));
    }
    if c == '"' || c == '\'' {
        return match rest[1..].find([c, '\n']) {
            Some(n) if rest[1 + n..].starts_with(c) => (Kind::Literal, after + n + 1),
            _ => (Kind::UnterminatedString, line_end()),
        };
    }
    if c.is_ascii_digit() {
        return (Kind::Literal, end_of_number(source, at));
    }
    // `‖*init` and `Δ⊗λ` are single symbols of the glossary.
    for symbol in ["‖*", "Δ⊗λ"] {
        if rest.starts_with(symbol) {
            return (Kind::Name, end_of_name(source, at + symbol.len()));
        }
    }
    if c == 'λ' {
        // `λ_r` is a name, `λ_.x` a function of an ignored argument.
        let end = end_of_name(source, after);
        return match source[after..end].chars().next() {
            Some(mark) if is_mark(mark) => (Kind::Name, end),
            Some('_') if end > after + 1 => (Kind::Name, end),
            _ => (Kind::Lambda, after),
        };
    }
    if c == '─' {
        return (Kind::RuleLine, end_of(source, at, |c| c == '─'));
    }
    if is_name_char(c) {
        let end = end_of_name(source, after);
        let kind = match &source[at..end] {
            "if" => Kind::If,
            "then" => Kind::Then,
            "else" => Kind::Else,
            "let" => Kind::Let,
            "in" => Kind::In,
            _ => Kind::Name,
        };
        return (kind, end);
    }
    if let Some((text, kind)) = OPERATORS.iter().find(|(o, _)| rest.starts_with(o)) {
        return (*kind, at + text.len());
    }
    // Only where they are used: a long run of them must not be scanned from each.
    let marked = || end_of(source, after, is_mark);
    match symbol(c) {
        // `◊⁺⁺` is a tier and `↓₁` a projection, not operators.
        Kind::Prefix if matches!(c, '◊' | '↓' | '↑') && marked() > after => {
            (Kind::Name, marked())
        }
        kind @ (Kind::Prefix | Kind::Infix | Kind::Either)
            if !source[after..].starts_with('\'') =>
        {
            (kind, marked())
        }
        kind => (kind, after),
    }
}

fn end_of_name(source: &str, at: usize) -> usize {
    let mut end = at;
    for c in source[at..].chars() {
        // `λ` starts a function, except in a subscript.
        let continues = match c {
            'λ' => source[..end].ends_with('_'),
            '*' => source[..end].ends_with('_'), // `ψ_*`
            _ => is_name_char(c) || is_mark(c),
        };
        if !continues {
            break;
        }
        end += c.len_utf8();
    }
    end
}

fn end_of_number(source: &str, at: usize) -> usize {
    let digit = |c: char| c.is_ascii_digit();
    let mut end = end_of(source, at, digit);
    // `0.02`, but not the `0.` of `0..9`.
    if let Some(fraction) = source[end..].strip_prefix('.') {
        if fraction.starts_with(digit) {
            end = end_of(source, end + 1, digit);
        }
    }
    // `1e-10`
    if let Some(exponent) = source[end..].strip_prefix('e') {
        let digits = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        if digits.starts_with(digit) {
            end = end_of(source, source.len() - digits.len(), digit);
        }
    }
    // `90d`
    end_of_name(source, end)
}

/// Fill in `partner`, passing over brackets that have none.
fn match_brackets(source: &str, tokens: &mut [Token]) {
    let mut open: Vec<usize> = Vec::new();
    for i in 0..tokens.len() {
        match tokens[i].kind {
            Kind::Open(_) => {
                if is_block_start(tokens, i) {
                    open.clear();
                }
                open.push(i);
            }
            Kind::Close(close) => {
                let pairs = |start: &usize| {
                    let half_open = matches!(
                        (tokens[*start].kind, close),
                        (Kind::Open('('), ']') | (Kind::Open('['), ')')
                    ) && *start > 0
                        && source[tokens[start - 1].span.clone()] == *"∈";
                    // `x∈(0,1]`
                    half_open || matches!(tokens[*start].kind, Kind::Open(c) if closing(c) == close)
                };
                // Bounded, so that many stray brackets stay cheap to pass over.
                let depth = open.iter().rev().take(MAX_DEPTH).position(pairs);
                if let Some(depth) = depth {
                    let start = open[open.len() - 1 - depth];
                    open.truncate(open.len() - 1 - depth);
                    tokens[start].partner = Some(i);
                    tokens[i].partner = Some(start);
                }
            }
            _ => {}
        }
    }
}

/// `⟦X:` or `⟦X⟧` at the start of a line.
fn is_block_start(tokens: &[Token], i: usize) -> bool {
    let kind = |n: usize| tokens.get(i + n).map(|t| t.kind);
    tokens[i].starts_line
        && kind(0) == Some(Kind::Open('⟦'))
        && matches!(kind(1), Some(Kind::Name))
        && tokens.get(i + 2).is_some_and(|t| {
            t.kind == Kind::Close('⟧') || (t.kind == Kind::Infix && t.span.len() == 1)
        })
}

struct Reader<'a> {
    source: &'a str,
    tokens: Vec<Token>,
    next: usize,
    /// No `∎` stands on the current line before this token.
    no_proof_end_before: usize,
}

/// Where an expression appears, which decides what may end it.
#[derive(Clone, Copy)]
struct Context {
    /// Inside brackets or a keyword form, where line breaks do not end anything
    /// and commas separate.
    bracketed: bool,
    /// The bracket that closes the innermost group.
    close: Option<char>,
    /// Inside `|…|` or `‖…‖`, the bar that closes it.
    bar: Option<char>,
    depth: usize,
}

impl<'a> Reader<'a> {
    fn new(source: &'a str, start: usize) -> Self {
        Self {
            source,
            tokens: tokenize(source, start),
            next: 0,
            no_proof_end_before: 0,
        }
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.next)
    }

    fn kind(&self) -> Option<Kind> {
        self.peek().map(|t| t.kind)
    }

    fn text(&self, token: &Token) -> &'a str {
        &self.source[token.span.clone()]
    }

    /// An error at the next token.
    fn expected(&self, what: &str) -> NotationError {
        let (at, message) = match self.peek() {
            Some(t) => {
                let message = match t.kind {
                    Kind::Unknown(c) => {
                        format!("'{c}' (U+{:04X}) is not an AISP symbol", c as u32)
                    }
                    Kind::UnterminatedString => "unterminated string".to_string(),
                    _ => format!("expected {what}, found '{}'", self.text(t)),
                };
                (t.span.start, message)
            }
            None => (
                self.source.trim_end().len(),
                format!("expected {what}, found the end of the text"),
            ),
        };
        NotationError { at, message }
    }

    fn statement(&mut self) -> Result<Statement, NotationError> {
        let first = self.next;
        if self.kind() == Some(Kind::RuleLine) {
            self.next += 1;
            // `───── [name]`; a name such as `∧I-wf` is not an expression.
            if let Some(label) = self.peek().filter(|t| !t.starts_line) {
                match label.partner {
                    Some(end) if label.kind == Kind::Open('[') => self.next = end + 1,
                    _ => return Err(self.expected("the name of the rule in '[…]'")),
                }
            }
        } else {
            self.expression(Context {
                bracketed: false,
                close: None,
                bar: None,
                depth: 0,
            })?;
        }
        // The expression stops at whatever cannot continue it.
        let ended = match self.peek() {
            None => true,
            Some(t) => t.starts_line || matches!(t.kind, Kind::Semicolon | Kind::Close(_)),
        };
        if !ended {
            return Err(self.expected("an operator or a new line"));
        }
        Ok(self.read_since(first))
    }

    /// The statement made of the tokens from `first` to the next one.
    fn read_since(&self, first: usize) -> Statement {
        let tokens = &self.tokens[first..self.next];
        let at = tokens[0].span.start;
        let mut text = String::new();
        let mut end = at;
        for token in tokens {
            let gap = &self.source[end..token.span.start];
            if gap.trim().is_empty() {
                text.push_str(gap);
            } else {
                text.push('\n'); // which ended the comment
            }
            text.push_str(self.text(token));
            end = token.span.end;
        }
        Statement {
            at,
            text,
            is_claim: self.quotes_block(first)
                || !self.is_definition(first) && !self.names_logic(first),
        }
    }

    /// `…⟦Γ⟧{…}…`
    fn quotes_block(&self, first: usize) -> bool {
        self.tokens[first..self.next].iter().any(|t| {
            let after = t.partner.and_then(|end| self.tokens.get(end + 1));
            t.kind == Kind::Open('⟦')
                && after.is_some_and(|t| matches!(t.kind, Kind::Open('{' | '⟨')))
        })
    }

    /// `name≜…`, `f(x:ℕ)≔…`, `|𝔅|≜…` or `⊕≜…`. As in the specification, the
    /// definition takes the rest of the statement, except that `a≜b ⊢c` is read
    /// as the claim it may be.
    fn is_definition(&self, first: usize) -> bool {
        let tokens = &self.tokens[first..self.next];
        let Some(head) = head(self.source, tokens) else {
            return false;
        };
        if head.is_empty() || self.states_more(&tokens[head.len() + 1..]) {
            return false;
        }
        let mut depth = 0;
        // The depth of a `:`, which governs what follows up to the end of its bracket.
        let mut annotation = None;
        let takes_parameters = head[0].kind == Kind::Name;
        for (i, token) in head.iter().enumerate() {
            let text = self.text(token);
            let part_of_name = match token.kind {
                Kind::Open(_) | Kind::Close(_) => {
                    depth += token.nesting();
                    annotation = annotation.filter(|at| *at <= depth);
                    true
                }
                Kind::Name | Kind::Bar(_) | Kind::Postfix | Kind::Comma => true,
                // `0≜1` is an equation, whatever stands around the numbers.
                Kind::Literal => {
                    let previous = i.checked_sub(1).map(|i| &head[i]);
                    takes_parameters
                        && previous.is_some_and(|t| {
                            depth > 0
                                || matches!(t.kind, Kind::Name | Kind::Close(_))
                                || annotation.is_some() && matches!(self.text(t), "^" | "×")
                        })
                }
                _ if text == ":" => {
                    annotation = annotation.or(Some(depth));
                    true
                }
                _ if text == "." => true,
                _ if annotation.is_some() && matches!(text, "→" | "×") => true,
                // Parameters, as in `f(n+1)≜…`, but nothing that can be false.
                _ if (annotation.is_some() || depth > 0)
                    && takes_parameters
                    && is_arithmetic(text) =>
                {
                    true
                }
                _ if depth > 0 && takes_parameters && text == "∈" => {
                    tokens[i - 1].kind == Kind::Name
                }
                // Only a symbol that is itself defined may be an operator.
                kind => head.len() == 1 && is_operator(Some(kind)),
            };
            if !part_of_name {
                return false;
            }
        }
        true
    }

    /// Whether a value goes on with a judgement or another definition, as in
    /// `a≜b ⊢c` and `a≜λx.x,b≜c`. A judgement may stand in brackets, and a
    /// definition in a record or list, such as `⟨a≜b⟩`, or after `let`. In
    /// `e[x:=1]` the sign is a substitution.
    fn states_more(&self, value: &[Token]) -> bool {
        let mut open = Vec::new();
        value.iter().enumerate().any(|(i, t)| {
            match t.kind {
                Kind::Open(c) if t.partner.is_some() => open.push(c),
                Kind::Close(_) if t.partner.is_some() => {
                    open.pop();
                }
                _ => {}
            }
            let text = self.text(t);
            if text.starts_with(['≜', '≔']) || text.starts_with(":=") {
                let in_record = matches!(open.last(), Some('{' | '[' | '⟨' | '⟪'));
                return !in_record && !(i > 1 && value[i - 2].kind == Kind::Let);
            }
            open.is_empty() && text.starts_with(['⊢', '⊨', '⊬', '⊭'])
        })
    }

    /// `⊢ND∧CAT∧ΠΣ∧μ`: the logics a document assumes, not a claim. Any other
    /// name may be a formula that the document defines.
    fn names_logic(&self, first: usize) -> bool {
        let tokens = &self.tokens[first..self.next];
        self.text(&tokens[0]) == "⊢"
            && tokens.len().is_multiple_of(2)
            && tokens[1..].iter().enumerate().all(|(i, t)| {
                if i % 2 == 0 {
                    matches!(self.text(t), "ND" | "CAT" | "ΠΣ" | "μ")
                } else {
                    self.text(t) == "∧"
                }
            })
    }

    /// After an error in the statement that starts at token `start`: move to
    /// where the next one starts, or to the bracket that ends the block.
    fn skip_statement(&mut self, start: usize) {
        let error = self.next.max(start);
        let mut i = start;
        while let Some(t) = self.tokens.get(i) {
            let ends = match t.kind {
                Kind::Semicolon => i >= error,
                Kind::Close(_) => i >= error && t.partner.is_some(),
                _ => t.starts_line && i > start && i >= error,
            };
            if ends {
                break;
            }
            // Step over what is in brackets, even if the error is inside.
            i = t.partner.map_or(i, |end| end.max(i)) + 1;
        }
        self.next = i;
    }

    fn block(&mut self) -> Block {
        let start = self.tokens[self.next].span.start;
        self.next += 1;
        let mut name = String::new();
        while let Some(t) = self.peek() {
            if t.starts_line || matches!(t.kind, Kind::Close(_) | Kind::Open(_)) {
                break;
            }
            name.push_str(self.text(t));
            self.next += 1;
        }
        let mut block = Block {
            name,
            span: start..start,
            statements: Vec::new(),
            errors: Vec::new(),
            unread: 0,
        };
        if self.kind() != Some(Kind::Close('⟧')) {
            block.errors.push(self.expected("'⟧'"));
        } else {
            self.next += 1;
            match self.kind() {
                Some(Kind::Open(open @ ('{' | '⟨'))) => {
                    self.next += 1;
                    self.block_body(&mut block, Some(closing(open)));
                }
                // Evidence may be written without brackets.
                _ if block.name.starts_with('Ε') => self.block_body(&mut block, None),
                _ => block.errors.push(self.expected("'{' or '⟨'")),
            }
        }
        block.span.end = self.tokens[self.next - 1].span.end;
        block
    }

    fn block_body(&mut self, block: &mut Block, close: Option<char>) {
        loop {
            match self.kind() {
                None => {
                    if let Some(c) = close {
                        block.errors.push(self.expected(&format!("'{c}'")));
                    }
                    return;
                }
                Some(Kind::Semicolon) => self.next += 1,
                Some(Kind::Close(c)) if Some(c) == close => {
                    self.next += 1;
                    return;
                }
                Some(Kind::Close(_)) => {
                    block.errors.push(self.expected("a statement"));
                    self.next += 1;
                }
                Some(Kind::Open('⟦')) if is_block_start(&self.tokens, self.next) => {
                    if let Some(c) = close {
                        block.errors.push(self.expected(&format!("'{c}'")));
                    }
                    return;
                }
                Some(_) => {
                    let start = self.next;
                    if block.name.starts_with('Θ') {
                        if let Some(statement) = self.justification() {
                            block.statements.push(statement);
                            continue;
                        }
                    }
                    match self.statement() {
                        Ok(statement) => block.statements.push(statement),
                        Err(e) => {
                            block.errors.push(e);
                            block.unread += 1;
                            self.skip_statement(start);
                        }
                    }
                }
            }
        }
    }

    /// `π:…∎` on one line: the reason a theorem holds, written for people.
    fn justification(&mut self) -> Option<Statement> {
        let first = self.peek()?;
        // Scanning a long line again for each statement on it would be quadratic.
        if self.next < self.no_proof_end_before {
            return None;
        }
        let colon = self.tokens.get(self.next + 1)?;
        if self.text(first) != "π" || self.text(colon) != ":" {
            return None;
        }
        let start = self.next;
        let mut end = start + 1;
        while !self.text(&self.tokens[end]).ends_with('∎') {
            end += 1;
            if self.tokens.get(end).is_none_or(|t| t.starts_line) {
                self.no_proof_end_before = end;
                return None;
            }
        }
        self.next = end + 1;
        Some(self.read_since(start))
    }

    /// `operand (infix operand)*`, ending before whatever cannot continue it.
    fn expression(&mut self, ctx: Context) -> Result<(), NotationError> {
        if ctx.depth > MAX_DEPTH {
            return Err(NotationError {
                at: self.peek().map_or(self.source.len(), |t| t.span.start),
                message: format!("nested deeper than {MAX_DEPTH} levels"),
            });
        }
        // `∀x∈A,y∈B:…` and `⊢CAT:𝔽,𝔾` contain commas that are not list separators.
        let mut commas = ctx.bracketed;
        let mut first = true;
        loop {
            commas |= self.operand(ctx, first)?;
            first = false;
            while self.is_argument() {
                commas |= self.operand(ctx, false)?;
            }
            let Some(token) = self.peek() else {
                return Ok(());
            };
            let new_statement = token.starts_line && !ctx.bracketed;
            match token.kind {
                // `>>=:A→B` on a new line is about the operator.
                Kind::Infix if new_statement && self.symbol_run(self.next).is_some() => {
                    return Ok(())
                }
                Kind::Infix => {
                    commas |= self.text(token) == "↦";
                    self.next += 1;
                }
                Kind::Bar(c) if ctx.bar == Some(c) => return Ok(()),
                Kind::Bar('|') | Kind::Either if !new_statement => self.next += 1,
                Kind::Comma if commas => {
                    self.next += 1;
                    first = true;
                }
                Kind::Semicolon if ctx.bracketed => {
                    self.next += 1;
                    first = true;
                }
                _ => return Ok(()),
            }
            // Trailing separator
            if first && matches!(self.kind(), Some(Kind::Close(c)) if Some(c) == ctx.close) {
                return Ok(());
            }
        }
    }

    /// Whether the next token is an argument of what precedes it, as in `f x`.
    fn is_argument(&self) -> bool {
        let previous = &self.tokens[self.next - 1];
        let Some(token) = self.peek() else {
            return false;
        };
        if token.starts_line
            || !matches!(previous.kind, Kind::Name | Kind::Close(_) | Kind::Postfix)
        {
            return false;
        }
        let next = self.tokens.get(self.next + 1);
        let called =
            next.is_some_and(|n| matches!(n.kind, Kind::Open(_)) && n.span.start == token.span.end);
        match token.kind {
            Kind::Literal => self.text(token).starts_with(|c: char| c.is_ascii_digit()),
            Kind::Open(_) => true,
            Kind::Lambda => next.is_some_and(|n| matches!(n.kind, Kind::Name | Kind::Open('('))),
            Kind::Name => called || is_symbol(self.text(token)),
            _ => false,
        }
    }

    /// Prefix operators, one operand and its postfixes. Returns whether a prefix
    /// allows commas in the rest of the expression.
    fn operand(&mut self, ctx: Context, first: bool) -> Result<bool, NotationError> {
        let mut commas = false;
        let previous = self.next.checked_sub(1).map(|i| &self.tokens[i]);
        // `def:⊕→+1` starts anew after its label.
        let starts = first || previous.is_some_and(|t| self.text(t) == ":");
        if starts && self.symbols_as_operand(ctx) {
            return Ok(commas);
        }
        loop {
            let Some(token) = self.peek().cloned() else {
                return Err(self.expected("an operand"));
            };
            let after_colon = self
                .next
                .checked_sub(1)
                .is_some_and(|i| self.text(&self.tokens[i]) == ":");
            match token.kind {
                // The tier, not the operator
                Kind::Prefix if self.text(&token) == "◊" && self.nothing_to_apply_to() => {
                    self.next += 1;
                    return Ok(commas);
                }
                Kind::Prefix | Kind::Either => {
                    let text = self.text(&token);
                    commas |= matches!(text, "∀" | "∃" | "∃!" | "⊢");
                    self.next += 1;
                    if matches!(text, "∀" | "∃" | "∃!") {
                        self.binders();
                    }
                }
                // `[≥¾↦◊⁺⁺]`, `all(≢⊥)`, `δ:≥0.40`
                Kind::Infix
                    if ((first && ctx.bracketed) || after_colon)
                        && COMPARISONS.contains(&self.text(&token)) =>
                {
                    self.next += 1
                }
                Kind::Lambda => {
                    commas = true;
                    self.next += 1;
                    let Some(next) = self.peek() else {
                        return Ok(commas);
                    };
                    match next.kind {
                        // `λ.x`, or the symbol itself, as in `∅≻λ≻⊤`
                        Kind::Infix | Kind::Comma | Kind::Close(_) => return Ok(commas),
                        _ => self.binders(),
                    }
                }
                Kind::If => {
                    self.keyword_form(ctx, &[(Kind::Then, "'then'"), (Kind::Else, "'else'")])?
                }
                Kind::Let => self.keyword_form(ctx, &[(Kind::In, "'in'")])?,
                Kind::Name | Kind::Literal => {
                    self.next += 1;
                    self.postfixes(ctx)?;
                    return Ok(commas);
                }
                Kind::Open(open) => {
                    self.group(open, ctx)?;
                    self.postfixes(ctx)?;
                    return Ok(commas);
                }
                Kind::Bar(bar) if ctx.bar != Some(bar) => {
                    self.next += 1;
                    self.expression(Context {
                        bracketed: true,
                        close: None,
                        bar: Some(bar),
                        depth: ctx.depth + 1,
                    })?;
                    if self.kind() != Some(Kind::Bar(bar)) {
                        return Err(self.expected(&format!("'{bar}'")));
                    }
                    self.next += 1;
                    self.postfixes(ctx)?;
                    return Ok(commas);
                }
                _ => return Err(self.expected("an operand")),
            }
        }
    }

    /// Whether the token after the next one cannot start an operand.
    fn nothing_to_apply_to(&self) -> bool {
        self.tokens.get(self.next + 1).is_none_or(|t| {
            t.starts_line
                || matches!(
                    t.kind,
                    Kind::Infix | Kind::Comma | Kind::Semicolon | Kind::Close(_)
                )
        })
    }

    /// Step to the last of the names in `λx y.…` or `∀d s.…`.
    fn binders(&mut self) {
        let mut end = self.next;
        while self.tokens.get(end).map(|t| t.kind) == Some(Kind::Name) {
            end += 1;
        }
        let bound = self
            .tokens
            .get(end)
            .is_some_and(|t| t.kind == Kind::Comma || matches!(self.text(t), "." | ":" | "∈"));
        if bound && end > self.next {
            self.next = end - 1;
        }
    }

    /// Symbols that stand for themselves where an operand may start: the `⊕` of
    /// `{⊕,⊖}` and `⊕⇒…`, the `→⇒` of `[→⇒:1]`, all of `{⊤⊥∧∨}`.
    fn symbols_as_operand(&mut self, ctx: Context) -> bool {
        let start = self.next;
        let kind = |i: usize| self.tokens.get(i).map(|t| t.kind);
        let touching =
            |i: usize| i == start || self.tokens[i].span.start == self.tokens[i - 1].span.end;
        let after_open = |c: char| start.checked_sub(1).and_then(kind) == Some(Kind::Open(c));
        // `[;/↓₁]`
        if kind(start) == Some(Kind::Semicolon) && after_open('[') {
            self.next += 1;
            return true;
        }
        // Any symbol between separators, even a bracket that is not the closing one.
        let single = match kind(start) {
            Some(Kind::Close(c)) => Some(c) != ctx.close,
            Some(Kind::Name | Kind::Literal | Kind::Comma | Kind::Semicolon) | None => false,
            Some(Kind::Unknown(_) | Kind::UnterminatedString | Kind::RuleLine) => false,
            Some(_) => true,
        };
        if single && ctx.close.is_some() {
            let separated = match kind(start + 1) {
                Some(Kind::Comma) => true,
                Some(Kind::Close(c)) => {
                    Some(c) == ctx.close && !matches!(kind(start), Some(Kind::Open(_)))
                }
                _ => false,
            };
            if separated {
                self.next += 1;
                return true;
            }
        }
        // An alphabet: nothing but symbols, all touching.
        if after_open('{') && ctx.close == Some('}') {
            let mut end = start;
            while let Some(t) = self.tokens.get(end) {
                let is_symbol = matches!(
                    t.kind,
                    Kind::Name
                        | Kind::Infix
                        | Kind::Prefix
                        | Kind::Either
                        | Kind::Lambda
                        | Kind::Open(_)
                        | Kind::Close(_)
                ) && self.text(t).starts_with(|c: char| !c.is_ascii());
                if !is_symbol || !touching(end) {
                    break;
                }
                end += 1;
            }
            if end > start + 1 && kind(end) == Some(Kind::Close('}')) {
                self.next = end;
                return true;
            }
        }
        if let Some(colon) = self.symbol_run(start) {
            self.next = colon;
            return true;
        }
        let related = |t: &Token| {
            matches!(self.text(t), "≜" | "≔" | "↦" | "⇒" | "→" | "≻")
                && t.span.start == self.tokens[start].span.end
        };
        if is_operator(kind(start)) && self.tokens.get(start + 1).is_some_and(related) {
            self.next += 1;
            return true;
        }
        false
    }

    /// For touching operators and then `:`, as in `→⇒:right`, the index of the `:`.
    fn symbol_run(&self, start: usize) -> Option<usize> {
        let mut end = start;
        while let Some(t) = self.tokens.get(end) {
            if end > start && t.span.start != self.tokens[end - 1].span.end {
                return None;
            }
            if end > start && self.text(t) == ":" {
                return Some(end);
            }
            if !is_operator(Some(t.kind)) {
                return None;
            }
            end += 1;
        }
        None
    }

    /// `if a then b else …` and `let a in …`: consumes up to the last keyword.
    /// What follows it is the operand the caller goes on to read.
    fn keyword_form(&mut self, ctx: Context, parts: &[(Kind, &str)]) -> Result<(), NotationError> {
        self.next += 1;
        for (keyword, name) in parts {
            self.expression(Context {
                bracketed: true,
                depth: ctx.depth + 1,
                ..ctx
            })?;
            if self.kind() != Some(*keyword) {
                return Err(self.expected(name));
            }
            self.next += 1;
        }
        Ok(())
    }

    fn group(&mut self, open: char, ctx: Context) -> Result<(), NotationError> {
        self.next += 1;
        // Its partner may be of the other kind, as in `x∈(0,1]`.
        let partner = self.tokens[self.next - 1].partner;
        let close = match partner.map(|i| self.tokens[i].kind) {
            Some(Kind::Close(c)) => c,
            _ => closing(open),
        };
        if self.kind() != Some(Kind::Close(close)) {
            self.expression(Context {
                bracketed: true,
                close: Some(close),
                bar: None,
                depth: ctx.depth + 1,
            })?;
        }
        if self.kind() != Some(Kind::Close(close)) {
            return Err(self.expected(&format!("an operator or '{close}'")));
        }
        self.next += 1;
        Ok(())
    }

    /// Calls, indexes and marks, which must touch what they apply to.
    fn postfixes(&mut self, ctx: Context) -> Result<(), NotationError> {
        while let Some(token) = self.peek().cloned() {
            let previous = &self.tokens[self.next - 1];
            if token.span.start != previous.span.end {
                break;
            }
            match token.kind {
                Kind::Postfix => self.next += 1,
                Kind::Open(open @ ('(' | '[' | '{' | '⟨')) => self.group(open, ctx)?,
                // `Stmt*`, `30%`, `ω±`, `97×`: nothing follows to operate on.
                Kind::Infix | Kind::Either
                    if match self.text(&token) {
                        "*" | "%" | "±" => true,
                        "×" => previous.kind == Kind::Literal,
                        _ => false,
                    } && self.nothing_to_apply_to() =>
                {
                    self.next += 1
                }
                _ => break,
            }
        }
        Ok(())
    }
}

fn is_operator(kind: Option<Kind>) -> bool {
    matches!(
        kind,
        Some(Kind::Infix | Kind::Prefix | Kind::Either | Kind::Lambda)
    )
}

/// Whether a name is a symbol, such as `x`, `d'`, `ψ_g` or `x1`, not a word.
fn is_symbol(name: &str) -> bool {
    let base = name.trim_end_matches(is_mark);
    base.chars().nth(1).is_none()
        || name.len() > base.len()
        || base.contains(|c: char| !c.is_ascii() || c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Check that `text` is well-formed statements.
    fn check(text: &str) -> Result<(), NotationError> {
        let mut reader = Reader::new(text, 0);
        while let Some(token) = reader.peek() {
            if token.kind == Kind::Semicolon {
                reader.next += 1;
            } else {
                reader.statement()?;
            }
        }
        Ok(())
    }

    #[track_caller]
    fn accepts(text: &str) {
        assert_eq!(check(text), Ok(()), "{text}");
    }

    #[track_caller]
    fn rejects(text: &str, message: &str) {
        let error = check(text).expect_err(text);
        assert!(error.message.contains(message), "{text}: {error:?}");
    }

    #[test]
    fn reads_notation_the_grammar_does_not_model() {
        for text in [
            "⊢ND∧CAT∧ΠΣ",
            "γ≔⟨game,turn-based⟩",
            "Signal≜V_H⊕V_L⊕V_S",
            "V_H≜ℝ⁷⁶⁸:semantic",
            "Vector≜ℝⁿˣᵐ",
            "User≜⟨id:ℕ,role:𝕊⟩",
            "State≜Playing|Won(Player)|Draw",
            "Position≜ℕ∈[0,8]",
            "BindState≜{⊥:0:crash,∅:1:null,λ:2:adapt,⊤:3:zero-cost}",
            "◊≜{◊⁺⁺:δ≥0.75,◊⁺:δ≥0.60,◊:δ≥0.40,⊘:δ<0.20}",
            "SignalOp≜{⊕,⊖,⊗,∘}",
            "bound≜\"∀D:Ambig(D)<0.02\"",
            "Ambig≜λD.1-|Parse_u(D)|/|Parse_t(D)|",
            "δ≜λτ⃗.|{t∈τ⃗|t.k∈𝔄}|÷|{t∈τ⃗|t.k≢ws}|",
            "⌈⌉≜λd.[≥¾↦◊⁺⁺,≥⅗↦◊⁺,_↦⊘]",
            "f≜λx.if x>0 then x else -x",
            "add≜λx y.x + y",
            "t≜λ.true",
            "∀u:User,r:Resource.access(u,r)⇒authorized(u,r)",
            "⊖(A,B)⇒aff[A,B]-=10·α",
            "⊢CAT:𝔽,𝔾,ε⊣ρ",
            "x≤1e-10",
            "Hebbian≜⟨def:⊕→+1;⊖→-10⟩",
            "δ∈(0,0.1]",
            "τ₂∈◊.τ₁≤τ₂",
            "Prec≜[λ∀∃:1,→⇒↔:2,.:10]",
            "Rule≜Premise∘'⇒'∘('≜'|'≔')",
        ] {
            accepts(text);
        }
    }

    #[test]
    fn rejects_text_that_is_not_notation() {
        rejects("invalid_syntax_here!!!", "'!'");
        rejects("all users are admins", "found 'users'");
        rejects("x∧", "expected an operand");
        rejects("x∧∨y", "expected an operand");
        rejects("f(x", "')'");
        rejects("f(x]", "')'");
        rejects("f(0,1]", "')'");
        rejects("x≜", "expected an operand");
        rejects("a,b", "found ','");
        rejects("s≜\"open", "unterminated");
        rejects("|x", "'|'");
        rejects("if x then y", "'else'");
        // Cyrillic letters that look like Latin ones.
        rejects("Т≜ℕ", "U+0422");
        rejects("pаssword≜ℕ", "U+0430");
    }

    #[test]
    fn statements_end_at_line_breaks_unless_an_operator_is_pending() {
        let source = "{x≡y\n⊕(A,B)⇒z\na→\nb\nc\n∧d; e}";
        let body = read_body(&format!("⟦Γ:Rules⟧{source}"), 0);
        let texts: Vec<_> = body.blocks[0]
            .statements
            .iter()
            .map(|s| s.text.as_str())
            .collect();
        assert_eq!(texts, ["x≡y", "⊕(A,B)⇒z", "a→\nb", "c\n∧d", "e"]);
    }

    #[test]
    fn comments_are_removed_but_their_signs_as_symbols_are_kept() {
        let source = "⟦Γ⟧{a ;; ≜ b\n≜ c // d\n{#,//}≡e}";
        let body = read_body(source, 0);
        let texts: Vec<_> = body.blocks[0]
            .statements
            .iter()
            .map(|s| s.text.as_str())
            .collect();
        assert_eq!(texts, ["a\n≜ c", "{#,//}≡e"]);
    }

    #[test]
    fn claims_are_told_from_definitions() {
        for (text, is_claim) in [
            ("a≜b", false),
            ("f(x,y)≔z", false),
            ("|𝔅|≜1", false),
            ("⊕≜+1", false),
            ("◊⁺⁺≜1", false),
            ("⊢ND∧CAT∧ΠΣ∧μ", false),
            ("h:ℕ→ℕ≜λx.x", false),
            ("a≜(b⊢c)", false),
            ("a≜b∧c", false),
            ("a≜b ⊢c", true),
            ("⊢P", true),
            ("⊢FALSE", true),
            ("a≜b≜c", true),
            ("a≜λx.x,b≜c", true),
            ("a≜λx.x,b:=c", true),
            ("a≜(b≜c)", true),
            ("a≜⟨b≜c,d≜e⟩", false),
            ("a≜let b≜c in b", false),
            ("Prec≜[¬:5,≡≜∈⊆:6]", false),
            ("beta≜(λx.a)(b)↦a[x:=b]", false),
            ("a≜λx.x,c≜₁d", true),
            ("a≜{(,x} ⊢c", true),
            ("a≜λx.{(,x},b≜c", true),
            ("v:ℝ^3≜w", false),
            ("(a:ℕ→ℕ,b)≜c", false),
            ("f(x:ℝ)^2≜x*x+1", true),
            ("f(x:ℕ)×y≜1", true),
            ("a≜⌈0≜1⌉", true),
            ("f(x) 0≜1", false),
            ("(0)≜1", true),
            ("x:0→1≜3", true),
            ("|0|≜1", true),
            ("f 0≜1", false),
            ("f(0)≜1", false),
            ("f(n+1)≜1", false),
            ("x[-1]≜1", false),
            ("f(x∈ℕ)≜x", false),
            ("S:𝒫(ℕ∪ℤ)≜1", false),
            ("f(0∈∅)≜⊤", true),
            ("(a∈b)≜⊤", true),
            ("(0≡1)≜⊤", true),
            ("x[0≡1]≜⊤", true),
            ("(a≜b)", true),
            ("0≡1", true),
            ("a≜b∘⟦Γ⟧{c}", true),
            ("a≜⟦Γ⟧≫⟦Λ⟧", false),
            ("0≜1", true),
            ("⊥", true),
            ("a≡b≜c", true),
            ("∀x∈ℕ:x≜1", true),
            ("⊢⊥", true),
            ("⊢false", true),
            ("⊢ND∧0≡1", true),
        ] {
            let body = read_body(&format!("⟦Ω⟧{{{text}}}"), 0);
            assert_eq!(body.blocks[0].errors, [], "{text}");
            assert_eq!(body.blocks[0].statements[0].is_claim, is_claim, "{text}");
        }
    }

    #[test]
    fn a_block_inside_a_statement_is_an_error() {
        for source in [
            "⟦Ω⟧{a≜(1+\n⟦Γ:B⟧{c})}",
            "⟦Ω⟧{a≜b∧\n⟦Γ:B⟧{c}}",
            "⟦Ε⟧ δ≜x∧\n⟦Γ:B⟧{c}",
        ] {
            let errors = read_body(source, 0).errors;
            assert!(
                errors
                    .iter()
                    .any(|e| e.message.contains("inside a statement")),
                "{source}"
            );
        }
        assert_eq!(read_body("⟦Ω⟧{Doc≜⟦Ω⟧≫⟦Γ⟧}", 0).errors, []);
    }

    #[test]
    fn an_error_costs_one_statement() {
        let source = "⟦Γ:Rules⟧{\n  a≡b\n  not a rule\n  f(x,\n  c≡d)\n  g(]\n  e≡f\n}\n⟦Ε⟧⟨δ≜0.8⟩";
        let body = read_body(source, 0);
        assert_eq!(body.blocks.len(), 2);
        let rules = &body.blocks[0];
        assert_eq!(rules.errors.len(), 2, "{:?}", rules.errors);
        let texts: Vec<_> = rules.statements.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["a≡b", "f(x,\n  c≡d)", "e≡f"]);
        assert!(body.blocks[1].errors.is_empty());
    }

    #[test]
    fn hostile_text_is_read_in_bounded_time_and_depth() {
        for text in [
            "(".repeat(50_000),
            "|".repeat(50_000),
            "¬".repeat(50_000),
            "if ".repeat(50_000),
            "⟦".repeat(50_000),
            ")\n".repeat(50_000),
            format!("⟦Θ⟧{{{}}}", "π:a;".repeat(50_000)),
            "²".repeat(50_000),
            "f(\n".repeat(20_000),
        ] {
            let start = std::time::Instant::now();
            read_body(&text, 0);
            read_body(&format!("⟦Γ:Rules⟧{{{text}"), 0);
            assert!(start.elapsed().as_secs() < 5, "{}", &text[..3]);
        }
    }
}
