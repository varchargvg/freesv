#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    Keyword(String),
    Identifier(String),
    Number(String),
    Symbol(String),
    StringLiteral(String),
    UnresolvedMacro(String),
    EOF,
}
