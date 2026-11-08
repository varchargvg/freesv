use std::collections::VecDeque;
use crate::token::Token;

pub struct Lexer {
    buffer: VecDeque<char>,
}

impl Lexer {
    pub fn new(source_code: &str) -> Self {
        Self {
            buffer: source_code.chars().collect(),
        }
    }

    pub fn next_token(&mut self) -> Token {
        loop {
            self.skip_whitespace();
            let ch = match self.buffer.front() {
                Some(&c) => c,
                None => return Token::EOF,
            };

            match ch {
                '`' => {
                    self.buffer.pop_front();
                    let name = self.read_identifier();
                    return Token::UnresolvedMacro(name);
                }
                '$' => {
                    self.buffer.pop_front();
                    let task_name = self.read_identifier();
                    return Token::Identifier(format!("${}", task_name));
                }
                'a'..='z' | 'A'..='Z' | '_' => {
                    let word = self.read_identifier();
                    return self.categorize_word(word);
                }
                '"' => {
                    self.buffer.pop_front();
                    return Token::StringLiteral(self.read_string_literal());
                }
                '\'' => {
                    if let Some(&next) = self.buffer.get(1) {
                        let next_lower = next.to_ascii_lowercase();
                        if next_lower == 's' || next_lower == 'h' || next_lower == 'b' || next_lower == 'o' || next_lower == 'd' {
                            return Token::Number(self.read_number());
                        }
                    }
                    return Token::Symbol(self.read_symbol());
                }
                '0'..='9' => return Token::Number(self.read_number()),
                c if c.is_ascii_punctuation() => return Token::Symbol(self.read_symbol()),
                _ => {
                    self.buffer.pop_front();
                    continue;
                }
            }
        }
    }

    fn skip_whitespace(&mut self) {
        loop {
            let mut skipped = false;
            while let Some(&c) = self.buffer.front() {
                if c.is_whitespace() {
                    self.buffer.pop_front();
                    skipped = true;
                } else {
                    break;
                }
            }
            // Check for '//' comment
            if self.buffer.get(0) == Some(&'/') && self.buffer.get(1) == Some(&'/') {
                self.buffer.pop_front();
                self.buffer.pop_front();
                while let Some(c) = self.buffer.pop_front() {
                    if c == '\n' {
                        break;
                    }
                }
                skipped = true;
            }
            // Check for '/*' comment
            else if self.buffer.get(0) == Some(&'/') && self.buffer.get(1) == Some(&'*') {
                self.buffer.pop_front();
                self.buffer.pop_front();
                while self.buffer.len() >= 2 {
                    if self.buffer.get(0) == Some(&'*') && self.buffer.get(1) == Some(&'/') {
                        self.buffer.pop_front();
                        self.buffer.pop_front();
                        break;
                    }
                    self.buffer.pop_front();
                }
                skipped = true;
            }
            if !skipped {
                break;
            }
        }
    }

    fn read_identifier(&mut self) -> String {
        let mut result = String::new();
        while let Some(&c) = self.buffer.front() {
            if c.is_alphanumeric() || c == '_' {
                result.push(c);
                self.buffer.pop_front();
            } else {
                break;
            }
        }
        result
    }

    fn read_number(&mut self) -> String {
        let mut result = String::new();
        while let Some(&c) = self.buffer.front() {
            if c.is_ascii_digit() 
                || c == '\'' 
                || c == 'h' || c == 'H'
                || c == 'b' || c == 'B'
                || c == 'o' || c == 'O'
                || c == 'd' || c == 'D'
                || c == 's' || c == 'S'
                || c == 'x' || c == 'X'
                || c == 'z' || c == 'Z'
                || c == '?' 
                || c == '_'
                || ('a'..='f').contains(&c) || ('A'..='F').contains(&c) 
            {
                result.push(c);
                self.buffer.pop_front();
            } else {
                break;
            }
        }
        result
    }

    fn read_symbol(&mut self) -> String {
        let first = self.buffer.pop_front().unwrap();
        let mut sym = first.to_string();
        if let Some(&second) = self.buffer.front() {
            let combined = format!("{}{}", first, second);
            let ops = ["==", "!=", "<=", ">=", "&&", "||", "->", "=>", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "::", ".*", "**", "<-", "<<", ">>", "##"];
            if ops.contains(&combined.as_str()) {
                sym.push(second);
                self.buffer.pop_front();
                if let Some(&third) = self.buffer.front() {
                    let combined_three = format!("{}{}", sym, third);
                    let three_ops = ["===", "!==", "<<=", ">>=", "|->", "|=>", "==?", "!=?", "<<<", ">>>", "<->"];
                    if three_ops.contains(&combined_three.as_str()) {
                        sym.push(third);
                        self.buffer.pop_front();
                    }
                }
            }
        }
        sym
    }

