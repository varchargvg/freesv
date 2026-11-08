pub mod token;
pub mod lexer;

pub use token::Token;
pub use lexer::Lexer;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_escape_sequences_and_numbers() {
        let mut lex = Lexer::new("\"Hello\\vWorld\\fbell\\ahex\\x41oct\\101\"");
        let tok = lex.next_token();
        match tok {
            Token::StringLiteral(s) => {
                assert_eq!(s, "Hello\x0bWorld\x0cbell\x07hexAoctA");
            }
            _ => panic!("Expected StringLiteral, got {:?}", tok),
        }

        let mut lex2 = Lexer::new("8'sd12 16'hFF 4'sb1011 'shFF");
        assert!(matches!(lex2.next_token(), Token::Number(ref num) if num == "8'sd12"));
        assert!(matches!(lex2.next_token(), Token::Number(ref num) if num == "16'hFF"));
        assert!(matches!(lex2.next_token(), Token::Number(ref num) if num == "4'sb1011"));
        assert!(matches!(lex2.next_token(), Token::Number(ref num) if num == "'shFF"));
    }
}
