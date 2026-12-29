//! Reads the language of `.made` files: the part of WGSL that needs no memory, buffers or types
//! other than numbers and short lists of them.

use crate::MadeError;

/// Where something is in the file, from 1.
pub(crate) type Line = u32;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Name(String),
    Number(f32),
    Sign(&'static str),
    End,
}

#[derive(Clone, Debug)]
pub(crate) enum Expr {
    Number(f32),
    Name(String, Line),
    Call(String, Vec<Expr>, Line),
    Part(Box<Expr>, String, Line),
    Unary(char, Box<Expr>, Line),
    Binary(&'static str, Box<Expr>, Box<Expr>, Line),
}

#[derive(Clone, Debug)]
pub(crate) enum Statement {
    /// Name and value.
    Let(String, Expr),
    /// Name, the part that changes, the operation done with what it had, and the value.
    Set(String, Option<String>, Option<&'static str>, Expr, Line),
    If(Expr, Vec<Statement>, Vec<Statement>, Line),
    /// Before, condition, after each turn, and what is repeated.
    For(Box<Statement>, Expr, Box<Statement>, Vec<Statement>, Line),
    Return(Expr),
}

#[derive(Clone, Debug)]
pub(crate) struct Function {
    pub(crate) name: String,
    pub(crate) inputs: Vec<String>,
    pub(crate) body: Vec<Statement>,
    pub(crate) line: Line,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct File {
    pub(crate) constants: Vec<(String, Expr, Line)>,
    pub(crate) functions: Vec<Function>,
}

const SIGNS: [&str; 34] = [
    "->", "==", "!=", "<=", ">=", "&&", "||", "+=", "-=", "*=", "/=", "++", "--", "(", ")", "{",
    "}", ",", ";", ":", ".", "+", "-", "*", "/", "%", "<", ">", "=", "!", "[", "]", "@", "&",
];
/// Most parts inside parts, so that no file can use all the stack.
const MAX_DEPTH: usize = 64;

fn tokens(text: &str) -> Result<Vec<(Token, Line)>, MadeError> {
    let mut found = Vec::new();
    let mut line = 1;
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        if first == '\n' {
            line += 1;
        }
        if first.is_whitespace() {
            rest = &rest[first.len_utf8()..];
        } else if rest.starts_with("//") {
            rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
        } else if rest.starts_with("/*") {
            let end = rest.find("*/").map_or(rest.len(), |it| it + 2);
            line += rest[..end].matches('\n').count() as Line;
            rest = &rest[end..];
        } else if first.is_ascii_alphabetic() || first == '_' {
            let is_part = |it: char| it.is_ascii_alphanumeric() || it == '_';
            let end = rest.find(|it| !is_part(it)).unwrap_or(rest.len());
            found.push((Token::Name(rest[..end].into()), line));
            rest = &rest[end..];
        } else if first.is_ascii_digit()
            || (first == '.' && rest[1..].starts_with(|it: char| it.is_ascii_digit()))
        {
            let (number, end) = number(rest).ok_or_else(|| {
                MadeError::at(line, "a number cannot be read", "Write it as 1.5.")
            })?;
            found.push((Token::Number(number), line));
            rest = &rest[end..];
        } else if let Some(sign) = SIGNS.iter().find(|it| rest.starts_with(**it)) {
            found.push((Token::Sign(sign), line));
            rest = &rest[sign.len()..];
        } else {
            return Err(MadeError::at(line, format!("`{first}` means nothing here"), "Remove it."));
        }
    }
    found.push((Token::End, line));
    Ok(found)
}

fn number(text: &str) -> Option<(f32, usize)> {
    if let Some(hex) = text.strip_prefix("0x") {
        let end = hex.find(|it: char| !it.is_ascii_hexdigit()).unwrap_or(hex.len());
        let value = u32::from_str_radix(&hex[..end], 16).ok()?;
        let unsigned = usize::from(hex[end..].starts_with('u'));
        return Some((value as f32, 2 + end + unsigned));
    }
    let bytes = text.as_bytes();
    let mut end = 0;
    while let Some(byte) = bytes.get(end) {
        let after_power = end > 0 && matches!(bytes[end - 1], b'e' | b'E');
        let is_part = byte.is_ascii_digit()
            || matches!(byte, b'.' | b'e' | b'E')
            || (after_power && matches!(byte, b'-' | b'+'));
        if !is_part {
            break;
        }
        end += 1;
    }
    let value: f32 = text[..end].parse().ok()?;
    let kind = usize::from(text[end..].starts_with(['f', 'u', 'i', 'h']));
    value.is_finite().then_some((value, end + kind))
}

struct Parser {
    tokens: Vec<(Token, Line)>,
    at: usize,
    depth: usize,
}

type Read<T> = Result<T, MadeError>;

pub(crate) fn parse(text: &str) -> Read<File> {
    let mut parser = Parser { tokens: tokens(text)?, at: 0, depth: 0 };
    let mut file = File::default();
    while *parser.peek() != Token::End {
        let line = parser.line();
        match parser.name()?.as_str() {
            "const" | "let" => {
                let name = parser.name()?;
                parser.skip_type()?;
                parser.sign("=")?;
                let value = parser.expr()?;
                parser.sign(";")?;
                file.constants.push((name, value, line));
            }
            "fn" => file.functions.push(parser.function(line)?),
            other => {
                return Err(MadeError::at(
                    line,
                    format!("`{other}` cannot start a part of the file"),
                    "A file has only `const name = value;` and `fn name(inputs) -> type { }`.",
                ));
            }
        }
    }
    Ok(file)
}

impl Parser {
    fn peek(&self) -> &Token {
        self.tokens.get(self.at).map_or(&Token::End, |it| &it.0)
    }

