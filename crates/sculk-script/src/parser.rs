use crate::addon::{Group, Registry};
use crate::standard::Op;
use crate::{
    ast::*,
    lexer::{self, Kind, Line, Piece, Token},
    Category, Diagnostics, Span,
};
fn word(t: &Token, s: &str) -> bool {
    matches!(&t.kind,Kind::Word(w) if w==s)
}
fn colon(t: &Token) -> bool {
    matches!(t.kind, Kind::Colon)
}
fn words(t: &[Token], names: &[&str]) -> bool {
    t.len() == names.len() && t.iter().zip(names).all(|(t, s)| word(t, s))
}
fn phrase(tokens: &[Token], names: &str) -> Option<usize> {
    let mut count = 0;
    for name in names.split_whitespace() {
        if !tokens.get(count).is_some_and(|token| word(token, name)) {
            return None;
        }
        count += 1;
    }
    Some(count)
}
fn fail<T>(d: &mut Diagnostics<'_>, span: Span, msg: &'static str) -> Option<T> {
    d.push(span, Category::Syntax, msg);
    None
}
fn string(t: &Token, d: &mut Diagnostics<'_>) -> Option<String> {
    if let Kind::String(parts) = &t.kind {
        let mut s = String::new();
        for p in parts {
            if let Piece::Text(text) = p {
                s.push_str(text);
            } else {
                return fail(
                    d,
                    t.span,
                    "configuration strings cannot contain interpolation",
                );
            }
        }
        Some(s)
    } else {
        fail(d, t.span, "expected a quoted string")
    }
}
fn strings(t: &[Token], d: &mut Diagnostics<'_>, fallback: Span) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for (i, token) in t.iter().enumerate() {
        if i % 2 == 0 {
            out.push(string(token, d)?);
        } else if !matches!(token.kind, Kind::Comma) {
            return fail(d, token.span, "expected comma-separated strings");
        }
    }
    if t.is_empty() || t.len().is_multiple_of(2) {
        return fail(
            d,
            t.first().map(|t| t.span).unwrap_or(fallback),
            "expected a nonempty string list",
        );
    }
    Some(out)
}
fn names(t: &[Token], d: &mut Diagnostics<'_>, fallback: Span) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for (i, token) in t.iter().enumerate() {
        if i % 2 == 0 {
            if let Kind::Word(s) = &token.kind {
                out.push(s.clone());
            } else {
                return fail(d, token.span, "expected an alias name");
            }
        } else if !matches!(token.kind, Kind::Comma) {
            return fail(d, token.span, "expected comma-separated aliases");
        }
    }
    if t.is_empty() || t.len().is_multiple_of(2) {
        return fail(
            d,
            t.first().map(|t| t.span).unwrap_or(fallback),
            "expected a nonempty alias list",
        );
    }
    Some(out)
}
pub fn parse(lines: &[Line], d: &mut Diagnostics<'_>, registry: &Registry) -> Script {
    let mut p = Parser {
        lines,
        index: 0,
        d,
        registry,
    };
    let mut script = Script::default();
    let mut options_seen = false;
    while p.index < lines.len() {
        let line = &lines[p.index];
        let t = &line.tokens;
        let span = line.span;
        if line.indent != 0 {
            p.d.push(
                span,
                Category::Syntax,
                "top-level declaration must be unindented",
            );
            p.index += 1;
            continue;
        }
        if t.len() == 2 && word(&t[0], "options") && colon(&t[1]) {
            if options_seen || !script.declarations.is_empty() {
                p.d.push(
                    span,
                    Category::Syntax,
                    "one options block may precede all handlers",
                );
            }
            options_seen = true;
            p.index += 1;
            let begin = p.index;
            while p.index < lines.len() && lines[p.index].indent > 0 {
                let l = &lines[p.index];
                let t = &l.tokens;
                if l.indent == 4 && t.len() >= 3 && word(&t[0], "prefixes") && colon(&t[1]) {
                    if script.prefixes.is_some() {
                        p.d.push(l.span, Category::Command, "duplicate global prefixes");
                    }
                    if let Some(values) = strings(&t[2..], p.d, l.span) {
                        script.prefixes = Some(values);
                    }
                } else if let [Token {
                    kind: Kind::Word(name),
                    ..
                }, separator, value] = t.as_slice()
                {
                    if l.indent != 4 || !colon(separator) || !crate::standard::valid_constant(name)
                    {
                        p.d.push(
                            l.span,
                            Category::Syntax,
                            "expected a named option and one literal value",
                        );
                    } else {
                        let value = match &value.kind {
                            Kind::Integer(n) => Some(Value::Integer(*n)),
                            Kind::Word(word) if word == "true" || word == "false" => {
                                Some(Value::Boolean(word == "true"))
                            }
                            Kind::String(_) => {
                                string(value, p.d).map(|text| Value::String(text.into()))
                            }
                            _ => fail(
                                p.d,
                                value.span,
                                "option values must be plain text, integers or booleans",
                            ),
                        };
                        if let Some(value) = value {
                            if script.constants.len() >= 64
                                || script.constants.insert(name.clone(), value).is_some()
                            {
                                p.d.push(
                                    l.span,
                                    Category::Scope,
                                    "duplicate option or file option limit exceeded",
                                );
                            }
                        }
                    }
                } else {
                    p.d.push(
                        l.span,
                        Category::Syntax,
                        "expected a named option and one literal value",
                    );
                }
                p.index += 1;
            }
            if begin == p.index {
                p.d.push(span, Category::Syntax, "options requires an indented body");
            }
            continue;
        }
        let header = if t.last().is_some_and(colon) && t.len() >= 2 {
            let first = usize::from(word(&t[0], "on"));
            Some(&t[first..t.len() - 1])
        } else {
            None
        };
        let builtin = header.and_then(|header| {
            let words = header
                .iter()
                .map(|token| match &token.kind {
                    Kind::Word(word) => Some(word.as_str()),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()?;
            crate::standard::event_kind(&words)
                .filter(|_| word(&t[0], "on") || words.first().is_some_and(|word| !word.is_ascii()))
        });
        let result = if let Some(header) = header.filter(|_| builtin.is_some() || word(&t[0], "on"))
        {
            let matched = p
                .registry
                .resolve(header, Group::Event)
                .filter(|m| m.consumed == header.len());
            let addon = matched.as_ref().filter(|_| builtin.is_none()).map(|m| m.id);
            let kind = builtin.or_else(|| {
                addon.and_then(|id| match p.registry.entry(id).kind {
                    crate::addon::SyntaxKind::Event(kind) => Some(kind),
                    _ => None,
                })
            });
            p.index += 1;
            let body = p.block(4, 1);
            if let Some(kind) = kind {
                Some(Declaration::Event {
                    kind,
                    body,
                    span,
                    addon,
                })
            } else {
                p.d.push(
                    span,
                    Category::Unsupported,
                    "unsupported event; see the implemented syntax catalog",
                );
                None
            }
        } else if word(&t[0], "command") {
            p.command()
        } else if word(&t[0], "function") {
            p.function()
        } else {
            p.d.push(
                span,
                Category::Syntax,
                "expected options, an event, a command or a function",
            );
            p.index += 1;
            None
        };
        if let Some(decl) = result {
            script.declarations.push(decl);
        }
        while p.index < lines.len() && lines[p.index].indent > 0 {
            p.d.push(
                lines[p.index].span,
                Category::Syntax,
                "unexpected indentation",
            );
            p.index += 1;
        }
    }
    script
}
fn scalar_type(token: &Token, d: &mut Diagnostics<'_>) -> Option<Type> {
    if let Kind::Word(name) = &token.kind {
        if let Some(ty) = Type::named(name) {
            return Some(ty);
        }
    }
    d.push(
        token.span,
        Category::Type,
        "expected a scalar, list or map type",
    );
    None
}

struct Parser<'a, 'b, 'c> {
    lines: &'a [Line],
    registry: &'a Registry,
    index: usize,
    d: &'b mut Diagnostics<'c>,
}
impl Parser<'_, '_, '_> {
    fn function(&mut self) -> Option<Declaration> {
        let line = &self.lines[self.index];
        self.index += 1;
        let span = line.span;
        let tokens = &line.tokens;
        let [_, Token {
            kind: Kind::Word(name),
            ..
        }, Token {
            kind: Kind::Open, ..
        }, tail @ ..] = tokens.as_slice()
        else {
            return fail(
                self.d,
                span,
                "expected function name followed by typed parameters",
            );
        };
        let Some(end) = tail
            .iter()
            .position(|token| matches!(token.kind, Kind::Close))
        else {
            return fail(
                self.d,
                span,
                "expected closing parenthesis in function declaration",
            );
        };
        let mut parameters = Vec::new();
        for (index, parameter) in tail[..end].chunks(4).enumerate() {
            let [Token {
                kind: Kind::Word(parameter_name),
                ..
            }, separator, ty, rest @ ..] = parameter
            else {
                return fail(self.d, span, "expected parameter name and type");
            };
            if !colon(separator)
                || (index * 4 + 3 == end && !rest.is_empty())
                || (index * 4 + 3 != end
                    && !matches!(
                        rest,
                        [Token {
                            kind: Kind::Comma,
                            ..
                        }]
                    ))
                || index * 4 + 4 == end
            {
                return fail(self.d, span, "expected comma-separated typed parameters");
            }
            if parameters.len() >= self.d.limits.locals.min(16) {
                self.d
                    .push(span, Category::Limit, "function parameter limit exceeded");
                return None;
            }
            parameters.push((parameter_name.clone(), scalar_type(ty, self.d)?));
        }
        let result = match &tail[end + 1..] {
            [last] if colon(last) => None,
            [dash, Token {
                kind: Kind::Right, ..
            }, ty, last]
                if word(dash, "-") && colon(last) =>
            {
                if word(ty, "void") {
                    None
                } else {
                    Some(scalar_type(ty, self.d)?)
                }
            }
            _ => return fail(self.d, span, "expected function return type or colon"),
        };
        let body = self.block(4, 1);
        Some(Declaration::Function {
            name: name.clone(),
            parameters,
            result,
            body,
            span,
        })
    }

    fn command(&mut self) -> Option<Declaration> {
        let line = &self.lines[self.index];
        let t = &line.tokens;
        let span = line.span;
        self.index += 1;
        if !t.last().is_some_and(colon) {
            return fail(self.d, span, "command header must end with a colon");
        }
        let mut i = 1;
        let mut prefix = String::new();
        while i < t.len() - 1 {
            match t[i].kind {
                Kind::Symbol(ch) => prefix.push(ch),
                Kind::Right => prefix.push('>'),
                _ => break,
            }
            i += 1;
        }
        let Some(Token {
            kind: Kind::Word(name),
            ..
        }) = t.get(i)
        else {
            return fail(
                self.d,
                span,
                "expected a command name after its optional prefix",
            );
        };
        i += 1;
        let name = name.clone();
        let mut arguments = Vec::new();
        while i < t.len() - 1 {
            let end = t[i..t.len() - 1]
                .iter()
                .position(|token| matches!(token.kind, Kind::Right));
            let Some(end) = end.map(|offset| i + offset) else {
                return fail(self.d, t[i].span, "expected an argument enclosed in < >");
            };
            if !matches!(t[i].kind, Kind::Left) {
                return fail(self.d, t[i].span, "expected an argument enclosed in < >");
            }
            arguments.push(argument(&t[i + 1..end], t[i].span, self.d)?);
            i = end + 1;
        }
        let mut prefixes = None;
        let mut aliases = None;
        let mut permissions = None;
        let mut cooldown_ms = None;
        let mut description = None;
        let mut usage = None;
        let mut hidden = None;
        let mut body = None;
        while self.index < self.lines.len() && self.lines[self.index].indent > 0 {
            let line = &self.lines[self.index];
            let t = &line.tokens;
            self.index += 1;
            if line.indent != 4 || t.len() < 2 || !colon(&t[1]) {
                self.d.push(
                    line.span,
                    Category::Syntax,
                    "command properties use four spaces and a colon",
                );
                continue;
            }
            if word(&t[0], "trigger") && t.len() == 2 {
                if body.is_some() {
                    self.d
                        .push(line.span, Category::Command, "duplicate trigger block");
                }
                body = Some(self.block(8, 1));
            } else if word(&t[0], "prefixes") {
                if prefixes.is_some() {
                    self.d
                        .push(line.span, Category::Command, "duplicate command prefixes");
                }
                prefixes = strings(&t[2..], self.d, line.span);
            } else if word(&t[0], "aliases") {
                if aliases.is_some() {
                    self.d
                        .push(line.span, Category::Command, "duplicate aliases");
                }
                aliases = names(&t[2..], self.d, line.span);
            } else if word(&t[0], "permissions") {
                if permissions.is_some() {
                    self.d
                        .push(line.span, Category::Command, "duplicate permissions");
                }
                permissions = strings(&t[2..], self.d, line.span);
            } else if word(&t[0], "description") || word(&t[0], "usage") {
                let target = if word(&t[0], "description") {
                    &mut description
                } else {
                    &mut usage
                };
                let mut fields = strings(&t[2..], self.d, line.span).unwrap_or_default();
                match fields.pop() {
                    Some(value)
                        if fields.is_empty()
                            && target.is_none()
                            && value.len() <= 256
                            && !value.chars().any(char::is_control) =>
                    {
                        *target = Some(value)
                    }
                    _ => self.d.push(
                        line.span,
                        Category::Command,
                        "expected one bounded static description or usage string",
                    ),
                }
            } else if word(&t[0], "hidden") {
                match &t[2..] {
                    [token]
                        if hidden.is_none() && (word(token, "true") || word(token, "false")) =>
                    {
                        hidden = Some(word(token, "true"))
                    }
                    _ => self.d.push(
                        line.span,
                        Category::Command,
                        "expected one boolean help-visibility value",
                    ),
                }
            } else if word(&t[0], "cooldown") {
                let duration = match &t[2..] {
                    [Token {
                        kind: Kind::Integer(value),
                        ..
                    }, Token {
                        kind: Kind::Word(unit),
                        ..
                    }] => duration_unit(unit)
                        .and_then(|unit| value.checked_mul(unit))
                        .and_then(|ms| u64::try_from(ms).ok())
                        .filter(|ms| (1..=86_400_000).contains(ms)),
                    _ => None,
                };
                if cooldown_ms.is_some() || duration.is_none() {
                    self.d.push(
                        line.span,
                        Category::Command,
                        "expected one cooldown between 1 millisecond and 1 day",
                    );
                }
                cooldown_ms = duration;
            } else {
                self.d.push(
                    line.span,
                    Category::Unsupported,
                    "unsupported command property; use prefixes, aliases, permissions or trigger",
                );
            }
        }
        let Some(body) = body else {
            return fail(self.d, span, "command requires a trigger: block");
        };
        Some(Declaration::Command {
            name,
            explicit: if prefix.is_empty() {
                None
            } else {
                Some(prefix)
            },
            arguments,
            prefixes,
            aliases: aliases.unwrap_or_default(),
            permissions: permissions.unwrap_or_default(),
            cooldown_ms,
            description,
            usage,
            hidden: hidden.unwrap_or(false),
            body,
            span,
        })
    }
    fn block(&mut self, indent: usize, depth: usize) -> Vec<Statement> {
        let mut body = Vec::new();
        let start = self.index;
        if depth > self.d.limits.depth {
            if let Some(l) = self.lines.get(self.index) {
                self.d.push(
                    l.span,
                    Category::Limit,
                    "maximum block nesting depth exceeded",
                );
            }
            while self.index < self.lines.len() && self.lines[self.index].indent >= indent {
                self.index += 1;
            }
            return body;
        }
        while self.index < self.lines.len() && self.lines[self.index].indent >= indent {
            let line = &self.lines[self.index];
            let span = line.span;
            let t = &line.tokens;
            self.index += 1;
            if line.indent != indent {
                self.d.push(
                    span,
                    Category::Syntax,
                    "unexpected indentation; blocks add four spaces",
                );
                continue;
            }
            let global = match t.last().map(|token| &token.kind) {
                Some(Kind::Global(name)) => Some(name),
                _ => None,
            };
            let kind = if word(&t[0], "if") && t.last().is_some_and(colon) {
                self.conditional(&t[1..t.len() - 1], indent, depth, span)
            } else if t.len() == 4 && word(&t[0], "메시지가") && word(&t[2], "이면") && colon(&t[3])
            {
                let comparison = [
                    Token {
                        kind: Kind::Word("message".into()),
                        span: t[0].span,
                    },
                    Token {
                        kind: Kind::Word("is".into()),
                        span: t[2].span,
                    },
                    t[1].clone(),
                ];
                self.conditional(&comparison, indent, depth, span)
            } else if word(&t[0], "repeat")
                && t.len() >= 4
                && word(&t[t.len() - 2], "times")
                && t.last().is_some_and(colon)
            {
                let count = expression(&t[1..t.len() - 2], self.d, 1, span, self.registry);
                let body = self.block(indent + 4, depth + 1);
                count.map(|count| StatementKind::Repeat(count, body))
            } else if word(&t[0], "loop") && t.last().is_some_and(colon) {
                let collection = expression(&t[1..t.len() - 1], self.d, 1, span, self.registry);
                let body = self.block(indent + 4, depth + 1);
                collection.map(|collection| StatementKind::Loop(collection, body))
            } else if word(&t[0], "while") && t.last().is_some_and(colon) {
                let condition = expression(&t[1..t.len() - 1], self.d, 1, span, self.registry);
                let body = self.block(indent + 4, depth + 1);
                condition.map(|condition| StatementKind::While(condition, body))
            } else if word(&t[0], "return") {
                if t.len() == 1 {
                    Some(StatementKind::Return(None))
                } else {
                    expression(&t[1..], self.d, 1, span, self.registry)
                        .map(|result| StatementKind::Return(Some(result)))
                }
            } else if word(&t[0], "call") {
                expression(&t[1..], self.d, 1, span, self.registry).map(StatementKind::Call)
            } else if word(&t[0], "reply") {
                if t.get(1).is_some_and(|token| word(token, "to")) {
                    let separator = t.iter().position(|token| word(token, "with"));
                    match separator {
                        Some(index) if index > 2 => {
                            expression(&t[2..index], self.d, 1, span, self.registry)
                                .zip(expression(&t[index + 1..], self.d, 1, span, self.registry))
                                .map(|(target, text)| StatementKind::Quote(target, text))
                        }
                        _ => fail(self.d, span, "quoted replies require a target and with"),
                    }
                } else {
                    expression(&t[1..], self.d, 1, span, self.registry).map(StatementKind::Reply)
                }
            } else if t.len() == 3
                && matches!(t[0].kind, Kind::String(_))
                && words(&t[1..], &["라고", "답장"])
            {
                expression(&t[..1], self.d, 1, span, self.registry).map(StatementKind::Reply)
            } else if word(&t[0], "send") {
                match t.iter().rposition(|token| word(token, "to")) {
                    Some(index) if index > 1 => {
                        let target = &t[index + 1..];
                        let room = if words(target, &["event-room"]) {
                            Some(Expr {
                                kind: ExprKind::Standard(Op::CurrentRoom, Vec::new()),
                                span,
                            })
                        } else {
                            expression(target, self.d, 1, span, self.registry)
                        };
                        expression(&t[1..index], self.d, 1, span, self.registry)
                            .zip(room)
                            .map(|(content, room)| StatementKind::Send(content, room))
                    }
                    _ => fail(
                        self.d,
                        span,
                        "send requires a typed message or text and to a room",
                    ),
                }
            } else if word(&t[0], "append") && t.len() >= 4 && word(&t[t.len() - 2], "to") {
                if let Kind::Local(name) = &t[t.len() - 1].kind {
                    expression(&t[1..t.len() - 2], self.d, 1, span, self.registry).map(|part| {
                        let local = Expr {
                            kind: ExprKind::Local(name.clone()),
                            span,
                        };
                        StatementKind::Set(
                            name.clone(),
                            Expr {
                                kind: ExprKind::Standard(Op::WithPart, vec![local, part]),
                                span,
                            },
                        )
                    })
                } else {
                    fail(
                        self.d,
                        span,
                        "append requires a local string or message builder",
                    )
                }
            } else if word(&t[0], "set") && t.len() >= 4 && word(&t[2], "to") {
                let value = expression(&t[3..], self.d, 1, span, self.registry);
                match &t[1].kind {
                    Kind::Local(name) => value.map(|e| StatementKind::Set(name.clone(), e)),
                    Kind::Global(name) => {
                        value.map(|e| StatementKind::UpdateGlobal(name.clone(), e, false))
                    }
                    Kind::State(name, ty) => {
                        value.map(|expr| StatementKind::SetState(name.clone(), *ty, expr))
                    }
                    _ => fail(
                        self.d,
                        span,
                        "set requires a local variable or global counter",
                    ),
                }
            } else if word(&t[0], "kick") && self.registry.resolve(t, Group::Effect).is_none() {
                self.warning_target(&t[1..], span).map(StatementKind::Kick)
            } else if word(&t[0], "warn") && self.registry.resolve(t, Group::Effect).is_none() {
                self.warning_target(&t[1..], span).map(|member| {
                    StatementKind::Warning(
                        member,
                        Some(Expr {
                            kind: ExprKind::Literal(Value::Integer(1)),
                            span,
                        }),
                    )
                })
            } else if words(t.get(..3).unwrap_or_default(), &["clear", "warnings", "of"]) {
                self.warning_target(&t[3..], span)
                    .map(|member| StatementKind::Warning(member, None))
            } else if word(&t[0], "add")
                && t.windows(3)
                    .any(|tokens| words(tokens, &["to", "warnings", "of"]))
            {
                let separator = t
                    .windows(3)
                    .position(|tokens| words(tokens, &["to", "warnings", "of"]))
                    .unwrap();
                self.warning_target(&t[separator + 3..], span)
                    .zip(expression(&t[1..separator], self.d, 1, span, self.registry))
                    .map(|(member, amount)| StatementKind::Warning(member, Some(amount)))
            } else if word(&t[0], "add")
                && t.len() >= 4
                && word(&t[t.len() - 2], "to")
                && global.is_some()
            {
                expression(&t[1..t.len() - 2], self.d, 1, span, self.registry)
                    .zip(global)
                    .map(|(value, name)| StatementKind::UpdateGlobal(name.clone(), value, true))
            } else if word(&t[0], "delete")
                && t.len() == 2
                && matches!(t[1].kind, Kind::Global(_) | Kind::State(..))
            {
                match &t[1].kind {
                    Kind::Global(name) => Some(StatementKind::DeleteGlobal(name.clone())),
                    Kind::State(name, ty) => Some(StatementKind::DeleteState(name.clone(), *ty)),
                    _ => fail(
                        self.d,
                        span,
                        "delete requires a global counter or a state variable",
                    ),
                }
            } else if ["hide", "delete", "unban"]
                .iter()
                .any(|keyword| word(&t[0], keyword))
                && self.registry.resolve(t, Group::Effect).is_none()
            {
                let mode = if word(&t[0], "hide") {
                    ModerationKind::Hide
                } else if word(&t[0], "delete") {
                    ModerationKind::Delete
                } else {
                    ModerationKind::Unban
                };
                expression(&t[1..], self.d, 1, span, self.registry)
                    .map(|target| StatementKind::Moderate(mode, target))
            } else if t.len() == 6 && words(&t[..5], &["read", "native", "ban", "list", "into"]) {
                match &t[5].kind {
                    Kind::Local(name) => Some(StatementKind::ReadBans(name.clone())),
                    _ => fail(
                        self.d,
                        span,
                        "native ban list requires a local integer-list variable",
                    ),
                }
            } else if word(&t[0], "wait") && self.registry.resolve(t, Group::Effect).is_none() {
                let end = if t.len() >= 3 && word(&t[t.len() - 1], "milliseconds") {
                    t.len() - 1
                } else {
                    t.len()
                };
                expression(&t[1..end], self.d, 1, span, self.registry).map(StatementKind::Wait)
            } else if word(&t[0], "log") && self.registry.resolve(t, Group::Effect).is_none() {
                let (level, offset) = t
                    .get(1)
                    .and_then(|token| {
                        ["debug", "info", "warning", "error"]
                            .into_iter()
                            .find(|level| word(token, level))
                    })
                    .map_or(("info", 1), |level| (level, 2));
                expression(&t[offset..], self.d, 1, span, self.registry)
                    .map(|expr| StatementKind::Log(level, expr))
            } else if t.len() == 1 && word(&t[0], "stop") {
                Some(StatementKind::Stop)
            } else if t.len() == 1 && word(&t[0], "break") {
                Some(StatementKind::Break)
            } else if t.len() == 1 && word(&t[0], "continue") {
                Some(StatementKind::Continue)
            } else if let Some(matched) = self.registry.resolve(t, Group::Effect) {
                if matched.consumed != t.len() {
                    self.d.push(
                        t[matched.consumed].span,
                        Category::Syntax,
                        "unexpected tokens after addon effect",
                    );
                    None
                } else {
                    let arguments = matched
                        .arguments
                        .iter()
                        .map(|r| {
                            expression(&t[r.clone()], self.d, 1, t[r.start].span, self.registry)
                        })
                        .collect::<Option<Vec<_>>>();
                    arguments.map(|args| StatementKind::Addon(matched.id, args))
                }
            } else {
                self.d.push(
                    span,
                    Category::Unsupported,
                    "unknown statement; use reply, send, set, stop or if (did you mean reply?)",
                );
                None
            };
            if let Some(kind) = kind {
                body.push(Statement { kind, span });
            }
        }
        if self.index == start {
            self.d.push(
                self.lines
                    .get(start.saturating_sub(1))
                    .map(|l| l.span)
                    .unwrap_or_default(),
                Category::Syntax,
                "expected a nonempty indented block",
            );
        }
        body
    }

    fn warning_target(&mut self, tokens: &[Token], span: Span) -> Option<Expr> {
        if words(tokens, &["sender"]) {
            Some(Expr {
                kind: ExprKind::Standard(Op::SenderMember, Vec::new()),
                span,
            })
        } else {
            expression(tokens, self.d, 1, span, self.registry)
        }
    }

    fn conditional(
        &mut self,
        tokens: &[Token],
        indent: usize,
        depth: usize,
        span: Span,
    ) -> Option<StatementKind> {
        if depth > self.d.limits.depth {
            self.d.push(
                span,
                Category::Limit,
                "maximum conditional nesting depth exceeded",
            );
            return None;
        }
        let condition = expression(tokens, self.d, 1, span, self.registry);
        let yes = self.block(indent + 4, depth + 1);
        let mut no = Vec::new();
        if let Some(line) = self.lines.get(self.index) {
            let tail = &line.tokens;
            if line.indent == indent && word(&tail[0], "else") && tail.last().is_some_and(colon) {
                if tail.len() == 2 {
                    self.index += 1;
                    no = self.block(indent + 4, depth + 1);
                } else if tail.len() >= 4 && word(&tail[1], "if") {
                    self.index += 1;
                    let span = line.span;
                    if let Some(kind) =
                        self.conditional(&tail[2..tail.len() - 1], indent, depth + 1, span)
                    {
                        no.push(Statement { kind, span });
                    }
                }
            }
        }
        condition.map(|condition| StatementKind::If(condition, yes, no))
    }
}