    fn read_string_literal(&mut self) -> String {
        let mut result = String::new();
        while let Some(&c) = self.buffer.front() {
            if c == '"' {
                self.buffer.pop_front();
                break;
            } else if c == '\\' {
                self.buffer.pop_front();
                if let Some(escaped) = self.buffer.pop_front() {
                    match escaped {
                        'n' => result.push('\n'),
                        't' => result.push('\t'),
                        'v' => result.push('\x0b'),
                        'f' => result.push('\x0c'),
                        'a' => result.push('\x07'),
                        '\\' => result.push('\\'),
                        '"' => result.push('"'),
                        'x' => {
                            let mut hex_val = 0u32;
                            let mut count = 0;
                            while count < 2 {
                                if let Some(&next_c) = self.buffer.front() {
                                    if let Some(digit) = next_c.to_digit(16) {
                                        hex_val = (hex_val << 4) | digit;
                                        self.buffer.pop_front();
                                        count += 1;
                                    } else {
                                        break;
                                    }
                                } else {
                                    break;
                                }
                            }
                            if count > 0 {
                                if let Some(ch) = char::from_u32(hex_val) {
                                    result.push(ch);
                                }
                            } else {
                                result.push('\\');
                                result.push('x');
                            }
                        }
                        '0'..='7' => {
                            let mut oct_val = escaped.to_digit(8).unwrap();
                            let mut count = 1;
                            while count < 3 {
                                if let Some(&next_c) = self.buffer.front() {
                                    if let Some(digit) = next_c.to_digit(8) {
                                        oct_val = (oct_val << 3) | digit;
                                        self.buffer.pop_front();
                                        count += 1;
                                    } else {
                                        break;
                                    }
                                } else {
                                    break;
                                }
                            }
                            if let Some(ch) = char::from_u32(oct_val) {
                                result.push(ch);
                            }
                        }
                        other => {
                            result.push('\\');
                            result.push(other);
                        }
                    }
                }
            } else {
                result.push(self.buffer.pop_front().unwrap());
            }
        }
        result
    }

    fn categorize_word(&self, word: String) -> Token {
        let keywords = ["module", "endmodule", "interface", "endinterface", "package", "endpackage", "program", "endprogram", "generate", "endgenerate", "macromodule", "cell", "config", "endconfig", "design", "instance", "liblist", "library", "use", "bind", "alias", "extern", "import", "export", "incdir", "include", "class", "endclass", "extends", "implements", "virtual", "local", "protected", "public", "this", "super", "new", "pure", "context", "chandle", "rand", "randc", "constraint", "with", "solve", "before", "soft", "dist", "inside", "randcase", "randsequence", "task", "endtask", "function", "endfunction", "return", "void", "mailbox", "semaphore", "process", "if", "else", "iff", "for", "foreach", "while", "do", "repeat", "forever", "case", "endcase", "casex", "casez", "default", "matches", "break", "continue", "wait", "wait_order", "fork", "join", "join_any", "join_none", "forkjoin", "disable", "begin", "end", "always", "always_comb", "always_latch", "always_ff", "initial", "final", "assign", "deassign", "force", "release", "logic", "bit", "byte", "shortint", "int", "longint", "integer", "time", "real", "shortreal", "realtime", "string", "event", "struct", "union", "enum", "typedef", "type", "wire", "reg", "tri", "tri0", "tri1", "triand", "trior", "trireg", "uwire", "wand", "wor", "parameter", "localparam", "specparam", "defparam", "const", "var", "automatic", "static", "signed", "unsigned", "packed", "tagged", "untyped", "covergroup", "endgroup", "coverpoint", "bins", "binsof", "cross", "ignore_bins", "illegal_bins", "intersect", "wildcard", "property", "endproperty", "sequence", "endsequence", "assert", "assume", "cover", "expect", "restrict", "strong", "weak", "eventually", "implies", "nexttime", "reject_on", "accept_on", "sync_accept_on", "sync_reject_on", "s_always", "s_eventually", "s_nexttime", "s_until", "s_until_with", "until", "until_with", "throughout", "within", "first_match", "and", "nand", "or", "nor", "xor", "xnor", "buf", "not", "bufif0", "bufif1", "notif0", "notif1", "pullup", "pulldown", "cmos", "rcmos", "nmos", "pmos", "rnmos", "rpmos", "tran", "tranif0", "tranif1", "rtran", "rtranif0", "rtranif1", "highz0", "highz1", "pull0", "pull1", "strong0", "strong1", "supply0", "supply1", "weak0", "weak1", "small", "medium", "large", "edge", "posedge", "negedge", "timeprecision", "timeunit", "let", "clocking", "endclocking", "global", "default", "modport", "showcancelled", "noshowcancelled", "pulsestyle_ondetect", "pulsestyle_onevent", "scalared", "vectored"];
        if keywords.contains(&word.as_str()) {
            Token::Keyword(word)
        } else {
            Token::Identifier(word)
        }
    }
}