    fn line(&self) -> Line {
        self.tokens.get(self.at).or(self.tokens.last()).map_or(1, |it| it.1)
    }

    fn next(&mut self) -> Token {
        let token = self.peek().clone();
        self.at += 1;
        token
    }

    fn is(&mut self, sign: &str) -> bool {
        let is_it = matches!(self.peek(), Token::Sign(it) if *it == sign);
        self.at += usize::from(is_it);
        is_it
    }

    fn is_name(&mut self, name: &str) -> bool {
        let is_it = matches!(self.peek(), Token::Name(it) if it == name);
        self.at += usize::from(is_it);
        is_it
    }

    fn sign(&mut self, sign: &str) -> Read<()> {
        if self.is(sign) {
            return Ok(());
        }
        let found = match self.peek() {
            Token::Name(it) => format!("`{it}`"),
            Token::Number(it) => format!("`{it}`"),
            Token::Sign(it) => format!("`{it}`"),
            Token::End => "the end of the file".into(),
        };
        let what = format!("expected `{sign}` and found {found}");
        Err(MadeError::at(self.line(), what, "Write it as in WGSL."))
    }

    fn name(&mut self) -> Read<String> {
        let line = self.line();
        match self.next() {
            Token::Name(name) => Ok(name),
            _ => Err(MadeError::at(line, "expected a name", "Write it as in WGSL.")),
        }
    }

    /// `: vec3f` or `: vec3<f32>`, which the values already say.
    fn skip_type(&mut self) -> Read<()> {
        if self.is(":") { self.type_name() } else { Ok(()) }
    }

    fn type_name(&mut self) -> Read<()> {
        self.name()?;
        if self.is("<") {
            self.name()?;
            self.sign(">")?;
        }
        Ok(())
    }

    fn function(&mut self, line: Line) -> Read<Function> {
        let name = self.name()?;
        self.sign("(")?;
        let mut inputs = Vec::new();
        while !self.is(")") {
            inputs.push(self.name()?);
            self.skip_type()?;
            if !self.is(",") {
                self.sign(")")?;
                break;
            }
        }
        if self.is("->") {
            self.type_name()?;
        }
        Ok(Function { name, inputs, body: self.block()?, line })
    }

    fn deeper<T>(&mut self, read: impl FnOnce(&mut Self) -> Read<T>) -> Read<T> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(MadeError::at(self.line(), "too many parts inside parts", "Use `let`."));
        }
        let it = read(self);
        self.depth -= 1;
        it
    }

    fn block(&mut self) -> Read<Vec<Statement>> {
        self.deeper(|it| {
            it.sign("{")?;
            let mut body = Vec::new();
            while !it.is("}") {
                if it.is(";") {
                    continue;
                }
                body.push(it.statement()?);
            }
            Ok(body)
        })
    }

    fn statement(&mut self) -> Read<Statement> {
        let line = self.line();
        if self.is_name("return") {
            let value = self.expr()?;
            self.sign(";")?;
            return Ok(Statement::Return(value));
        }
        if self.is_name("if") {
            return self.choice(line);
        }
        if self.is_name("for") {
            self.sign("(")?;
            let first = self.change()?;
            self.sign(";")?;
            let condition = self.expr()?;
            self.sign(";")?;
            let step = self.change()?;
            self.sign(")")?;
            let body = self.block()?;
            return Ok(Statement::For(Box::new(first), condition, Box::new(step), body, line));
        }
        let it = self.change()?;
        self.sign(";")?;
        Ok(it)
    }