fn argument(tokens: &[Token], span: Span, d: &mut Diagnostics<'_>) -> Option<ArgumentSpec> {
    let [Token {
        kind: Kind::Word(name),
        ..
    }, rest @ ..] = tokens
    else {
        return fail(d, span, "expected a positional argument name");
    };
    let (kind, default, default_sender) = match rest {
        [] => (ArgumentKind::Text, None, false),
        [separator, Token {
            kind: Kind::Word(ty),
            ..
        }, tail @ ..]
            if colon(separator) =>
        {
            let mut kind = match ty.as_str() {
                "text" | "string" => ArgumentKind::Text,
                "remaining-text" => ArgumentKind::RemainingText,
                "integer" => ArgumentKind::Integer,
                "boolean" => ArgumentKind::Boolean,
                "duration" => ArgumentKind::Duration,
                "room" => ArgumentKind::Room,
                "member" => ArgumentKind::Member,
                "message" => ArgumentKind::Message,
                "room-member" => ArgumentKind::ScopedMember,
                "user-id" => ArgumentKind::UserId,
                "room-id" => ArgumentKind::RoomId,
                "message-id" => ArgumentKind::MessageId,
                "timestamp" => ArgumentKind::Timestamp,
                "duration-value" => ArgumentKind::DurationValue,
                _ => return fail(d, span, "unknown command argument type"),
            };
            let mut default_sender = false;
            let default = match tail {
                [] => None,
                [equals, value] if matches!(equals.kind, Kind::Symbol('=')) => {
                    if word(value, "sender")
                        && matches!(kind, ArgumentKind::Member | ArgumentKind::ScopedMember)
                    {
                        kind = ArgumentKind::ScopedMember;
                        default_sender = true;
                        None
                    } else {
                        Some(match (&value.kind, kind) {
                            (Kind::String(_), ArgumentKind::Text | ArgumentKind::RemainingText) => {
                                Value::String(string(value, d)?.into())
                            }
                            (Kind::Integer(value), ArgumentKind::Integer) => Value::Integer(*value),
                            _ if kind == ArgumentKind::Boolean && word(value, "true") => {
                                Value::Boolean(true)
                            }
                            _ if kind == ArgumentKind::Boolean && word(value, "false") => {
                                Value::Boolean(false)
                            }
                            _ => {
                                return fail(
                                    d,
                                    span,
                                    "expected a literal text, integer or boolean default",
                                )
                            }
                        })
                    }
                }
                _ => return fail(d, span, "expected <name: type> or <name: type = literal>"),
            };
            (kind, default, default_sender)
        }
        _ => return fail(d, span, "expected <name> or <name: type>"),
    };
    Some(ArgumentSpec {
        name: name.clone(),
        kind,
        default,
        default_sender,
    })
}
pub fn expression(
    tokens: &[Token],
    d: &mut Diagnostics<'_>,
    depth: usize,
    fallback: Span,
    registry: &Registry,
) -> Option<Expr> {
    if tokens.is_empty() {
        return fail(d, fallback, "expected an expression");
    }
    let mut p = Expression {
        tokens,
        index: 0,
        d,
        registry,
    };
    let e = p.or(depth)?;
    if p.index != tokens.len() {
        return fail(p.d, tokens[p.index].span, "unexpected tokens in expression");
    }
    Some(e)
}
struct Expression<'a, 'b, 'c> {
    tokens: &'a [Token],
    registry: &'a Registry,
    index: usize,
    d: &'b mut Diagnostics<'c>,
}
impl Expression<'_, '_, '_> {
    fn or(&mut self, depth: usize) -> Option<Expr> {
        let mut left = self.and(depth)?;
        let mut count = depth;
        while self.tokens.get(self.index).is_some_and(|t| word(t, "or")) {
            self.index += 1;
            count += 1;
            if count > self.d.limits.depth {
                return fail(
                    self.d,
                    left.span,
                    "boolean expression nesting limit exceeded",
                );
            }
            let span = left.span;
            left = Expr {
                kind: ExprKind::Or(Box::new(left), Box::new(self.and(depth)?)),
                span,
            };
        }
        Some(left)
    }
    fn and(&mut self, depth: usize) -> Option<Expr> {
        let mut left = self.negation(depth)?;
        let mut count = depth;
        while self.tokens.get(self.index).is_some_and(|t| word(t, "and")) {
            self.index += 1;
            count += 1;
            if count > self.d.limits.depth {
                return fail(
                    self.d,
                    left.span,
                    "boolean expression nesting limit exceeded",
                );
            }
            let span = left.span;
            left = Expr {
                kind: ExprKind::And(Box::new(left), Box::new(self.negation(depth)?)),
                span,
            };
        }
        Some(left)
    }
    fn negation(&mut self, depth: usize) -> Option<Expr> {
        if let Some(token) = self
            .tokens
            .get(self.index)
            .filter(|token| word(token, "not") && !self.registry.has_head(token, Group::Expression))
        {
            let span = token.span;
            if depth >= self.d.limits.depth {
                return fail(self.d, span, "expression depth limit exceeded");
            }
            self.index += 1;
            let value = Box::new(self.negation(depth + 1)?);
            return Some(Expr {
                kind: ExprKind::Not(value),
                span,
            });
        }
        self.compare(depth)
    }

    fn compare(&mut self, depth: usize) -> Option<Expr> {
        let left = self.arithmetic(depth, false)?;
        let tail = &self.tokens[self.index..];
        if phrase(tail, "matches").is_some() {
            self.index += 1;
            let span = left.span;
            let right = self.atom(depth + 1)?;
            return Some(Expr {
                kind: ExprKind::Standard(Op::RegexMatch, vec![left, right]),
                span,
            });
        }
        let predicates = [
            ("is not available", Op::Available, true),
            ("is available", Op::Available, false),
            ("is not empty", Op::Empty, true),
            ("is empty", Op::Empty, false),
            ("is a text message", Op::IsText, false),
            ("is an image", Op::IsImage, false),
            ("is a video", Op::IsVideo, false),
            ("is a file", Op::IsFile, false),
            ("is a quoted reply", Op::IsReply, false),
            ("is complete", Op::Complete, false),
            ("has attachments", Op::HasAttachments, false),
            ("contains a mention", Op::HasMention, false),
        ];
        if let Some((width, op, negated)) = predicates
            .into_iter()
            .find_map(|(name, op, negated)| phrase(tail, name).map(|width| (width, op, negated)))
        {
            self.index += width;
            let span = left.span;
            let predicate = Expr {
                kind: ExprKind::Standard(op, vec![left]),
                span,
            };
            return Some(if negated {
                Expr {
                    kind: ExprKind::Not(Box::new(predicate)),
                    span,
                }
            } else {
                predicate
            });
        }
        if self.tokens.get(self.index).is_some_and(|t| word(t, "is")) {
            self.index += 1;
            let neg = self.tokens.get(self.index).is_some_and(|t| word(t, "not"));
            self.index += usize::from(neg);
            let span = left.span;
            return Some(Expr {
                kind: ExprKind::Equal(
                    Box::new(left),
                    Box::new(self.arithmetic(depth, false)?),
                    neg,
                ),
                span,
            });
        }
        let operator = match &self.tokens.get(self.index..).unwrap_or_default() {
            [Token {
                kind: Kind::Left, ..
            }, Token {
                kind: Kind::Symbol('='),
                ..
            }, ..] => Some((Binary::LessEqual, 2)),
            [Token {
                kind: Kind::Right, ..
            }, Token {
                kind: Kind::Symbol('='),
                ..
            }, ..] => Some((Binary::GreaterEqual, 2)),
            [Token {
                kind: Kind::Left, ..
            }, ..] => Some((Binary::Less, 1)),
            [Token {
                kind: Kind::Right, ..
            }, ..] => Some((Binary::Greater, 1)),
            [first, ..] if word(first, "contains") => Some((Binary::Contains, 1)),
            [first, second, ..] if word(second, "with") && word(first, "starts") => {
                Some((Binary::StartsWith, 2))
            }
            [first, second, ..] if word(second, "with") && word(first, "ends") => {
                Some((Binary::EndsWith, 2))
            }
            _ => None,
        };
        let Some((operator, width)) = operator else {
            return Some(left);
        };
        self.index += width;
        let span = left.span;
        let right = self.arithmetic(depth, false)?;
        Some(Expr {
            kind: ExprKind::Binary(operator, Box::new(left), Box::new(right)),
            span,
        })
    }

    fn arithmetic(&mut self, depth: usize, product: bool) -> Option<Expr> {
        let mut left = if product {
            self.atom(depth)?
        } else {
            self.arithmetic(depth, true)?
        };
        let mut count = depth;
        while let Some(token) = self.tokens.get(self.index) {
            let operator = match (&token.kind, product) {
                (Kind::Symbol('+'), false) => Binary::Add,
                (Kind::Word(value), false) if value == "-" => Binary::Subtract,
                (Kind::Symbol('*'), true) => Binary::Multiply,
                (Kind::Symbol('/'), true) => Binary::Divide,
                (Kind::Word(value), true) if value == "mod" => Binary::Remainder,
                _ => break,
            };
            count += 1;
            if count > self.d.limits.depth {
                return fail(self.d, left.span, "arithmetic nesting limit exceeded");
            }
            self.index += 1;
            let right = if product {
                self.atom(depth)?
            } else {
                self.arithmetic(depth, true)?
            };
            let span = left.span;
            left = Expr {
                kind: ExprKind::Binary(operator, Box::new(left), Box::new(right)),
                span,
            };
        }
        Some(left)
    }

    fn call(&mut self, name: &str, depth: usize, span: Span) -> Option<ExprKind> {
        self.index += 1;
        let mut arguments = Vec::new();
        if self
            .tokens
            .get(self.index)
            .is_some_and(|t| matches!(t.kind, Kind::Close))
        {
            self.index += 1;
            return Some(ExprKind::Call(name.into(), arguments));
        }
        loop {
            if arguments.len() == 16 {
                self.d
                    .push(span, Category::Limit, "function argument limit exceeded");
                return None;
            }
            arguments.push(self.or(depth + 1)?);
            match self.tokens.get(self.index).map(|t| &t.kind) {
                Some(Kind::Close) => {
                    self.index += 1;
                    return Some(ExprKind::Call(name.into(), arguments));
                }
                Some(Kind::Comma) => self.index += 1,
                _ => return fail(self.d, span, "expected comma or closing parenthesis"),
            }
        }
    }

    fn atom(&mut self, depth: usize) -> Option<Expr> {
        let Some(t) = self.tokens.get(self.index) else {
            return fail(
                self.d,
                self.tokens.last().map(|t| t.span).unwrap_or_default(),
                "expected an expression",
            );
        };
        if depth > self.d.limits.depth {
            self.d
                .push(t.span, Category::Limit, "expression depth limit exceeded");
            return None;
        }
        if let Kind::Word(name) = &t.kind {
            if self.tokens.get(self.index + 1).is_some_and(|next| {
                matches!(next.kind, Kind::Open) && t.span.end == next.span.start
            }) {
                self.index += 1;
                return Some(Expr {
                    kind: self.call(name, depth, t.span)?,
                    span: t.span,
                });
            }
        }
        let tail = &self.tokens[self.index..];
        let span = t.span;
        if let Kind::Integer(value) = t.kind {
            if let Some(multiplier) = tail.get(1).and_then(|token| match &token.kind {
                Kind::Word(unit) => duration_unit(unit),
                _ => None,
            }) {
                let Some(ms) = value.checked_mul(multiplier).filter(|ms| *ms >= 0) else {
                    return fail(
                        self.d,
                        span,
                        "duration is outside the supported integer range",
                    );
                };
                self.index += 2;
                return Some(Expr {
                    kind: ExprKind::Literal(crate::standard::domain(crate::DomainValue::Duration(
                        ms as u64,
                    ))),
                    span,
                });
            }
        }
        if phrase(tail, "regex").is_some()
            && self.registry.resolve(tail, Group::Expression).is_none()
        {
            self.index += 1;
            let pattern = self.atom(depth + 1)?;
            return Some(Expr {
                kind: ExprKind::Regex(Box::new(pattern)),
                span,
            });
        }
        for (name, op) in crate::standard::atomic_aliases() {
            if let Some(width) = phrase(tail, name) {
                self.index += width;
                return Some(Expr {
                    kind: ExprKind::Standard(op, Vec::new()),
                    span,
                });
            }
        }
        if let Some(width) = phrase(tail, "random integer between") {
            self.index += width;
            let low = self.arithmetic(depth + 1, false)?;
            if !self
                .tokens
                .get(self.index)
                .is_some_and(|token| word(token, "and"))
            {
                return fail(self.d, span, "random range requires and");
            }
            self.index += 1;
            let high = self.arithmetic(depth + 1, false)?;
            return Some(Expr {
                kind: ExprKind::Standard(Op::Random, vec![low, high]),
                span,
            });
        }
        if let Some(width) = phrase(tail, "sender has permission") {
            self.index += width;
            let argument = self.atom(depth + 1)?;
            return Some(Expr {
                kind: ExprKind::Standard(Op::Permission, vec![argument]),
                span,
            });
        }
        for (head, op) in [
            ("member named", Op::MemberNamed),
            ("member with id", Op::MemberWithId),
        ] {
            if let Some(width) = phrase(tail, head) {
                self.index += width;
                let key = self.atom(depth + 1)?;
                if !self
                    .tokens
                    .get(self.index)
                    .is_some_and(|token| word(token, "in"))
                {
                    return fail(self.d, span, "member lookup requires in and a room");
                }
                self.index += 1;
                let room = self.room_atom(depth + 1)?;
                return Some(Expr {
                    kind: ExprKind::Standard(op, vec![key, room]),
                    span,
                });
            }
        }
        if let Some((width, op)) = crate::standard::unary_aliases()
            .filter_map(|(alias, op)| phrase(tail, alias).map(|width| (width, op)))
            .max_by_key(|(width, _)| *width)
        {
            self.index += width;
            let next = self.tokens.get(self.index);
            let special = if matches!(
                op,
                Op::Name
                    | Op::Id
                    | Op::Room
                    | Op::Mention
                    | Op::MessageCount
                    | Op::ImageCount
                    | Op::VideoCount
                    | Op::FileCount
                    | Op::CommandCount
                    | Op::JoinCount
                    | Op::LeaveCount
                    | Op::RejoinCount
                    | Op::FirstMessage
                    | Op::LastMessage
                    | Op::LastJoin
                    | Op::LastLeave
                    | Op::Rank
                    | Op::WarningCount
            ) && next.is_some_and(|token| word(token, "sender"))
            {
                Some(Op::SenderMember)
            } else if matches!(
                op,
                Op::Id
                    | Op::Name
                    | Op::OpenLink
                    | Op::ActiveMembers
                    | Op::Unread
                    | Op::Snapshot
                    | Op::ActivityStart
                    | Op::PreviousMessage
                    | Op::MessageCount
            ) && next.is_some_and(|token| word(token, "event-room"))
            {
                Some(Op::CurrentRoom)
            } else {
                None
            };
            let argument = if let Some(special) = special {
                self.index += 1;
                Expr {
                    kind: ExprKind::Standard(special, Vec::new()),
                    span,
                }
            } else {
                self.atom(depth + 1)?
            };
            let mut op = op;
            if op == Op::MessageCount {
                for (tail, period) in [
                    (
                        "today",
                        if special == Some(Op::CurrentRoom) {
                            Op::RoomMessages
                        } else {
                            Op::MessagesToday
                        },
                    ),
                    ("this week", Op::MessagesWeek),
                    ("this month", Op::MessagesMonth),
                ] {
                    if let Some(width) = phrase(&self.tokens[self.index..], tail) {
                        self.index += width;
                        op = period;
                        break;
                    }
                }
            }
            return Some(Expr {
                kind: ExprKind::Standard(op, vec![argument]),
                span,
            });
        }
        if self.registry.has_head(t, Group::Expression) {
            let Some(matched) = self
                .registry
                .resolve(&self.tokens[self.index..], Group::Expression)
            else {
                return fail(
                    self.d,
                    t.span,
                    "addon pattern does not match; use atomic parameters or parentheses",
                );
            };
            let base = self.index;
            let arguments = matched
                .arguments
                .iter()
                .map(|r| {
                    expression(
                        &self.tokens[base + r.start..base + r.end],
                        self.d,
                        depth + 1,
                        self.tokens[base + r.start].span,
                        self.registry,
                    )
                })
                .collect::<Option<Vec<_>>>()?;
            self.index += matched.consumed;
            return Some(Expr {
                kind: ExprKind::Addon(matched.id, arguments),
                span: t.span,
            });
        }
        self.index += 1;
        let span = t.span;
        let kind = match &t.kind {
            Kind::Integer(n) => ExprKind::Literal(Value::Integer(*n)),
            Kind::Local(name) => ExprKind::Local(name.clone()),
            Kind::Global(name) => ExprKind::Global(name.clone()),
            Kind::State(name, ty) => ExprKind::State(name.clone(), *ty),
            Kind::Constant(name) => ExprKind::Constant(name.clone()),
            Kind::Word(w) if w == "true" || w == "false" => {
                ExprKind::Literal(Value::Boolean(w == "true"))
            }
            Kind::Word(w) => ExprKind::Name(w.clone()),
            Kind::String(pieces) => {
                let mut expressions = Vec::new();
                for piece in pieces {
                    match piece {
                        Piece::Text(s) => expressions.push(Expr {
                            kind: ExprKind::Literal(Value::String(s.as_str().into())),
                            span,
                        }),
                        Piece::Constant(name, span) => expressions.push(Expr {
                            kind: ExprKind::Constant(name.clone()),
                            span: *span,
                        }),
                        Piece::Expression(source, span) => {
                            let tokens = lexer::tokens(source, *span, self.d);
                            expressions.push(expression(
                                &tokens,
                                self.d,
                                depth + 1,
                                *span,
                                self.registry,
                            )?);
                        }
                    }
                }
                if expressions.len() == 1 {
                    if let ExprKind::Literal(Value::String(_)) = expressions[0].kind {
                        return Some(expressions.remove(0));
                    }
                }
                ExprKind::Template(expressions)
            }
            Kind::Open => {
                let inner = self.or(depth + 1)?;
                if !self
                    .tokens
                    .get(self.index)
                    .is_some_and(|t| matches!(t.kind, Kind::Close))
                {
                    return fail(self.d, span, "expected closing parenthesis");
                }
                self.index += 1;
                return Some(inner);
            }
            _ => {
                return fail(
                    self.d,
                    span,
                    "expected a literal, context value, variable or function call",
                )
            }
        };
        Some(Expr { kind, span })
    }

    fn room_atom(&mut self, depth: usize) -> Option<Expr> {
        if let Some(token) = self
            .tokens
            .get(self.index)
            .filter(|token| word(token, "event-room"))
        {
            self.index += 1;
            Some(Expr {
                kind: ExprKind::Standard(Op::CurrentRoom, Vec::new()),
                span: token.span,
            })
        } else {
            self.atom(depth)
        }
    }
}

fn duration_unit(unit: &str) -> Option<i64> {
    match unit {
        "millisecond" | "milliseconds" => Some(1),
        "second" | "seconds" => Some(1_000),
        "minute" | "minutes" => Some(60_000),
        "hour" | "hours" => Some(3_600_000),
        "day" | "days" => Some(86_400_000),
        "week" | "weeks" => Some(604_800_000),
        _ => None,
    }
}