    fn choice(&mut self, line: Line) -> Read<Statement> {
        let condition = self.expr()?;
        let then = self.block()?;
        let mut other = Vec::new();
        if self.is_name("else") {
            let line = self.line();
            if self.is_name("if") {
                other.push(self.deeper(|it| it.choice(line))?);
            } else {
                other = self.block()?;
            }
        }
        Ok(Statement::If(condition, then, other, line))
    }

    /// `let`, `var` or an assignment, without its `;`.
    fn change(&mut self) -> Read<Statement> {
        let line = self.line();
        if self.is_name("let") || self.is_name("var") || self.is_name("const") {
            let name = self.name()?;
            self.skip_type()?;
            if matches!(self.peek(), Token::Sign(";")) {
                let fix = "Give it a value, as in `var d = 0.0;`.";
                return Err(MadeError::at(line, format!("`{name}` has no value"), fix));
            }
            self.sign("=")?;
            return Ok(Statement::Let(name, self.expr()?));
        }
        let name = self.name()?;
        if matches!(name.as_str(), "break" | "continue" | "while" | "loop" | "switch" | "discard") {
            let fix = "Use `if`, `select` and `for` with a fixed number of turns.";
            return Err(MadeError::at(line, format!("`{name}` is not in this language"), fix));
        }
        let part = if self.is(".") { Some(self.name()?) } else { None };
        for (sign, how) in [("+=", "+"), ("-=", "-"), ("*=", "*"), ("/=", "/")] {
            if self.is(sign) {
                return Ok(Statement::Set(name, part, Some(how), self.expr()?, line));
            }
        }
        for (sign, how) in [("++", "+"), ("--", "-")] {
            if self.is(sign) {
                return Ok(Statement::Set(name, part, Some(how), Expr::Number(1.0), line));
            }
        }
        self.sign("=")?;
        Ok(Statement::Set(name, part, None, self.expr()?, line))
    }

    fn expr(&mut self) -> Read<Expr> {
        self.deeper(|it| it.binary(0))
    }

    fn binary(&mut self, level: usize) -> Read<Expr> {
        const LEVELS: [&[&str]; 5] =
            [&["||"], &["&&"], &["==", "!=", "<=", ">=", "<", ">"], &["+", "-"], &["*", "/", "%"]];
        let Some(signs) = LEVELS.get(level) else { return self.unary() };
        let mut left = self.binary(level + 1)?;
        loop {
            let line = self.line();
            let Token::Sign(found) = *self.peek() else { return Ok(left) };
            if !signs.contains(&found) {
                return Ok(left);
            }
            self.at += 1;
            let right = self.binary(level + 1)?;
            left = Expr::Binary(found, Box::new(left), Box::new(right), line);
        }
    }

    fn unary(&mut self) -> Read<Expr> {
        let line = self.line();
        if self.is("-") {
            return self.deeper(|it| Ok(Expr::Unary('-', Box::new(it.unary()?), line)));
        }
        if self.is("!") {
            return self.deeper(|it| Ok(Expr::Unary('!', Box::new(it.unary()?), line)));
        }
        let mut it = self.single()?;
        loop {
            let line = self.line();
            if self.is(".") {
                it = Expr::Part(Box::new(it), self.name()?, line);
            } else {
                return Ok(it);
            }
        }
    }

    fn single(&mut self) -> Read<Expr> {
        let line = self.line();
        if self.is("(") {
            let it = self.expr()?;
            self.sign(")")?;
            return Ok(it);
        }
        match self.next() {
            Token::Number(it) => Ok(Expr::Number(it)),
            Token::Name(name) => {
                // `vec3<f32>(...)`.
                if name.starts_with("vec") && self.is("<") {
                    self.name()?;
                    self.sign(">")?;
                }
                if !self.is("(") {
                    return Ok(Expr::Name(name, line));
                }
                let mut inputs = Vec::new();
                while !self.is(")") {
                    inputs.push(self.expr()?);
                    if !self.is(",") {
                        self.sign(")")?;
                        break;
                    }
                }
                Ok(Expr::Call(name, inputs, line))
            }
            _ => Err(MadeError::at(line, "expected a value", "Write it as in WGSL.")),
        }
    }
}
