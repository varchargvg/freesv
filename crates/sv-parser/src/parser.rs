use std::collections::VecDeque;
use sv_lexer::{Lexer, Token};
use crate::ast::{ClassNode, MethodNode, VariableNode, StmtNode, ExprNode, ModuleNode, ASTNode, InterfaceNode, ConstraintNode, CovergroupNode, CoverpointNode, BinNode, AlwaysBlockNode, ModuleInstanceNode, ParameterNode, PortNode, GenerateElement, GenerateNode, ModportPort, ModportNode, ClockingBlockNode, ClockingItem};

pub struct Parser {
    lexer: Lexer,
    pub current_token: Token,
    lookahead: VecDeque<Token>,
    pub current_package: Option<String>,
    pub imports: Vec<String>,
    pub anonymous_types: Vec<ASTNode>,
}

impl Parser {
    pub fn new(mut lexer: Lexer) -> Self {
        let current_token = lexer.next_token();
        Self {
            lexer,
            current_token,
            lookahead: VecDeque::new(),
            current_package: None,
            imports: Vec::new(),
            anonymous_types: Vec::new(),
        }
    }

    fn get_scope_name(&self, expr: &ExprNode) -> String {
        match expr {
            ExprNode::Variable(name) => name.clone(),
            ExprNode::ScopeSelect { receiver, member } => {
                format!("{}::{}", self.get_scope_name(receiver), member)
            }
            _ => String::new(),
        }
    }

    pub fn peek(&mut self) -> &Token {
        if self.lookahead.is_empty() {
            let tok = self.lexer.next_token();
            self.lookahead.push_back(tok);
        }
        &self.lookahead[0]
    }

    pub fn peek_second(&mut self) -> &Token {
        while self.lookahead.len() < 2 {
            let tok = self.lexer.next_token();
            self.lookahead.push_back(tok);
        }
        &self.lookahead[1]
    }

    pub fn advance(&mut self) {
        if let Some(tok) = self.lookahead.pop_front() {
            self.current_token = tok;
        } else {
            self.current_token = self.lexer.next_token();
        }
    }

    fn is_keyword(&self, expected: &str) -> bool {
        matches!(&self.current_token, Token::Keyword(kw) if kw == expected)
    }

    fn consume_parameter_list(&mut self) {
        self.parse_parameter_list();
    }

    pub fn parse_parameter_list(&mut self) -> Vec<ParameterNode> {
        let mut params = Vec::new();
        if let Token::Symbol(sym) = self.current_token.clone() {
            if sym == "#" {
                self.advance();
                if let Token::Symbol(open) = self.current_token.clone() {
                    if open == "(" {
                        self.advance(); // consume '('
                        let mut paren_depth = 1;
                        while paren_depth > 0 && self.current_token != Token::EOF {
                            if let Token::Symbol(ref s) = self.current_token {
                                if s == "(" {
                                    paren_depth += 1;
                                    self.advance();
                                    continue;
                                } else if s == ")" {
                                    paren_depth -= 1;
                                    self.advance();
                                    continue;
                                }
                            }

                            let mut is_local = false;
                            if self.is_keyword("parameter") || self.is_keyword("localparam") || self.is_keyword("type") {
                                if self.is_keyword("localparam") {
                                    is_local = true;
                                }
                                self.advance();
                            }

                            // If it starts with '.', it's a named parameter assignment: e.g. `.T(int)`
                            if self.current_token == Token::Symbol(".".to_string()) {
                                self.advance(); // consume '.'
                                if let Token::Identifier(param_name) = self.current_token.clone() {
                                    self.advance();
                                    let mut default_value = None;
                                    if self.current_token == Token::Symbol("(".to_string()) {
                                        self.advance(); // consume '('
                                        // Parse parameter value
                                        if let Token::Keyword(ref kw) = self.current_token {
                                            if kw == "int" || kw == "logic" || kw == "bit" || kw == "integer" || kw == "string" {
                                                default_value = Some(ExprNode::Variable(kw.clone()));
                                                self.advance();
                                            }
                                        }
                                        if default_value.is_none() {
                                            default_value = self.parse_expression();
                                        }
                                        if self.current_token == Token::Symbol(")".to_string()) {
                                            self.advance();
                                        }
                                    }
                                    params.push(ParameterNode {
                                        name: param_name,
                                        default_value,
                                        is_localparam: is_local,
                                    });
                                }
                            } else {
                                // Positional or declaration
                                let has_eq = self.peek() == &Token::Symbol("=".to_string()) || 
                                             (matches!(self.peek(), Token::Identifier(_)) && self.peek_second() == &Token::Symbol("=".to_string()));
                                
                                if has_eq {
                                    if self.is_keyword("int") || self.is_keyword("logic") || self.is_keyword("bit") || self.is_keyword("integer") {
                                        self.advance();
                                    }
                                    if let Token::Identifier(param_name) = self.current_token.clone() {
                                        self.advance();
                                        let mut default_value = None;
                                        if self.current_token == Token::Symbol("=".to_string()) {
                                            self.advance();
                                            if let Token::Keyword(ref kw) = self.current_token {
                                                if kw == "int" || kw == "logic" || kw == "bit" || kw == "integer" || kw == "string" {
                                                    default_value = Some(ExprNode::Variable(kw.clone()));
                                                    self.advance();
                                                }
                                            }
                                            if default_value.is_none() {
                                                default_value = self.parse_expression();
                                            }
                                        }
                                        params.push(ParameterNode {
                                            name: param_name,
                                            default_value,
                                            is_localparam: is_local,
                                        });
                                    } else {
                                        self.advance();
                                    }
                                } else {
                                    // Positional parameter assignment: e.g. `int` or `10`
                                    let mut default_value = None;
                                    let mut param_name = String::new();
                                    if let Token::Keyword(ref kw) = self.current_token {
                                        if kw == "int" || kw == "logic" || kw == "bit" || kw == "integer" || kw == "string" {
                                            param_name = kw.clone();
                                            default_value = Some(ExprNode::Variable(kw.clone()));
                                            self.advance();
                                        }
                                    }
                                    if default_value.is_none() {
                                        if let Token::Number(ref num) = self.current_token {
                                            param_name = num.clone();
                                        } else if let Token::Identifier(ref id) = self.current_token {
                                            param_name = id.clone();
                                        }
                                        default_value = self.parse_expression();
                                    }
                                    if !param_name.is_empty() || default_value.is_some() {
                                        params.push(ParameterNode {
                                            name: param_name,
                                            default_value,
                                            is_localparam: is_local,
                                        });
                                    } else {
                                        self.advance();
                                    }
                                }
                            }

                            if let Token::Symbol(ref s) = self.current_token {
                                if s == "," {
                                    self.advance();
                                }
                            }
                        }
                    }
                }
            }
        }
        params
    }

    pub fn parse_parameter_declaration(&mut self) -> Vec<ParameterNode> {
        let mut params = Vec::new();
        let is_local = if self.is_keyword("localparam") {
            true
        } else if self.is_keyword("parameter") {
            false
        } else {
            return params;
        };
        self.advance(); // consume parameter/localparam keyword

        let mut has_type = false;
        if self.is_keyword("int") || self.is_keyword("logic") || self.is_keyword("bit") || self.is_keyword("integer") || self.is_keyword("string") {
            has_type = true;
        } else if let Token::Identifier(_) = &self.current_token {
            if let Token::Identifier(_) = self.peek() {
                has_type = true;
            }
        }
        if has_type {
            self.advance();
        }

        while self.current_token != Token::EOF {
            if let Token::Identifier(name) = self.current_token.clone() {
                self.advance();
                let mut default_value = None;
                if let Token::Symbol(sym) = self.current_token.clone() {
                    if sym == "=" {
                        self.advance();
                        default_value = self.parse_expression();
                    }
                }
                params.push(ParameterNode { name, default_value, is_localparam: is_local });
            } else {
                break;
            }

            if let Token::Symbol(sym) = self.current_token.clone() {
                if sym == "," {
                    self.advance();
                } else if sym == ";" {
                    self.advance();
                    break;
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        params
    }

    /// Entry point: Scans the entire file for any 'class' or 'module' blocks
    pub fn parse_file(&mut self) -> Vec<ASTNode> {
        let mut found_nodes = Vec::new();
        
        while self.current_token != Token::EOF {
            if self.is_keyword("class") {
                if let Some(class_ast) = self.parse_class() {
                    found_nodes.push(ASTNode::Class(class_ast));
                }
            } else if self.is_keyword("module") {
                if let Some(module_ast) = self.parse_module() {
                    found_nodes.push(ASTNode::Module(module_ast));
                }
            } else if self.is_keyword("interface") {
                if self.peek() == &Token::Keyword("class".to_string()) {
                    self.advance(); // consume "interface"
                    if let Some(mut class_ast) = self.parse_class() {
                        class_ast.is_interface_class = true;
                        found_nodes.push(ASTNode::Class(class_ast));
                    }
                } else {
                    if let Some(intf_ast) = self.parse_interface() {
                        found_nodes.push(ASTNode::Interface(intf_ast));
                    }
                }
            } else if self.is_keyword("covergroup") {
                if let Some(cg_ast) = self.parse_covergroup() {
                    found_nodes.push(ASTNode::Covergroup(cg_ast));
                }
            } else if self.is_keyword("package") {
                self.advance();
                if let Token::Identifier(pkg_name) = self.current_token.clone() {
                    self.current_package = Some(pkg_name);
                    self.advance();
                }
                if let Token::Symbol(semi) = self.current_token.clone() {
                    if semi == ";" { self.advance(); }
                }
            } else if self.is_keyword("endpackage") {
                self.current_package = None;
                self.advance();
            } else if self.is_keyword("typedef") {
                let nodes = self.parse_typedef();
                found_nodes.extend(nodes);
            } else if self.is_keyword("import") {
                self.advance();
                let mut is_dpi = false;
                if let Token::StringLiteral(ref val) = self.current_token.clone() {
                    if val == "DPI-C" {
                        is_dpi = true;
                        self.advance();
                    }
                }
                
                if is_dpi {
                    // Optional "context" or "pure"
                    while let Token::Identifier(ref id) = self.current_token.clone() {
                        if id == "context" || id == "pure" {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    
                    // function or task keyword
                    if let Token::Keyword(ref kw) = self.current_token.clone() {
                        if kw == "function" || kw == "task" {
                            self.advance();
                            
                            // Return type (optional for task, but present for function)
                            let mut ret_type = "void".to_string();
                            if let Token::Identifier(ref t) = self.current_token.clone() {
                                ret_type = t.clone();
                                self.advance();
                            } else if let Token::Keyword(ref k) = self.current_token.clone() {
                                ret_type = k.clone();
                                self.advance();
                            }
                            
                            // Function/task name
                            if let Token::Identifier(ref name) = self.current_token.clone() {
                                let func_name = name.clone();
                                self.advance();
                                
                                // Optional arguments
                                let mut arguments = Vec::new();
                                if self.current_token == Token::Symbol("(".to_string()) {
                                    self.advance();
                                    while self.current_token != Token::Symbol(")".to_string()) && self.current_token != Token::EOF {
                                        let mut arg_name = String::new();
                                        while self.current_token != Token::Symbol(",".to_string()) && self.current_token != Token::Symbol(")".to_string()) && self.current_token != Token::EOF {
                                            if let Token::Identifier(ref id) = self.current_token.clone() {
                                                arg_name = id.clone();
                                            }
                                            self.advance();
                                        }
                                        if !arg_name.is_empty() {
                                            arguments.push(arg_name);
                                        }
                                        if self.current_token == Token::Symbol(",".to_string()) {
                                            self.advance();
                                        }
                                    }
                                    if self.current_token == Token::Symbol(")".to_string()) {
                                        self.advance();
                                    }
                                }
                                
                                found_nodes.push(ASTNode::DpiImport {
                                    name: func_name,
                                    return_type: ret_type,
                                    arguments,
                                });
                            }
                        }
                    }
                    
                    // Consume trailing semicolon
                    if self.current_token == Token::Symbol(";".to_string()) {
                        self.advance();
                    }
                } else {
                    if let Token::Identifier(pkg_name) = self.current_token.clone() {
                        self.advance();
                        if let Token::Symbol(ref scope) = self.current_token.clone() {
                            if scope == "::" {
                                self.advance();
                                if let Token::Symbol(ref star) = self.current_token.clone() {
                                    if star == "*" {
                                        self.imports.push(pkg_name);
                                        self.advance();
                                    }
                                }
                            }
                        }
                    }
                    while self.current_token != Token::Symbol(";".to_string()) && self.current_token != Token::EOF {
                        self.advance();
                    }
                    if self.current_token == Token::Symbol(";".to_string()) {
                        self.advance();
                    }
                }
            } else {
                self.advance();
            }
        }
        found_nodes.extend(self.anonymous_types.drain(..));
        found_nodes
    }

    pub fn parse_ports(&mut self) -> Vec<PortNode> {
        let mut ports = Vec::new();
        if let Token::Symbol(open) = self.current_token.clone() {
            if open == "(" {
                self.advance();
                while self.current_token != Token::Symbol(")".to_string()) && self.current_token != Token::EOF {
                    if let Token::Keyword(ref kw) = self.current_token {
                        if kw == "input" || kw == "output" || kw == "inout" {
                            self.advance();
                        }
                    }
                    if let Token::Keyword(ref kw) = self.current_token {
                        if kw == "logic" || kw == "wire" || kw == "reg" || kw == "int" {
                            self.advance();
                        }
                    } else if let Token::Identifier(ref id) = self.current_token {
                        if id == "logic" || id == "wire" || id == "reg" || id == "int" {
                            self.advance();
                        }
                    }

                    let mut width = 1;
                    if let Token::Symbol(ref sym) = self.current_token {
                        if sym == "[" {
                            self.advance();
                            let mut msb = 0;
                            let mut lsb = 0;
                            if let Token::Number(ref num) = self.current_token {
                                if let Ok(n) = num.parse::<isize>() {
                                    msb = n;
                                }
                                self.advance();
                            }
                            if let Token::Symbol(ref sym) = self.current_token {
                                if sym == ":" {
                                    self.advance();
                                }
                            }
                            if let Token::Number(ref num) = self.current_token {
                                if let Ok(n) = num.parse::<isize>() {
                                    lsb = n;
                                }
                                self.advance();
                            }
                            if let Token::Symbol(ref sym) = self.current_token {
                                if sym == "]" {
                                    self.advance();
                                }
                            }
                            width = (msb - lsb).abs() as usize + 1;
                        }
                    }

                    if let Token::Identifier(ref name) = self.current_token {
                        ports.push(PortNode {
                            name: name.clone(),
                            width,
                        });
                        self.advance();
                    } else {
                        self.advance();
                    }

                    if let Token::Symbol(ref sym) = self.current_token {
                        if sym == "," {
                            self.advance();
                        }
                    }
                }
                if self.current_token == Token::Symbol(")".to_string()) {
                    self.advance();
                }
            }
        }
        ports
    }

    pub fn parse_module(&mut self) -> Option<ModuleNode> {
        if !self.is_keyword("module") { return None; }
        self.advance(); // consume 'module'

        let name = match self.current_token.clone() {
            Token::Identifier(n) => n,
            _ => return None,
        };
        self.advance(); // consume module name

        let mut parameters = self.parse_parameter_list();

        let ports = self.parse_ports();
        if let Token::Symbol(semi) = self.current_token.clone() {
            if semi == ";" {
                self.advance();
            }
        }

        let mut initial_blocks = Vec::new();
        let mut always_blocks = Vec::new();
        let mut continuous_assigns = Vec::new();
        let mut instances = Vec::new();
        let mut generates = Vec::new();

        while !self.is_keyword("endmodule") && self.current_token != Token::EOF {
            if self.is_keyword("generate") {
                self.advance();
            } else if self.is_keyword("endgenerate") {
                self.advance();
            } else if self.is_keyword("if") {
                if let Some(gen) = self.parse_generate_if() {
                    generates.push(gen);
                }
            } else if self.is_keyword("for") {
                if let Some(gen) = self.parse_generate_for() {
                    generates.push(gen);
                }
            } else if self.is_keyword("parameter") || self.is_keyword("localparam") {
                let decl_params = self.parse_parameter_declaration();
                parameters.extend(decl_params);
            } else if self.is_keyword("initial") {
                self.advance(); // consume 'initial'
                if let Some(stmt) = self.parse_statement() {
                    match stmt {
                        StmtNode::BeginEnd(stmts) => {
                            initial_blocks.push(stmts);
                        }
                        other => {
                            initial_blocks.push(vec![other]);
                        }
                    }
                }
            } else if self.is_keyword("always") || self.is_keyword("always_comb") || self.is_keyword("always_ff") || self.is_keyword("always_latch") {
                let kind = match &self.current_token {
                    Token::Keyword(kw) => kw.clone(),
                    _ => "always".to_string(),
                };
                self.advance(); // consume keyword
                
                let mut event_control = None;
                if self.current_token == Token::Symbol("@".to_string()) {
                    self.advance();
                    if self.current_token == Token::Symbol("(".to_string()) {
                        self.advance();
                        let mut depth = 1;
                        let mut ec_str = "@(".to_string();
                        while depth > 0 && self.current_token != Token::EOF {
                            match &self.current_token {
                                Token::Symbol(sym) => {
                                    if sym == "(" { depth += 1; }
                                    else if sym == ")" { depth -= 1; }
                                    ec_str.push_str(sym);
                                }
                                Token::Keyword(kw) => { ec_str.push_str(kw); ec_str.push(' '); }
                                Token::Identifier(id) => { ec_str.push_str(id); ec_str.push(' '); }
                                Token::Number(num) => { ec_str.push_str(num); ec_str.push(' '); }
                                _ => {}
                            }
                            self.advance();
                        }
                        event_control = Some(ec_str.trim().to_string());
                    } else if self.current_token == Token::Symbol("*".to_string()) {
                        self.advance();
                        event_control = Some("@*".to_string());
                    }
                }
                
                if let Some(body) = self.parse_statement() {
                    always_blocks.push(AlwaysBlockNode {
                        kind,
                        event_control,
                        body,
                    });
                }
            } else if self.is_keyword("assign") {
                self.advance(); // consume 'assign'
                if let Some(lhs) = self.parse_expression() {
                    if self.current_token == Token::Symbol("=".to_string()) {
                        self.advance(); // consume '='
                        if let Some(rhs) = self.parse_expression() {
                            continuous_assigns.push((lhs, rhs));
                        }
                    }
                }
                if self.current_token == Token::Symbol(";".to_string()) {
                    self.advance();
                }
            } else if let Token::Identifier(mod_name) = self.current_token.clone() {
                let has_params = self.peek() == &Token::Symbol("#".to_string());
                let has_direct_inst = matches!(self.peek(), Token::Identifier(_)) && self.peek_second() == &Token::Symbol("(".to_string());
                
                if has_params || has_direct_inst {
                    self.advance(); // consume mod_name
                    
                    let mut parameter_overrides = Vec::new();
                    if self.current_token == Token::Symbol("#".to_string()) {
                        self.advance(); // consume '#'
                        if self.current_token == Token::Symbol("(".to_string()) {
                            self.advance(); // consume '('
                            while self.current_token != Token::Symbol(")".to_string()) && self.current_token != Token::EOF {
                                if self.current_token == Token::Symbol(".".to_string()) {
                                    self.advance(); // consume '.'
                                    let param_name = match self.current_token.clone() {
                                        Token::Identifier(id) => id,
                                        _ => break,
                                    };
                                    self.advance(); // consume param_name
                                    if self.current_token == Token::Symbol("(".to_string()) {
                                        self.advance(); // consume '('
                                        if let Some(expr) = self.parse_expression() {
                                            parameter_overrides.push((Some(param_name), expr));
                                        }
                                        if self.current_token == Token::Symbol(")".to_string()) {
                                            self.advance();
                                        }
                                    }
                                } else {
                                    if let Some(expr) = self.parse_expression() {
                                        parameter_overrides.push((None, expr));
                                    }
                                }
                                if self.current_token == Token::Symbol(",".to_string()) {
                                    self.advance();
                                }
                            }
                            if self.current_token == Token::Symbol(")".to_string()) {
                                self.advance();
                            }
                        }
                    }
                    
                    if let Token::Identifier(inst_name) = self.current_token.clone() {
                        self.advance(); // consume inst_name
                        if self.current_token == Token::Symbol("(".to_string()) {
                            self.advance(); // consume '('
                            
                            let mut connections = Vec::new();
                            while self.current_token != Token::Symbol(")".to_string()) && self.current_token != Token::EOF {
                                if self.current_token == Token::Symbol(".".to_string()) {
                                    self.advance(); // consume '.'
                                    let port_name = match self.current_token.clone() {
                                        Token::Identifier(id) => id,
                                        _ => break,
                                    };
                                    self.advance(); // consume port_name
                                    let mut expr = ExprNode::Variable(port_name.clone());
                                    if self.current_token == Token::Symbol("(".to_string()) {
                                        self.advance(); // consume '('
                                        if let Some(e) = self.parse_expression() {
                                            expr = e;
                                        }
                                        if self.current_token == Token::Symbol(")".to_string()) {
                                            self.advance();
                                        }
                                    }
                                    connections.push((port_name, expr));
                                } else {
                                    if let Some(expr) = self.parse_expression() {
                                        connections.push((format!("port_{}", connections.len()), expr));
                                    }
                                }
                                if self.current_token == Token::Symbol(",".to_string()) {
                                    self.advance();
                                }
                            }
                            if self.current_token == Token::Symbol(")".to_string()) {
                                self.advance();
                            }
                            if self.current_token == Token::Symbol(";".to_string()) {
                                self.advance();
                            }
                            instances.push(ModuleInstanceNode {
                                module_name: mod_name,
                                instance_name: inst_name,
                                connections,
                                parameter_overrides,
                            });
                        }
                    }
                } else {
                    self.advance();
                }
            } else {
                self.advance();
            }
        }

        if self.is_keyword("endmodule") {
            self.advance(); // consume 'endmodule'
        }

        Some(ModuleNode {
            name,
            ports,
            initial_blocks,
            always_blocks,
            continuous_assigns,
            instances,
            parameters,
            generates,
        })
    }

    pub fn parse_generate_element(&mut self) -> Option<GenerateElement> {
        if self.is_keyword("parameter") || self.is_keyword("localparam") {
            let decl_params = self.parse_parameter_declaration();
            if !decl_params.is_empty() {
                return Some(GenerateElement::Parameter(decl_params[0].clone()));
            }
        } else if self.is_keyword("initial") {
            self.advance();
            if let Some(stmt) = self.parse_statement() {
                let stmts = match stmt {
                    StmtNode::BeginEnd(v) => v,
                    other => vec![other],
                };
                return Some(GenerateElement::Initial(stmts));
            }
        } else if self.is_keyword("always") || self.is_keyword("always_comb") || self.is_keyword("always_ff") || self.is_keyword("always_latch") {
            let kind = match &self.current_token {
                Token::Keyword(kw) => kw.clone(),
                _ => "always".to_string(),
            };
            self.advance();
            let mut event_control = None;
            if self.current_token == Token::Symbol("@".to_string()) {
                self.advance();
                if self.current_token == Token::Symbol("(".to_string()) {
                    self.advance();
                    let mut depth = 1;
                    let mut ec_str = "@(".to_string();
                    while depth > 0 && self.current_token != Token::EOF {
                        match &self.current_token {
                            Token::Symbol(sym) => {
                                if sym == "(" { depth += 1; }
                                else if sym == ")" { depth -= 1; }
                                ec_str.push_str(sym);
                            }
                            Token::Keyword(kw) => { ec_str.push_str(kw); ec_str.push(' '); }
                            Token::Identifier(id) => { ec_str.push_str(id); ec_str.push(' '); }
                            Token::Number(num) => { ec_str.push_str(num); ec_str.push(' '); }
                            _ => {}
                        }
                        self.advance();
                    }
                    event_control = Some(ec_str.trim().to_string());
                } else if self.current_token == Token::Symbol("*".to_string()) {
                    self.advance();
                    event_control = Some("@*".to_string());
                }
            }
            if let Some(body) = self.parse_statement() {
                return Some(GenerateElement::Always(AlwaysBlockNode { kind, event_control, body }));
            }
        } else if self.is_keyword("assign") {
            self.advance();
            if let Some(lhs) = self.parse_expression() {
                if self.current_token == Token::Symbol("=".to_string()) {
                    self.advance();
                    if let Some(rhs) = self.parse_expression() {
                        if self.current_token == Token::Symbol(";".to_string()) {
                            self.advance();
                        }
                        return Some(GenerateElement::Assign(lhs, rhs));
                    }
                }
            }
        } else if self.is_keyword("if") {
            if let Some(gen) = self.parse_generate_if() {
                return Some(GenerateElement::Generate(Box::new(gen)));
            }
        } else if self.is_keyword("for") {
            if let Some(gen) = self.parse_generate_for() {
                return Some(GenerateElement::Generate(Box::new(gen)));
            }
        } else if let Token::Identifier(mod_name) = self.current_token.clone() {
            let has_params = self.peek() == &Token::Symbol("#".to_string());
            let has_direct_inst = matches!(self.peek(), Token::Identifier(_)) && self.peek_second() == &Token::Symbol("(".to_string());
            if has_params || has_direct_inst {
                self.advance(); // consume mod_name
                let mut parameter_overrides = Vec::new();
                if self.current_token == Token::Symbol("#".to_string()) {
                    self.advance(); // consume '#'
                    if self.current_token == Token::Symbol("(".to_string()) {
                        self.advance(); // consume '('
                        while self.current_token != Token::Symbol(")".to_string()) && self.current_token != Token::EOF {
                            if self.current_token == Token::Symbol(".".to_string()) {
                                self.advance();
                                let param_name = match self.current_token.clone() {
                                    Token::Identifier(id) => id,
                                    _ => break,
                                };
                                self.advance();
                                if self.current_token == Token::Symbol("(".to_string()) {
                                    self.advance();
                                    if let Some(expr) = self.parse_expression() {
                                        parameter_overrides.push((Some(param_name), expr));
                                    }
                                    if self.current_token == Token::Symbol(")".to_string()) {
                                        self.advance();
                                    }
                                }
                            } else {
                                if let Some(expr) = self.parse_expression() {
                                    parameter_overrides.push((None, expr));
                                }
                            }
                            if self.current_token == Token::Symbol(",".to_string()) {
                                self.advance();
                            }
                        }
                        if self.current_token == Token::Symbol(")".to_string()) {
                            self.advance();
                        }
                    }
                }
                
                if let Token::Identifier(inst_name) = self.current_token.clone() {
                    self.advance(); // consume inst_name
                    if self.current_token == Token::Symbol("(".to_string()) {
                        self.advance();
                        let mut connections = Vec::new();
                        while self.current_token != Token::Symbol(")".to_string()) && self.current_token != Token::EOF {
                            if self.current_token == Token::Symbol(".".to_string()) {
                                self.advance();
                                let port_name = match self.current_token.clone() {
                                    Token::Identifier(id) => id,
                                    _ => break,
                                };
                                self.advance();
                                let mut expr = ExprNode::Variable(port_name.clone());
                                if self.current_token == Token::Symbol("(".to_string()) {
                                    self.advance();
                                    if let Some(e) = self.parse_expression() {
                                        expr = e;
                                    }
                                    if self.current_token == Token::Symbol(")".to_string()) {
                                        self.advance();
                                    }
                                }
                                connections.push((port_name, expr));
                            } else {
                                if let Some(expr) = self.parse_expression() {
                                    connections.push((format!("port_{}", connections.len()), expr));
                                }
                            }
                            if self.current_token == Token::Symbol(",".to_string()) {
                                self.advance();
                            }
                        }
                        if self.current_token == Token::Symbol(")".to_string()) {
                            self.advance();
                        }
                        if self.current_token == Token::Symbol(";".to_string()) {
                            self.advance();
                        }
                        return Some(GenerateElement::Instance(ModuleInstanceNode {
                            module_name: mod_name,
                            instance_name: inst_name,
                            connections,
                            parameter_overrides,
                        }));
                    }
                }
            }
        }
        None
    }

    pub fn parse_generate_if(&mut self) -> Option<GenerateNode> {
        if !self.is_keyword("if") { return None; }
        self.advance(); // consume 'if'
        
        let mut has_paren = false;
        if self.current_token == Token::Symbol("(".to_string()) {
            self.advance();
            has_paren = true;
        }
        let cond = self.parse_expression()?;
        if has_paren && self.current_token == Token::Symbol(")".to_string()) {
            self.advance();
        }
        
        // Parse then branch
        let mut then_branch = Vec::new();
        let mut has_begin = false;
        if self.is_keyword("begin") {
            self.advance();
            has_begin = true;
            if self.current_token == Token::Symbol(":".to_string()) {
                self.advance();
                if let Token::Identifier(_) = self.current_token {
                    self.advance(); // skip label
                }
            }
        }
        
        if has_begin {
            while !self.is_keyword("end") && self.current_token != Token::EOF {
                if let Some(elem) = self.parse_generate_element() {
                    then_branch.push(elem);
                } else {
                    self.advance();
                }
            }
            if self.is_keyword("end") {
                self.advance();
            }
        } else {
            if let Some(elem) = self.parse_generate_element() {
                then_branch.push(elem);
            }
        }
        
        // Parse optional else branch
        let mut else_branch = None;
        if self.is_keyword("else") {
            self.advance();
            let mut else_elems = Vec::new();
            let mut else_begin = false;
            if self.is_keyword("begin") {
                self.advance();
                else_begin = true;
                if self.current_token == Token::Symbol(":".to_string()) {
                    self.advance();
                    if let Token::Identifier(_) = self.current_token {
                        self.advance(); // skip label
                    }
                }
            }
            
            if else_begin {
                while !self.is_keyword("end") && self.current_token != Token::EOF {
                    if let Some(elem) = self.parse_generate_element() {
                        else_elems.push(elem);
                    } else {
                        self.advance();
                    }
                }
                if self.is_keyword("end") {
                    self.advance();
                }
            } else {
                if let Some(elem) = self.parse_generate_element() {
                    else_elems.push(elem);
                }
            }
            else_branch = Some(else_elems);
        }
        
        Some(GenerateNode {
            cond: Some(cond),
            loop_var: None,
            loop_start: None,
            loop_end: None,
            then_branch,
            else_branch,
        })
    }

    pub fn parse_generate_for(&mut self) -> Option<GenerateNode> {
        if !self.is_keyword("for") { return None; }
        self.advance(); // consume 'for'
        
        if self.current_token == Token::Symbol("(".to_string()) {
            self.advance();
        }
        
        // Parse optional 'genvar'
        if self.is_keyword("genvar") {
            self.advance();
        }
        
        let mut loop_var = String::new();
        if let Token::Identifier(id) = self.current_token.clone() {
            loop_var = id;
            self.advance();
        }
        
        if self.current_token == Token::Symbol("=".to_string()) {
            self.advance();
        }
        
        let loop_start = self.parse_expression()?;
        
        if self.current_token == Token::Symbol(";".to_string()) {
            self.advance();
        }
        
        let loop_cond = self.parse_expression()?;
        let loop_end = match loop_cond {
            ExprNode::BinaryOp { op, rhs, .. } if op == "<" || op == "<=" => *rhs,
            other => other,
        };
        
        if self.current_token == Token::Symbol(";".to_string()) {
            self.advance();
        }
        
        // Loop step (e.g. i = i + 1)
        while self.current_token != Token::Symbol(")".to_string()) && self.current_token != Token::EOF {
            self.advance();
        }
        if self.current_token == Token::Symbol(")".to_string()) {
            self.advance();
        }
        
        // Parse loop body
        let mut then_branch = Vec::new();
        let mut has_begin = false;
        if self.is_keyword("begin") {
            self.advance();
            has_begin = true;
            if self.current_token == Token::Symbol(":".to_string()) {
                self.advance();
                if let Token::Identifier(_) = self.current_token {
                    self.advance();
                }
            }
        }
        
        if has_begin {
            while !self.is_keyword("end") && self.current_token != Token::EOF {
                if let Some(elem) = self.parse_generate_element() {
                    then_branch.push(elem);
                } else {
                    self.advance();
                }
            }
            if self.is_keyword("end") {
                self.advance();
            }
        } else {
            if let Some(elem) = self.parse_generate_element() {
                then_branch.push(elem);
            }
        }
        
        Some(GenerateNode {
            cond: None,
            loop_var: Some(loop_var),
            loop_start: Some(loop_start),
            loop_end: Some(loop_end),
            then_branch,
            else_branch: None,
        })
    }

    pub fn parse_class(&mut self) -> Option<ClassNode> {
        if !self.is_keyword("class") { return None; }
        self.advance(); // consume 'class'

        let mut name = match self.current_token.clone() {
            Token::Identifier(n) => n,
            _ => return None,
        };
        self.advance(); // consume class name
        let mut parameters = self.parse_parameter_list();

        if let Some(ref pkg) = self.current_package {
            name = format!("{}::{}", pkg, name);
        }

        let mut class_node = ClassNode::new(&name);

        // Capture Inheritance
        if self.is_keyword("extends") {
            self.advance();
            let mut is_first = true;
            loop {
                if let Token::Identifier(mut p) = self.current_token.clone() {
                    self.advance();
                    let params = self.parse_parameter_list();
                    if let Some(ref pkg) = self.current_package {
                        if !p.contains("::") {
                            p = format!("{}::{}", pkg, p);
                        }
                    }
                    if is_first {
                        class_node.parent_class = Some(p);
                        if !params.is_empty() {
                            class_node.parent_class_parameters = Some(params);
                        }
                        is_first = false;
                    } else {
                        class_node.implements_classes.push(p);
                        class_node.implements_classes_parameters.push(params);
                    }
                } else {
                    break;
                }
                
                if let Token::Symbol(ref sym) = self.current_token {
                    if sym == "," {
                        self.advance();
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
        }

        // Capture implements
        if self.is_keyword("implements") {
            self.advance();
            loop {
                if let Token::Identifier(mut imp_class) = self.current_token.clone() {
                    self.advance();
                    let params = self.parse_parameter_list();
                    if let Some(ref pkg) = self.current_package {
                        if !imp_class.contains("::") {
                            imp_class = format!("{}::{}", pkg, imp_class);
                        }
                    }
                    class_node.implements_classes.push(imp_class);
                    class_node.implements_classes_parameters.push(params);
                } else {
                    break;
                }
                
                if let Token::Symbol(ref sym) = self.current_token {
                    if sym == "," {
                        self.advance();
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
        }

        // Consume potential class declaration semicolon
        if let Token::Symbol(sym) = self.current_token.clone() {
            if sym == ";" { self.advance(); }
        }

        // Body Parsing
        while !self.is_keyword("endclass") && self.current_token != Token::EOF {
            let mut _is_virtual = false;
            let mut is_pure = false;
            let mut is_extern = false;
            
            while let Token::Keyword(ref kw) = self.current_token {
                if kw == "virtual" {
                    _is_virtual = true;
                    self.advance();
                } else if kw == "pure" {
                    is_pure = true;
                    self.advance();
                } else if kw == "extern" {
                    is_extern = true;
                    self.advance();
                } else if kw == "local" || kw == "protected" || kw == "static" || kw == "const" {
                    self.advance();
                } else {
                    break;
                }
            }

            let token = self.current_token.clone(); 
            match token {
                Token::Keyword(kw) if kw == "class" => {
                    if let Some(mut inner_class) = self.parse_class() {
                        let outer_name = class_node.name.clone();
                        let inner_name = if inner_class.name.contains("::") {
                            if let Some(idx) = inner_class.name.rfind("::") {
                                inner_class.name[idx + 2..].to_string()
                            } else {
                                inner_class.name.clone()
                            }
                        } else {
                            inner_class.name.clone()
                        };
                        inner_class.name = format!("{}::{}", outer_name, inner_name);
                        class_node.nested_classes.push(inner_class.clone());
                        self.anonymous_types.push(ASTNode::Class(inner_class));
                    }
                }
                Token::Keyword(kw) if kw == "parameter" || kw == "localparam" => {
                    let decl_params = self.parse_parameter_declaration();
                    parameters.extend(decl_params);
                }
                Token::Keyword(kw) if kw == "constraint" => {
                    self.advance();
                    if let Token::Identifier(c_name) = self.current_token.clone() {
                        self.advance();
                        let mut exprs = Vec::new();
                        if let Token::Symbol(open) = self.current_token.clone() {
                            if open == "{" {
                                self.advance();
                                while self.current_token != Token::Symbol("}".to_string()) && self.current_token != Token::EOF {
                                    if let Some(expr) = self.parse_expression() {
                                        exprs.push(expr);
                                    } else {
                                        self.advance();
                                    }
                                    if let Token::Symbol(semi) = self.current_token.clone() {
                                        if semi == ";" { self.advance(); }
                                    }
                                }
                                if self.current_token == Token::Symbol("}".to_string()) {
                                    self.advance();
                                }
                            }
                        }
                        class_node.constraints.push(ConstraintNode { name: c_name, exprs });
                    }
                }
                Token::Keyword(kw) if kw == "typedef" || kw == "import" || kw == "extern" => {
                    self.advance();
                    while self.current_token != Token::Symbol(";".to_string()) && self.current_token != Token::EOF {
                        self.advance();
                    }
                    if self.current_token == Token::Symbol(";".to_string()) {
                        self.advance();
                    }
                }
                Token::Keyword(kw) if kw == "struct" || kw == "union" => {
                    let is_struct = kw == "struct";
                    let is_union = kw == "union";
                    self.advance(); // consume 'struct' or 'union'
                    
                    let mut is_packed = false;
                    if self.is_keyword("packed") {
                        is_packed = true;
                        self.advance();
                    }
                    if self.is_keyword("tagged") {
                        self.advance();
                    }
                    
                    let fields = self.parse_struct_or_union_fields();
                    
                    if let Token::Identifier(var_name) = self.current_token.clone() {
                        self.advance();
                        
                        let anon_type_name = format!("_anon_{}_{}", if is_struct { "struct" } else { "union" }, self.anonymous_types.len());
                        let mut anon_class = ClassNode::new(&anon_type_name);
                        anon_class.variables = fields;
                        anon_class.is_struct = is_struct;
                        anon_class.is_union = is_union;
                        anon_class.is_packed = is_packed;
                        self.anonymous_types.push(ASTNode::Class(anon_class));
                        
                        class_node.variables.push(VariableNode {
                            name: var_name,
                            data_type: anon_type_name,
                            is_rand: false,
                            array_size: None,
                            is_associative: false,
                        });
                        
                        if let Token::Symbol(semi) = self.current_token.clone() {
                            if semi == ";" { self.advance(); }
                        }
                    }
                }
                // Variable Parsing
                Token::Keyword(kw) if kw == "rand" || kw == "randc" => {
                    self.advance();
                    let mut data_type = "int".to_string();
                    if let Token::Keyword(t) = self.current_token.clone() {
                        data_type = t;
                        self.advance();
                    } else if let Token::Identifier(t) = self.current_token.clone() {
                        data_type = t;
                        self.advance();
                    }
                    if let Token::Identifier(name) = self.current_token.clone() {
                        self.advance();
                        let mut array_size = None;
                        let mut is_associative = false;
                        if let Token::Symbol(sym) = self.current_token.clone() {
                            if sym == "[" {
                                self.advance();
                                let mut size_parsed = false;
                                match self.current_token.clone() {
                                    Token::Number(num_str) => {
                                        if let Ok(size) = num_str.parse::<usize>() {
                                            array_size = Some(size);
                                            size_parsed = true;
                                        }
                                        self.advance();
                                    }
                                    Token::Identifier(ref id) | Token::Keyword(ref id) => {
                                        if id == "string" || id == "int" || id == "integer" {
                                            is_associative = true;
                                        }
                                        self.advance();
                                    }
                                    Token::Symbol(ref sym) => {
                                        if sym == "*" {
                                            is_associative = true;
                                            self.advance();
                                        } else if sym == "$" {
                                            self.advance();
                                        }
                                    }
                                    _ => {}
                                }
                                if !size_parsed {
                                    array_size = Some(0);
                                }
                                if let Token::Symbol(close) = self.current_token.clone() {
                                    if close == "]" { self.advance(); }
                                }
                            }
                        }
                        class_node.variables.push(VariableNode { name, data_type, is_rand: true, array_size, is_associative });
                        if let Token::Symbol(semi) = self.current_token.clone() {
                            if semi == ";" { self.advance(); }
                        }
                    }
                }
                Token::Keyword(kw) if kw == "int" || kw == "logic" || kw == "bit" || kw == "event" || kw == "mailbox" || kw == "semaphore" || kw == "string" => {
                    let data_type = kw;
                    self.advance();
                    if let Token::Identifier(name) = self.current_token.clone() {
                        self.advance();
                        let mut array_size = None;
                        let mut is_associative = false;
                        if let Token::Symbol(sym) = self.current_token.clone() {
                            if sym == "[" {
                                self.advance();
                                let mut size_parsed = false;
                                match self.current_token.clone() {
                                    Token::Number(num_str) => {
                                        if let Ok(size) = num_str.parse::<usize>() {
                                            array_size = Some(size);
                                            size_parsed = true;
                                        }
                                        self.advance();
                                    }
                                    Token::Identifier(ref id) | Token::Keyword(ref id) => {
                                        if id == "string" || id == "int" || id == "integer" {
                                            is_associative = true;
                                        }
                                        self.advance();
                                    }
                                    Token::Symbol(ref sym) => {
                                        if sym == "*" {
                                            is_associative = true;
                                            self.advance();
                                        } else if sym == "$" {
                                            self.advance();
                                        }
                                    }
                                    _ => {}
                                }
                                if !size_parsed {
                                    array_size = Some(0);
                                }
                                if let Token::Symbol(close) = self.current_token.clone() {
                                    if close == "]" { self.advance(); }
                                }
                            }
                        }
                        class_node.variables.push(VariableNode { name, data_type, is_rand: false, array_size, is_associative });
                        
                        if let Token::Symbol(semi) = self.current_token.clone() {
                            if semi == ";" { self.advance(); }
                        }
                    }
                }
                Token::Identifier(type_name) => {
                    self.advance();
                    self.consume_parameter_list();
                    if let Token::Identifier(name) = self.current_token.clone() {
                        self.advance();
                        let mut array_size = None;
                        let mut is_associative = false;
                        if let Token::Symbol(sym) = self.current_token.clone() {
                            if sym == "[" {
                                self.advance();
                                let mut size_parsed = false;
                                match self.current_token.clone() {
                                    Token::Number(num_str) => {
                                        if let Ok(size) = num_str.parse::<usize>() {
                                            array_size = Some(size);
                                            size_parsed = true;
                                        }
                                        self.advance();
                                    }
                                    Token::Identifier(ref id) | Token::Keyword(ref id) => {
                                        if id == "string" || id == "int" || id == "integer" {
                                            is_associative = true;
                                        }
                                        self.advance();
                                    }
                                    Token::Symbol(ref sym) => {
                                        if sym == "*" {
                                            is_associative = true;
                                            self.advance();
                                        } else if sym == "$" {
                                            self.advance();
                                        }
                                    }
                                    _ => {}
                                }
                                if !size_parsed {
                                    array_size = Some(0);
                                }
                                if let Token::Symbol(close) = self.current_token.clone() {
                                    if close == "]" { self.advance(); }
                                }
                            }
                        }
                        class_node.variables.push(VariableNode { name, data_type: type_name, is_rand: false, array_size, is_associative });
                        if let Token::Symbol(semi) = self.current_token.clone() {
                            if semi == ";" { self.advance(); }
                        }
                    }
                }
                // Method Parsing (Functions and Tasks)
                Token::Keyword(kw) if kw == "function" || kw == "task" => {
                    let is_task = kw == "task";
                    self.advance();
                    
                    let return_type = if is_task {
                        "void".to_string()
                    } else {
                        if let Token::Keyword(rt) = self.current_token.clone() {
                            self.advance();
                            rt
                        } else if let Token::Identifier(rt) = self.current_token.clone() {
                            self.advance();
                            rt
                        } else {
                            "void".to_string()
                        }
                    };

                    if let Token::Identifier(method_name) = self.current_token.clone() {
                        self.advance(); // consume method name
                        
                        let mut arguments = Vec::new();
                        if let Token::Symbol(open) = self.current_token.clone() {
                            if open == "(" {
                                self.advance();
                                while self.current_token != Token::Symbol(")".to_string()) && self.current_token != Token::EOF {
                                    if let Token::Symbol(comma) = self.current_token.clone() {
                                        if comma == "," {
                                            self.advance();
                                            continue;
                                        }
                                    }
                                    let mut _arg_type = String::new();
                                    if let Token::Keyword(t) = self.current_token.clone() {
                                        _arg_type = t;
                                        self.advance();
                                    } else if let Token::Identifier(t) = self.current_token.clone() {
                                        _arg_type = t;
                                        self.advance();
                                    }
                                    if let Token::Identifier(arg_name) = self.current_token.clone() {
                                        arguments.push(arg_name);
                                        self.advance();
                                    } else {
                                        self.advance();
                                    }
                                }
                                if self.current_token == Token::Symbol(")".to_string()) {
                                    self.advance();
                                }
                            }
                        }
                        
                        if let Token::Symbol(semi) = self.current_token.clone() {
                            if semi == ";" {
                                self.advance();
                            }
                        }

                        let mut body = Vec::new();
                        if !(is_pure || is_extern || class_node.is_interface_class) {
                            let end_keyword = if is_task { "endtask" } else { "endfunction" };
                            while !self.is_keyword(end_keyword) && self.current_token != Token::EOF {
                                if let Some(stmt) = self.parse_statement() {
                                    body.push(stmt);
                                } else {
                                    self.advance();
                                }
                            }
                            if self.is_keyword(end_keyword) {
                                self.advance(); // consume endfunction/endtask
                            }
                        }
                        
                        class_node.methods.push(MethodNode {
                            return_type,
                            method_name,
                            arguments,
                            body,
                        });
                    }
                }
                _ => self.advance(),
            }
        }

        if self.is_keyword("endclass") {
            self.advance();
        }

        class_node.parameters = parameters;
        Some(class_node)
    }

    pub fn parse_statement(&mut self) -> Option<StmtNode> {
        if self.is_keyword("while") {
            self.advance(); // consume 'while'
            let mut has_paren = false;
            if let Token::Symbol(sym) = self.current_token.clone() {
                if sym == "(" {
                    self.advance();
                    has_paren = true;
                }
            }
            let cond = match self.parse_expression() {
                Some(c) => c,
                None => return None,
            };
            if has_paren {
                if let Token::Symbol(sym) = self.current_token.clone() {
                    if sym == ")" {
                        self.advance();
                    }
                }
            }
            let body = match self.parse_statement() {
                Some(s) => s,
                None => StmtNode::Empty,
            };
            return Some(StmtNode::While {
                cond,
                body: Box::new(body),
            });
        }

        if self.is_keyword("forever") {
            self.advance(); // consume 'forever'
            let body = match self.parse_statement() {
                Some(s) => s,
                None => StmtNode::Empty,
            };
            return Some(StmtNode::Forever(Box::new(body)));
        }

        if self.is_keyword("repeat") {
            self.advance(); // consume 'repeat'
            let mut has_paren = false;
            if let Token::Symbol(sym) = self.current_token.clone() {
                if sym == "(" {
                    self.advance();
                    has_paren = true;
                }
            }
            let count = match self.parse_expression() {
                Some(c) => c,
                None => return None,
            };
            if has_paren {
                if let Token::Symbol(sym) = self.current_token.clone() {
                    if sym == ")" {
                        self.advance();
                    }
                }
            }
            let body = match self.parse_statement() {
                Some(s) => s,
                None => StmtNode::Empty,
            };
            return Some(StmtNode::Repeat {
                count,
                body: Box::new(body),
            });
        }

        if self.is_keyword("case") {
            self.advance(); // consume 'case'
            let mut has_paren = false;
            if let Token::Symbol(sym) = self.current_token.clone() {
                if sym == "(" {
                    self.advance();
                    has_paren = true;
                }
            }
            let expr = match self.parse_expression() {
                Some(e) => e,
                None => return None,
            };
            if has_paren {
                if let Token::Symbol(sym) = self.current_token.clone() {
                    if sym == ")" {
                        self.advance();
                    }
                }
            }
            
            let mut items = Vec::new();
            let mut default = None;
            
            while !self.is_keyword("endcase") && self.current_token != Token::EOF {
                if self.is_keyword("default") {
                    self.advance(); // consume 'default'
                    if let Token::Symbol(sym) = self.current_token.clone() {
                        if sym == ":" {
                            self.advance();
                        }
                    }
                    let stmt = match self.parse_statement() {
                        Some(s) => s,
                        None => StmtNode::Empty,
                    };
                    default = Some(Box::new(stmt));
                } else {
                    let mut conds = Vec::new();
                    loop {
                        if let Some(cond) = self.parse_expression() {
                            conds.push(cond);
                        }
                        if let Token::Symbol(sym) = self.current_token.clone() {
                            if sym == "," {
                                self.advance();
                                continue;
                            }
                        }
                        break;
                    }
                    if conds.is_empty() {
                        self.advance();
                        continue;
                    }
                    if let Token::Symbol(sym) = self.current_token.clone() {
                        if sym == ":" {
                            self.advance();
                        }
                    }
                    let stmt = match self.parse_statement() {
                        Some(s) => s,
                        None => StmtNode::Empty,
                    };
                    items.push((conds, stmt));
                }
            }
            if self.is_keyword("endcase") {
                self.advance(); // consume 'endcase'
            }
            return Some(StmtNode::Case {
                expr,
                items,
                default,
            });
        }

        if self.is_keyword("for") {
            self.advance(); // consume 'for'
            if let Token::Symbol(sym) = self.current_token.clone() {
                if sym == "(" { self.advance(); }
            }
            if self.is_keyword("int") || self.is_keyword("logic") || self.is_keyword("bit") {
                self.advance();
            }
            let init = match self.parse_statement() {
                Some(s) => s,
                None => StmtNode::Empty,
            };
            let cond = match self.parse_expression() {
                Some(c) => c,
                None => ExprNode::Literal("1".to_string()),
            };
            if let Token::Symbol(sym) = self.current_token.clone() {
                if sym == ";" { self.advance(); }
            }
            let step = match self.parse_statement() {
                Some(s) => s,
                None => StmtNode::Empty,
            };
            if let Token::Symbol(sym) = self.current_token.clone() {
                if sym == ")" { self.advance(); }
            }
            let body = match self.parse_statement() {
                Some(s) => s,
                None => StmtNode::Empty,
            };
            return Some(StmtNode::For {
                init: Box::new(init),
                cond,
                step: Box::new(step),
                body: Box::new(body),
            });
        }

        if self.is_keyword("assert") {
            self.advance(); // consume 'assert'
            if self.is_keyword("property") {
                self.advance(); // consume 'property'
                let mut has_paren = false;
                if self.current_token == Token::Symbol("(".to_string()) {
                    self.advance();
                    has_paren = true;
                }
                
                // Parse clock event, e.g. "@(posedge clk)"
                let mut clock = String::new();
                if self.current_token == Token::Symbol("@".to_string()) {
                    clock.push('@');
                    self.advance();
                    if self.current_token == Token::Symbol("(".to_string()) {
                        clock.push('(');
                        self.advance();
                        let mut depth = 1;
                        while depth > 0 && self.current_token != Token::EOF {
                            let token_str = match &self.current_token {
                                Token::Symbol(s) => {
                                    if s == "(" { depth += 1; }
                                    else if s == ")" { depth -= 1; }
                                    s.clone()
                                }
                                Token::Keyword(kw) => kw.clone(),
                                Token::Identifier(id) => id.clone(),
                                _ => " ".to_string(), // placeholder
                            };
                            if depth > 0 {
                                clock.push_str(&token_str);
                                clock.push(' ');
                            }
                            self.advance();
                        }
                        clock.push(')');
                    }
                }
                
                let cond = match self.parse_expression() {
                    Some(c) => c,
                    None => return None,
                };
                
                if has_paren {
                    if self.current_token == Token::Symbol(")".to_string()) {
                        self.advance();
                    }
                }
                
                let mut success_block = None;
                if self.current_token != Token::Symbol(";".to_string()) && !self.is_keyword("else") && self.current_token != Token::EOF {
                    success_block = self.parse_statement();
                }
                let mut fail_block = None;
                if self.is_keyword("else") {
                    self.advance(); // consume 'else'
                    fail_block = self.parse_statement();
                } else {
                    if self.current_token == Token::Symbol(";".to_string()) {
                        self.advance();
                    }
                }
                
                return Some(StmtNode::ConcurrentAssert {
                    clock,
                    cond,
                    success_block: success_block.map(Box::new),
                    fail_block: fail_block.map(Box::new),
                });
            }
            
            let mut has_paren = false;
            if let Token::Symbol(sym) = self.current_token.clone() {
                if sym == "(" {
                    self.advance();
                    has_paren = true;
                }
            }
            let cond = match self.parse_expression() {
                Some(c) => c,
                None => return None,
            };
            if has_paren {
                if let Token::Symbol(sym) = self.current_token.clone() {
                    if sym == ")" {
                        self.advance();
                    }
                }
            }
            let mut success_block = None;
            if self.current_token != Token::Symbol(";".to_string()) && !self.is_keyword("else") && self.current_token != Token::EOF {
                success_block = self.parse_statement();
            }
            let mut fail_block = None;
            if self.is_keyword("else") {
                self.advance(); // consume 'else'
                fail_block = self.parse_statement();
            } else {
                if let Token::Symbol(semi) = self.current_token.clone() {
                    if semi == ";" {
                        self.advance();
                    }
                }
            }
            return Some(StmtNode::Assert {
                cond,
                success_block: success_block.map(Box::new),
                fail_block: fail_block.map(Box::new),
            });
        }

        if self.is_keyword("if") {
            self.advance(); // consume 'if'
            let mut has_paren = false;
            if let Token::Symbol(sym) = self.current_token.clone() {
                if sym == "(" {
                    self.advance();
                    has_paren = true;
                }
            }
            let cond = match self.parse_expression() {
                Some(c) => c,
                None => return None,
            };
            if has_paren {
                if let Token::Symbol(sym) = self.current_token.clone() {
                    if sym == ")" {
                        self.advance();
                    }
                }
            }
            let then_branch = match self.parse_statement() {
                Some(s) => s,
                None => StmtNode::Empty,
            };
            let mut else_branch = None;
            if self.is_keyword("else") {
                self.advance(); // consume 'else'
                if let Some(s) = self.parse_statement() {
                    else_branch = Some(s);
                }
            }
            return Some(StmtNode::If {
                cond,
                then_branch: Box::new(then_branch),
                else_branch: else_branch.map(Box::new),
            });
        }

        if self.is_keyword("begin") {
            self.advance(); // consume 'begin'
            let mut stmts = Vec::new();
            while !self.is_keyword("end") && self.current_token != Token::EOF {
                if let Some(s) = self.parse_statement() {
                    stmts.push(s);
                } else {
                    self.advance();
                }
            }
            if self.is_keyword("end") {
                self.advance(); // consume 'end'
            }
            return Some(StmtNode::BeginEnd(stmts));
        }

        if self.is_keyword("fork") {
            self.advance(); // consume 'fork'
            let mut stmts = Vec::new();
            while !self.is_keyword("join") && self.current_token != Token::EOF {
                if let Some(s) = self.parse_statement() {
                    stmts.push(s);
                } else {
                    self.advance();
                }
            }
            if self.is_keyword("join") {
                self.advance(); // consume 'join'
            }
            return Some(StmtNode::Fork(stmts));
        }

        if let Token::Symbol(sym) = self.current_token.clone() {
            if sym == "##" {
                self.advance(); // consume '##'
                let count = match self.current_token.clone() {
                    Token::Number(n) => {
                        self.advance();
                        n.parse::<usize>().unwrap_or(1)
                    }
                    Token::Identifier(id) => {
                        self.advance();
                        id.parse::<usize>().unwrap_or(1)
                    }
                    _ => 1,
                };
                if let Token::Symbol(semi) = self.current_token.clone() {
                    if semi == ";" {
                        self.advance();
                    }
                }
                return Some(StmtNode::ClockDelay(count));
            }

            if sym == "#" {
                self.advance(); // consume '#'
                let delay_val = match self.current_token.clone() {
                    Token::Number(n) => {
                        self.advance();
                        n.parse::<u64>().unwrap_or(0)
                    }
                    _ => 0,
                };
                if let Token::Symbol(semi) = self.current_token.clone() {
                    if semi == ";" {
                        self.advance();
                    }
                }
                return Some(StmtNode::Delay(delay_val));
            }

            if sym == "@" {
                self.advance(); // consume '@'
                let mut has_paren = false;
                if let Token::Symbol(p) = self.current_token.clone() {
                    if p == "(" {
                        self.advance();
                        has_paren = true;
                    }
                }
                let event_name = match self.current_token.clone() {
                    Token::Identifier(id) => {
                        self.advance();
                        id
                    }
                    _ => String::new(),
                };
                if has_paren {
                    if let Token::Symbol(p) = self.current_token.clone() {
                        if p == ")" {
                            self.advance();
                        }
                    }
                }
                if let Token::Symbol(semi) = self.current_token.clone() {
                    if semi == ";" {
                        self.advance();
                    }
                }
                return Some(StmtNode::WaitEvent(event_name));
            }

            if sym == "->" {
                self.advance(); // consume '->'
                let event_name = match self.current_token.clone() {
                    Token::Identifier(id) => {
                        self.advance();
                        id
                    }
                    _ => String::new(),
                };
                if let Token::Symbol(semi) = self.current_token.clone() {
                    if semi == ";" {
                        self.advance();
                    }
                }
                return Some(StmtNode::Trigger(event_name));
            }
        }

        match self.current_token.clone() {
            Token::Identifier(id) if id.starts_with('$') => {
                self.advance(); // consume task name
                
                if let Token::Symbol(open) = self.current_token.clone() {
                    if open == "(" {
                        self.advance();
                    }
                }

                let fmt = match self.current_token.clone() {
                    Token::StringLiteral(s) => {
                        self.advance();
                        s
                    }
                    _ => String::new(),
                };

                let mut args = Vec::new();
                while self.current_token != Token::Symbol(")".to_string()) && self.current_token != Token::EOF {
                    if let Token::Symbol(comma) = self.current_token.clone() {
                        if comma == "," {
                            self.advance();
                            continue;
                        }
                    }
                    if let Some(expr) = self.parse_expression() {
                        args.push(expr);
                    } else {
                        self.advance();
                    }
                }

                if let Token::Symbol(close) = self.current_token.clone() {
                    if close == ")" {
                        self.advance();
                    }
                }

                if let Token::Symbol(semi) = self.current_token.clone() {
                    if semi == ";" {
                        self.advance();
                    }
                }

                if id == "$display" {
                    Some(StmtNode::Display { fmt, args })
                } else {
                    Some(StmtNode::Empty)
                }
            }
            ref tok if matches!(tok, Token::Identifier(_)) || matches!(tok, Token::Keyword(kw) if kw == "this" || kw == "super") => {
                let id = match tok {
                    Token::Identifier(s) => s.clone(),
                    Token::Keyword(s) => s.clone(),
                    _ => unreachable!(),
                };
                self.advance();
                self.consume_parameter_list();
                
                let mut lhs_expr = ExprNode::Variable(id.clone());
                while let Token::Symbol(sym) = self.current_token.clone() {
                    if sym == "." {
                        self.advance();
                        if let Token::Identifier(m_name) = self.current_token.clone() {
                            self.advance();
                            self.consume_parameter_list();
                            lhs_expr = ExprNode::MemberSelect {
                                receiver: Box::new(lhs_expr),
                                field: m_name,
                            };
                        } else {
                            break;
                        }
                    } else if sym == "::" {
                        self.advance();
                        if let Token::Identifier(m_name) = self.current_token.clone() {
                            self.advance();
                            self.consume_parameter_list();
                            lhs_expr = ExprNode::ScopeSelect {
                                receiver: Box::new(lhs_expr),
                                member: m_name,
                            };
                        } else {
                            break;
                        }
                    } else if sym == "[" {
                        self.advance();
                        if let Some(index_expr) = self.parse_expression() {
                            if let Token::Symbol(close) = self.current_token.clone() {
                                if close == "]" {
                                    self.advance();
                                }
                            }
                            lhs_expr = ExprNode::ArrayIndex {
                                array: Box::new(lhs_expr),
                                index: Box::new(index_expr),
                            };
                        } else {
                            break;
                        }
                    } else {
                        break;
                    }
                }
                
                let mut is_call = false;
                if let Token::Symbol(sym) = self.current_token.clone() {
                    if sym == "(" {
                        self.advance();
                        is_call = true;
                    }
                }
                
                if is_call {
                    let mut is_static = false;
                    // Extract instance name and method name from lhs_expr
                    let (instance, method_name) = match &lhs_expr {
                        ExprNode::MemberSelect { receiver, field } => {
                            let inst_name = match &**receiver {
                                ExprNode::Variable(name) => Some(name.clone()),
                                _ => None,
                            };
                            (inst_name, field.clone())
                        }
                        ExprNode::ScopeSelect { receiver, member } => {
                            is_static = true;
                            let inst_name = Some(self.get_scope_name(receiver));
                            (inst_name, member.clone())
                        }
                        ExprNode::Variable(name) => (None, name.clone()),
                        _ => (None, String::new()),
                    };
 
                    let mut args = Vec::new();
                    while self.current_token != Token::Symbol(")".to_string()) && self.current_token != Token::EOF {
                        if let Token::Symbol(comma) = self.current_token.clone() {
                            if comma == "," {
                                self.advance();
                                continue;
                            }
                        }
                        if let Some(expr) = self.parse_expression() {
                            args.push(expr);
                        } else {
                            self.advance();
                        }
                    }
                    if let Token::Symbol(close) = self.current_token.clone() {
                        if close == ")" {
                            self.advance();
                        }
                    }
                    if method_name == "constraint_mode" || method_name == "rand_mode" {
                        let is_constraint = method_name == "constraint_mode";
                        let mut base_obj = ExprNode::Variable("this".to_string());
                        let mut target_name = None;

                        if let ExprNode::MemberSelect { receiver, .. } = &lhs_expr {
                            if let ExprNode::MemberSelect { receiver: real_base, field } = &**receiver {
                                base_obj = (**real_base).clone();
                                target_name = Some(field.clone());
                            } else {
                                base_obj = (**receiver).clone();
                            }
                        }

                        let enable = if !args.is_empty() {
                            args[0].clone()
                        } else {
                            ExprNode::Literal("1".to_string())
                        };

                        if let Token::Symbol(semi) = self.current_token.clone() {
                            if semi == ";" {
                                self.advance();
                            }
                        }

                        if is_constraint {
                            return Some(StmtNode::ConstraintMode {
                                instance: base_obj,
                                constraint_name: target_name,
                                enable,
                            });
                        } else {
                            return Some(StmtNode::RandMode {
                                instance: base_obj,
                                variable_name: target_name,
                                enable,
                            });
                        }
                    }

                    if method_name == "randomize" {
                        if let Token::Keyword(ref with_kw) = self.current_token.clone() {
                            if with_kw == "with" {
                                self.advance(); // consume 'with'
                                let mut inline_constraints = Vec::new();
                                if let Token::Symbol(ref open) = self.current_token.clone() {
                                    if open == "{" {
                                        self.advance();
                                        while self.current_token != Token::Symbol("}".to_string()) && self.current_token != Token::EOF {
                                            if let Some(expr) = self.parse_expression() {
                                                inline_constraints.push(expr);
                                            } else {
                                                self.advance();
                                            }
                                            if let Token::Symbol(ref semi) = self.current_token.clone() {
                                                if semi == ";" { self.advance(); }
                                            }
                                        }
                                        if self.current_token == Token::Symbol("}".to_string()) {
                                            self.advance();
                                        }
                                    }
                                }
                                if let Token::Symbol(ref semi) = self.current_token.clone() {
                                    if semi == ";" {
                                        self.advance();
                                    }
                                }
                                return Some(StmtNode::Randomize { instance, inline_constraints });
                            }
                        }
                    }
                    if let Token::Symbol(semi) = self.current_token.clone() {
                        if semi == ";" {
                            self.advance();
                        }
                    }
                    return Some(StmtNode::Call { instance, method_name, args, is_static });
                }
                
                let mut is_assignment = false;
                let mut is_non_blocking = false;
                if let Token::Symbol(op) = self.current_token.clone() {
                    if op == "=" {
                        self.advance();
                        is_assignment = true;
                    } else if op == "<=" {
                        self.advance();
                        is_assignment = true;
                        is_non_blocking = true;
                    }
                }
 
                if is_assignment {
                    if let Some(rhs) = self.parse_expression() {
                        if let Token::Symbol(semi) = self.current_token.clone() {
                            if semi == ";" {
                                self.advance();
                            }
                        }
                        if is_non_blocking {
                            return Some(StmtNode::NonBlockingAssign { lhs: lhs_expr, rhs });
                        } else {
                            return Some(StmtNode::Assign { lhs: lhs_expr, rhs });
                        }
                    }
                }
                None
            }
            _ => None,
        }
    }
 
    pub fn parse_expression(&mut self) -> Option<ExprNode> {
        let lhs = if let Token::Symbol(op) = self.current_token.clone() {
            if op == "!" || op == "~" || op == "-" {
                self.advance();
                let sub_expr = self.parse_expression()?;
                ExprNode::UnaryOp {
                    op,
                    expr: Box::new(sub_expr),
                }
            } else if op == "{" {
                self.advance();
                let first_expr = self.parse_expression()?;
                let is_replication = if let Token::Symbol(ref sym) = self.current_token {
                    sym == "{"
                } else {
                    false
                };

                if is_replication {
                    self.advance();
                    let mut inner_exprs = Vec::new();
                    while self.current_token != Token::Symbol("}".to_string()) && self.current_token != Token::EOF {
                        if let Token::Symbol(ref comma) = self.current_token {
                            if comma == "," {
                                self.advance();
                                continue;
                            }
                        }
                        if let Some(arg) = self.parse_expression() {
                            inner_exprs.push(arg);
                        } else {
                            self.advance();
                        }
                    }
                    if let Token::Symbol(ref sym) = self.current_token {
                        if sym == "}" {
                            self.advance();
                        }
                    }
                    if let Token::Symbol(ref sym) = self.current_token {
                        if sym == "}" {
                            self.advance();
                        }
                    }
                    ExprNode::Replication {
                        count: Box::new(first_expr),
                        concat: Box::new(ExprNode::Concat(inner_exprs)),
                    }
                } else {
                    let mut exprs = vec![first_expr];
                    while self.current_token != Token::Symbol("}".to_string()) && self.current_token != Token::EOF {
                        if let Token::Symbol(ref comma) = self.current_token {
                            if comma == "," {
                                self.advance();
                                continue;
                            }
                        }
                        if let Some(arg) = self.parse_expression() {
                            exprs.push(arg);
                        } else {
                            self.advance();
                        }
                    }
                    if let Token::Symbol(ref sym) = self.current_token {
                        if sym == "}" {
                            self.advance();
                        }
                    }
                    ExprNode::Concat(exprs)
                }
            } else {
                return None;
            }
        } else {
            match self.current_token.clone() {
                Token::Number(n) => {
                    self.advance();
                    ExprNode::Literal(n)
                }
                Token::StringLiteral(s) => {
                    self.advance();
                    ExprNode::Literal(s)
                }
                Token::Identifier(id) => {
                    self.advance();
                    self.consume_parameter_list();
                    ExprNode::Variable(id)
                }
                Token::Keyword(ref id) if id == "this" || id == "super" => {
                    let id = id.clone();
                    self.advance();
                    ExprNode::Variable(id)
                }
                Token::Keyword(kw) if kw == "new" => {
                    self.advance();
                    let mut args = Vec::new();
                    if let Token::Symbol(open) = self.current_token.clone() {
                        if open == "(" {
                            self.advance();
                            while self.current_token != Token::Symbol(")".to_string()) && self.current_token != Token::EOF {
                                if let Token::Symbol(comma) = self.current_token.clone() {
                                    if comma == "," {
                                        self.advance();
                                        continue;
                                    }
                                }
                                if let Some(arg) = self.parse_expression() {
                                    args.push(arg);
                                } else {
                                    self.advance();
                                }
                            }
                            if let Token::Symbol(close) = self.current_token.clone() {
                                if close == ")" {
                                    self.advance();
                                }
                            }
                        }
                    }
                    ExprNode::New(args)
                }
                _ => return None,
            }
        };

        self.parse_expression_tail(lhs)
    }

    pub fn parse_expression_tail(&mut self, mut lhs: ExprNode) -> Option<ExprNode> {
        while let Token::Symbol(sym) = self.current_token.clone() {
            if sym == "." {
                self.advance();
                if let Token::Identifier(m_name) = self.current_token.clone() {
                    self.advance();
                    self.consume_parameter_list();
                    lhs = ExprNode::MemberSelect {
                        receiver: Box::new(lhs),
                        field: m_name,
                    };
                } else {
                    break;
                }
            } else if sym == "::" {
                self.advance();
                if let Token::Identifier(m_name) = self.current_token.clone() {
                    self.advance();
                    self.consume_parameter_list();
                    lhs = ExprNode::ScopeSelect {
                        receiver: Box::new(lhs),
                        member: m_name,
                    };
                } else {
                    break;
                }
            } else if sym == "[" {
                self.advance();
                if let Some(index_expr) = self.parse_expression() {
                    if let Token::Symbol(close) = self.current_token.clone() {
                        if close == "]" {
                            self.advance();
                        }
                    }
                    lhs = ExprNode::ArrayIndex {
                        array: Box::new(lhs),
                        index: Box::new(index_expr),
                    };
                } else {
                    break;
                }
            } else if sym == "(" {
                self.advance();
                let mut args = Vec::new();
                while self.current_token != Token::Symbol(")".to_string()) && self.current_token != Token::EOF {
                    if let Token::Symbol(comma) = self.current_token.clone() {
                        if comma == "," {
                            self.advance();
                            continue;
                        }
                    }
                    if let Some(arg) = self.parse_expression() {
                        args.push(arg);
                    } else {
                        self.advance();
                    }
                }
                if let Token::Symbol(close) = self.current_token.clone() {
                    if close == ")" {
                        self.advance();
                    }
                }
                match lhs {
                    ExprNode::MemberSelect { receiver, field } => {
                        lhs = ExprNode::Call {
                            instance: Some(receiver),
                            method_name: field,
                            args,
                        };
                    }
                    ExprNode::ScopeSelect { receiver, member } => {
                        lhs = ExprNode::Call {
                            instance: Some(receiver.clone()),
                            method_name: member.clone(),
                            args,
                        };
                    }
                    ExprNode::Variable(name) => {
                        lhs = ExprNode::Call {
                            instance: None,
                            method_name: name,
                            args,
                        };
                    }
                    _ => {}
                }
            } else {
                break;
            }
        }

        if let Token::Keyword(ref with_kw) = self.current_token.clone() {
            if with_kw == "with" {
                let is_randomize = match &lhs {
                    ExprNode::Variable(name) => name == "randomize",
                    ExprNode::MemberSelect { field, .. } => field == "randomize",
                    ExprNode::Call { method_name, .. } => method_name == "randomize",
                    _ => false,
                };
                if is_randomize {
                    self.advance(); // consume 'with'
                    let mut inline_constraints = Vec::new();
                    if let Token::Symbol(ref open) = self.current_token.clone() {
                        if open == "{" {
                            self.advance();
                            while self.current_token != Token::Symbol("}".to_string()) && self.current_token != Token::EOF {
                                if let Some(expr) = self.parse_expression() {
                                    inline_constraints.push(expr);
                                } else {
                                    self.advance();
                                }
                                if let Token::Symbol(ref semi) = self.current_token.clone() {
                                    if semi == ";" { self.advance(); }
                                }
                            }
                            if self.current_token == Token::Symbol("}".to_string()) {
                                self.advance();
                            }
                        }
                    }
                    let instance = match lhs {
                        ExprNode::Variable(_) => None,
                        ExprNode::MemberSelect { receiver, .. } => Some(receiver),
                        ExprNode::Call { instance, .. } => instance,
                        _ => None,
                    };
                    lhs = ExprNode::Randomize {
                        instance,
                        inline_constraints,
                    };
                }
            }
        }

        if let Token::Symbol(op) = self.current_token.clone() {
            if op == "+" || op == "-" || op == "*" || op == "/" || op == "%" || op == "&" || op == "|" || op == "^" || op == "==" || op == "!=" || op == "<" || op == ">" || op == "<=" || op == ">=" || op == "&&" || op == "||" || op == "<<" || op == ">>" || op == "|->" || op == "|=>" || op == "##" {
                self.advance();
                let actual_op = if op == "##" {
                    if self.current_token == Token::Symbol("[".to_string()) {
                        self.advance();
                        let mut min = 0;
                        if let Token::Number(num) = self.current_token.clone() {
                            min = num.parse::<i64>().unwrap_or(0);
                            self.advance();
                        }
                        if self.current_token == Token::Symbol(":".to_string()) {
                            self.advance();
                        }
                        let mut max = min;
                        if let Token::Number(num) = self.current_token.clone() {
                            max = num.parse::<i64>().unwrap_or(0);
                            self.advance();
                        }
                        if self.current_token == Token::Symbol("]".to_string()) {
                            self.advance();
                        }
                        format!("##[{}:{}]", min, max)
                    } else if let Token::Number(num) = self.current_token.clone() {
                        self.advance();
                        format!("##{}", num)
                    } else {
                        "##1".to_string()
                    }
                } else {
                    op
                };

                if let Some(rhs) = self.parse_expression() {
                    lhs = ExprNode::BinaryOp {
                        op: actual_op,
                        lhs: Box::new(lhs),
                        rhs: Box::new(rhs),
                    };
                }
            }
        }

        if let Token::Keyword(ref kw) = self.current_token.clone() {
            if kw == "inside" {
                self.advance();
                if let Token::Symbol(open) = self.current_token.clone() {
                    if open == "{" {
                        self.advance();
                        let mut set_str = String::new();
                        while self.current_token != Token::Symbol("}".to_string()) && self.current_token != Token::EOF {
                            match &self.current_token {
                                Token::Symbol(s) => set_str.push_str(s),
                                Token::Number(n) => set_str.push_str(n),
                                Token::Identifier(i) => set_str.push_str(i),
                                Token::Keyword(k) => set_str.push_str(k),
                                Token::StringLiteral(sl) => {
                                    set_str.push('"');
                                    set_str.push_str(sl);
                                    set_str.push('"');
                                }
                                _ => {}
                            }
                            set_str.push(' ');
                            self.advance();
                        }
                        if self.current_token == Token::Symbol("}".to_string()) {
                            self.advance();
                        }
                        lhs = ExprNode::BinaryOp {
                            op: "inside".to_string(),
                            lhs: Box::new(lhs),
                            rhs: Box::new(ExprNode::Literal(set_str.trim().to_string())),
                        };
                    }
                }
            }
        }

        Some(lhs)
    }

    pub fn parse_interface(&mut self) -> Option<InterfaceNode> {
        if !self.is_keyword("interface") { return None; }
        self.advance(); // consume 'interface'
        
        let name = match self.current_token.clone() {
            Token::Identifier(n) => n,
            _ => return None,
        };
        self.advance(); // consume name
        
        self.consume_parameter_list();
        if let Token::Symbol(open) = self.current_token.clone() {
            if open == "(" {
                self.advance();
                while self.current_token != Token::Symbol(")".to_string()) && self.current_token != Token::EOF {
                    self.advance();
                }
                if self.current_token == Token::Symbol(")".to_string()) {
                    self.advance();
                }
            }
        }
        if let Token::Symbol(semi) = self.current_token.clone() {
            if semi == ";" { self.advance(); }
        }
        
        let mut variables = Vec::new();
        let mut modports = Vec::new();
        let mut clocking_blocks = Vec::new();
        while !self.is_keyword("endinterface") && self.current_token != Token::EOF {
            if self.is_keyword("logic") || self.is_keyword("bit") || self.is_keyword("int") {
                let type_name = match self.current_token.clone() {
                    Token::Keyword(kw) => kw,
                    _ => String::new(),
                };
                self.advance();
                
                if let Token::Symbol(open) = self.current_token.clone() {
                    if open == "[" {
                        self.advance();
                        while self.current_token != Token::Symbol("]".to_string()) && self.current_token != Token::EOF {
                            self.advance();
                        }
                        if self.current_token == Token::Symbol("]".to_string()) {
                            self.advance();
                        }
                    }
                }
                
                if let Token::Identifier(var_name) = self.current_token.clone() {
                    self.advance();
                    variables.push(VariableNode {
                        name: var_name,
                        data_type: type_name,
                        is_rand: false,
                        array_size: None,
                        is_associative: false,
                    });
                }
                if let Token::Symbol(semi) = self.current_token.clone() {
                    if semi == ";" { self.advance(); }
                }
            } else if self.is_keyword("modport") {
                self.advance(); // consume 'modport'
                loop {
                    if let Token::Identifier(mp_name) = self.current_token.clone() {
                        self.advance(); // consume modport name
                        let mut ports = Vec::new();
                        if self.current_token == Token::Symbol("(".to_string()) {
                            self.advance(); // consume '('
                            while self.current_token != Token::Symbol(")".to_string()) && self.current_token != Token::EOF {
                                let mut dir = String::new();
                                if self.is_keyword("input") || self.is_keyword("output") || self.is_keyword("inout") || self.is_keyword("ref") {
                                    if let Token::Keyword(kw) = self.current_token.clone() {
                                        dir = kw;
                                        self.advance();
                                    }
                                }
                                while self.current_token != Token::Symbol(")".to_string()) && self.current_token != Token::EOF {
                                    if let Token::Identifier(port_name) = self.current_token.clone() {
                                        self.advance();
                                        ports.push(ModportPort { dir: dir.clone(), name: port_name });
                                    } else {
                                        self.advance();
                                    }
                                    if self.current_token == Token::Symbol(",".to_string()) {
                                        self.advance();
                                        if self.is_keyword("input") || self.is_keyword("output") || self.is_keyword("inout") || self.is_keyword("ref") {
                                            break;
                                        }
                                    } else {
                                        break;
                                    }
                                }
                            }
                            if self.current_token == Token::Symbol(")".to_string()) {
                                self.advance();
                            }
                        }
                        modports.push(ModportNode { name: mp_name, ports });
                    }
                    if self.current_token == Token::Symbol(",".to_string()) {
                        self.advance();
                    } else {
                        break;
                    }
                }
                if self.current_token == Token::Symbol(";".to_string()) {
                    self.advance();
                }
            } else if self.is_keyword("clocking") {
                if let Some(cb) = self.parse_clocking_block() {
                    clocking_blocks.push(cb);
                }
            } else {
                self.advance();
            }
        }
        
        if self.is_keyword("endinterface") {
            self.advance();
        }
        
        Some(InterfaceNode { name, variables, modports, clocking_blocks })
    }

    pub fn parse_clocking_block(&mut self) -> Option<ClockingBlockNode> {
        if !self.is_keyword("clocking") { return None; }
        self.advance(); // consume 'clocking'
        
        let mut name = String::new();
        if let Token::Identifier(n) = self.current_token.clone() {
            name = n;
            self.advance();
        }
        
        // Parse clock event, e.g. "@(posedge clk)"
        let mut clock_event = String::new();
        if self.current_token == Token::Symbol("@".to_string()) {
            clock_event.push('@');
            self.advance();
            if self.current_token == Token::Symbol("(".to_string()) {
                clock_event.push('(');
                self.advance();
                let mut depth = 1;
                while depth > 0 && self.current_token != Token::EOF {
                    let token_str = match &self.current_token {
                        Token::Symbol(s) => {
                            if s == "(" { depth += 1; }
                            else if s == ")" { depth -= 1; }
                            s.clone()
                        }
                        Token::Keyword(kw) => kw.clone(),
                        Token::Identifier(id) => id.clone(),
                        _ => " ".to_string(),
                    };
                    if depth > 0 {
                        clock_event.push_str(&token_str);
                        clock_event.push(' ');
                    }
                    self.advance();
                }
                clock_event.push(')');
            }
        }
        
        if self.current_token == Token::Symbol(";".to_string()) {
            self.advance();
        }
        
        let mut items = Vec::new();
        while !self.is_keyword("endclocking") && self.current_token != Token::EOF {
            let mut dir = String::new();
            if self.is_keyword("input") || self.is_keyword("output") || self.is_keyword("inout") {
                if let Token::Keyword(kw) = self.current_token.clone() {
                    dir = kw;
                    self.advance();
                }
            }
            
            // Parse optional skew, e.g., "#1step" or "#1" or "#2ns" or "negedge clk"
            let mut skew = None;
            if self.current_token == Token::Symbol("#".to_string()) {
                let mut skew_str = "#".to_string();
                self.advance();
                match self.current_token.clone() {
                    Token::Number(num) => {
                        skew_str.push_str(&num);
                        self.advance();
                        if let Token::Identifier(unit) = self.current_token.clone() {
                            if unit == "step" || unit == "ns" || unit == "ps" {
                                skew_str.push_str(&unit);
                                self.advance();
                            }
                        }
                    }
                    Token::Identifier(id) => {
                        skew_str.push_str(&id);
                        self.advance();
                    }
                    _ => {}
                }
                skew = Some(skew_str);
            } else if self.is_keyword("posedge") || self.is_keyword("negedge") {
                let mut skew_str = String::new();
                if let Token::Keyword(kw) = self.current_token.clone() {
                    skew_str.push_str(&kw);
                    self.advance();
                }
                if let Token::Identifier(id) = self.current_token.clone() {
                    skew_str.push(' ');
                    skew_str.push_str(&id);
                    self.advance();
                }
                skew = Some(skew_str);
            }
            
            // Parse list of identifiers
            while self.current_token != Token::Symbol(";".to_string()) && self.current_token != Token::EOF {
                if let Token::Identifier(item_name) = self.current_token.clone() {
                    self.advance();
                    items.push(ClockingItem { dir: dir.clone(), skew: skew.clone(), name: item_name });
                } else {
                    self.advance();
                }
                if self.current_token == Token::Symbol(",".to_string()) {
                    self.advance();
                } else {
                    break;
                }
            }
            
            if self.current_token == Token::Symbol(";".to_string()) {
                self.advance();
            }
        }
        
        if self.is_keyword("endclocking") {
            self.advance();
        }
        
        Some(ClockingBlockNode { name, clock_event, items })
    }

    pub fn parse_covergroup(&mut self) -> Option<CovergroupNode> {
        if !self.is_keyword("covergroup") { return None; }
        self.advance(); // consume 'covergroup'
        
        let name = match self.current_token.clone() {
            Token::Identifier(n) => n,
            _ => return None,
        };
        self.advance(); // consume name
        
        // Skip optional clocking event/parameters
        if let Token::Symbol(sym) = self.current_token.clone() {
            if sym == "@" || sym == "(" {
                self.advance();
                while self.current_token != Token::Symbol(";".to_string()) && self.current_token != Token::EOF {
                    self.advance();
                }
            }
        }
        if let Token::Symbol(semi) = self.current_token.clone() {
            if semi == ";" { self.advance(); }
        }
        
        let mut coverpoints = Vec::new();
        let mut crosses = Vec::new();
        
        while !self.is_keyword("endgroup") && self.current_token != Token::EOF {
            let mut cp_label = None;
            if let Token::Identifier(ref id) = self.current_token.clone() {
                if let Token::Symbol(ref sym) = self.peek().clone() {
                    if sym == ":" {
                        cp_label = Some(id.clone());
                        self.advance(); // consume label
                        self.advance(); // consume ':'
                    }
                }
            }
            
            if self.is_keyword("coverpoint") {
                self.advance(); // consume 'coverpoint'
                
                let target_expr = self.parse_expression();
                let cp_name = cp_label.clone().unwrap_or_else(|| {
                    if let Some(ref expr) = target_expr {
                        match expr {
                            ExprNode::Variable(name) => format!("cp_{}", name),
                            ExprNode::MemberSelect { field, .. } => format!("cp_{}", field),
                            _ => "cp_unnamed".to_string(),
                        }
                    } else {
                        "cp_unnamed".to_string()
                    }
                });
                
                let mut bins = Vec::new();
                if let Token::Symbol(open) = self.current_token.clone() {
                    if open == "{" {
                        self.advance();
                        while self.current_token != Token::Symbol("}".to_string()) && self.current_token != Token::EOF {
                            if self.is_keyword("bins") {
                                self.advance(); // consume 'bins'
                                if let Token::Identifier(bin_name) = self.current_token.clone() {
                                    self.advance();
                                    if self.current_token == Token::Symbol("=".to_string()) {
                                        self.advance();
                                        
                                        let mut range = None;
                                        let mut single_val = None;
                                        
                                        if let Token::Symbol(ref open_curly) = self.current_token.clone() {
                                            if open_curly == "{" {
                                                self.advance();
                                                
                                                if let Token::Symbol(ref open_bracket) = self.current_token.clone() {
                                                    if open_bracket == "[" {
                                                        self.advance();
                                                        let mut min_val = 0;
                                                        if let Token::Number(ref num_str) = self.current_token.clone() {
                                                            min_val = num_str.parse::<i64>().unwrap_or(0);
                                                            self.advance();
                                                        }
                                                        if self.current_token == Token::Symbol(":".to_string()) {
                                                            self.advance();
                                                        }
                                                        let mut max_val = 0;
                                                        if let Token::Number(ref num_str) = self.current_token.clone() {
                                                            max_val = num_str.parse::<i64>().unwrap_or(0);
                                                            self.advance();
                                                        }
                                                        if self.current_token == Token::Symbol("]".to_string()) {
                                                            self.advance();
                                                        }
                                                        range = Some((min_val, max_val));
                                                    }
                                                } else if let Token::Number(ref num_str) = self.current_token.clone() {
                                                    single_val = Some(num_str.parse::<i64>().unwrap_or(0));
                                                    self.advance();
                                                }
                                                
                                                if self.current_token == Token::Symbol("}".to_string()) {
                                                    self.advance();
                                                }
                                            }
                                        } else if let Token::Number(ref num_str) = self.current_token.clone() {
                                            single_val = Some(num_str.parse::<i64>().unwrap_or(0));
                                            self.advance();
                                        }
                                        
                                        bins.push(BinNode { name: bin_name, range, single_val });
                                    }
                                }
                                if let Token::Symbol(semi) = self.current_token.clone() {
                                    if semi == ";" { self.advance(); }
                                }
                            } else {
                                self.advance();
                            }
                        }
                        if self.current_token == Token::Symbol("}".to_string()) {
                            self.advance();
                        }
                    }
                }
                
                if let Some(target) = target_expr {
                    coverpoints.push(CoverpointNode { name: cp_name, target, bins });
                }
            } else if self.is_keyword("cross") {
                self.advance(); // consume 'cross'
                let mut crossed_cps = Vec::new();
                while self.current_token != Token::Symbol(";".to_string()) && self.current_token != Token::EOF {
                    if let Token::Identifier(ref cp_id) = self.current_token.clone() {
                        crossed_cps.push(cp_id.clone());
                        self.advance();
                    } else if let Token::Symbol(ref comma) = self.current_token.clone() {
                        if comma == "," { self.advance(); }
                    } else {
                        self.advance();
                    }
                }
                if self.current_token == Token::Symbol(";".to_string()) {
                    self.advance();
                }
                if !crossed_cps.is_empty() {
                    crosses.push(crossed_cps);
                }
            } else {
                self.advance();
            }
        }
        
        if self.is_keyword("endgroup") {
            self.advance();
            if let Token::Symbol(ref semi) = self.current_token.clone() {
                if semi == ";" { self.advance(); }
            }
        }
        
        Some(CovergroupNode { name, coverpoints, crosses })
    }

    pub fn parse_typedef(&mut self) -> Vec<ASTNode> {
        let mut nodes = Vec::new();
        if !self.is_keyword("typedef") { return nodes; }
        self.advance(); // consume 'typedef'

        let is_struct = self.is_keyword("struct");
        let is_union = self.is_keyword("union");
        if is_struct || is_union {
            self.advance(); // consume 'struct' or 'union'
            let mut is_packed = false;
            if self.is_keyword("packed") {
                is_packed = true;
                self.advance();
            }
            if self.is_keyword("tagged") {
                self.advance();
            }
            let fields = self.parse_struct_or_union_fields();
            if let Token::Identifier(name) = self.current_token.clone() {
                self.advance();
                let mut class_node = ClassNode::new(&name);
                class_node.variables = fields;
                class_node.is_struct = is_struct;
                class_node.is_union = is_union;
                class_node.is_packed = is_packed;
                nodes.push(ASTNode::Class(class_node));
            }
        } else if self.is_keyword("enum") {
            self.advance(); // consume 'enum'
            if let Token::Keyword(kw) = self.current_token.clone() {
                if kw == "int" || kw == "logic" || kw == "bit" || kw == "byte" {
                    self.advance();
                }
            }
            if let Token::Symbol(sym) = self.current_token.clone() {
                if sym == "[" {
                    self.advance();
                    while self.current_token != Token::Symbol("]".to_string()) && self.current_token != Token::EOF {
                        self.advance();
                    }
                    if self.current_token == Token::Symbol("]".to_string()) {
                        self.advance();
                    }
                }
            }

            if let Token::Symbol(open) = self.current_token.clone() {
                if open == "{" {
                    self.advance();
                    let mut curr_val = 0u64;
                    while self.current_token != Token::Symbol("}".to_string()) && self.current_token != Token::EOF {
                        if let Token::Symbol(comma) = self.current_token.clone() {
                            if comma == "," {
                                self.advance();
                                continue;
                            }
                        }
                        if let Token::Identifier(enum_const) = self.current_token.clone() {
                            self.advance();
                            if let Token::Symbol(eq) = self.current_token.clone() {
                                if eq == "=" {
                                    self.advance();
                                    if let Token::Number(num_str) = self.current_token.clone() {
                                        if let Ok(num) = num_str.parse::<u64>() {
                                            curr_val = num;
                                        }
                                        self.advance();
                                    }
                                }
                            }
                            nodes.push(ASTNode::EnumConstant(enum_const, curr_val));
                            curr_val += 1;
                        } else {
                            self.advance();
                        }
                    }
                    if self.current_token == Token::Symbol("}".to_string()) {
                        self.advance();
                    }
                    if let Token::Identifier(_) = self.current_token.clone() {
                        self.advance();
                    }
                }
            }
        } else {
            while self.current_token != Token::Symbol(";".to_string()) && self.current_token != Token::EOF {
                self.advance();
            }
        }
        
        if let Token::Symbol(semi) = self.current_token.clone() {
            if semi == ";" { self.advance(); }
        }

        nodes
    }

    fn parse_struct_or_union_fields(&mut self) -> Vec<VariableNode> {
        let mut fields = Vec::new();
        if self.is_keyword("packed") {
            self.advance();
        }

        if let Token::Symbol(open) = self.current_token.clone() {
            if open == "{" {
                self.advance();
                while self.current_token != Token::Symbol("}".to_string()) && self.current_token != Token::EOF {
                    let mut type_name = "int".to_string();
                    if let Token::Keyword(kw) = self.current_token.clone() {
                        type_name = kw;
                        self.advance();
                    } else if let Token::Identifier(id) = self.current_token.clone() {
                        type_name = id;
                        self.advance();
                    }

                    if let Token::Symbol(sym) = self.current_token.clone() {
                        if sym == "[" {
                            self.advance();
                            while self.current_token != Token::Symbol("]".to_string()) && self.current_token != Token::EOF {
                                self.advance();
                            }
                            if self.current_token == Token::Symbol("]".to_string()) {
                                self.advance();
                            }
                        }
                    }

                    if let Token::Identifier(field_name) = self.current_token.clone() {
                        self.advance();
                        fields.push(VariableNode {
                            name: field_name,
                            data_type: type_name,
                            is_rand: false,
                            array_size: None,
                            is_associative: false,
                        });
                    }
                    if let Token::Symbol(semi) = self.current_token.clone() {
                        if semi == ";" { self.advance(); }
                    }
                }
                if self.current_token == Token::Symbol("}".to_string()) {
                    self.advance();
                }
            }
        }
        fields
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sv_lexer::Lexer;

    #[test]
    fn test_parse_case_and_while() {
        let input = "
            class TestClass;
                int arr[10];
                function void test();
                    case (state)
                        1, 2: arr[0] = -5;
                        default: while (active) arr[1] = ~val;
                    endcase
                endfunction
            endclass
        ";
        let lexer = Lexer::new(input);
        let mut parser = Parser::new(lexer);
        let nodes = parser.parse_file();
        
        assert_eq!(nodes.len(), 1);
        if let crate::ast::ASTNode::Class(cls) = &nodes[0] {
            assert_eq!(cls.name, "TestClass");
            assert_eq!(cls.variables[0].name, "arr");
            assert_eq!(cls.variables[0].array_size, Some(10));
            assert_eq!(cls.methods.len(), 1);
            let method = &cls.methods[0];
            assert_eq!(method.method_name, "test");
            
            match &method.body[0] {
                crate::ast::StmtNode::Case { expr: _, items, default } => {
                    assert_eq!(items.len(), 1);
                    assert_eq!(items[0].0.len(), 2);
                    assert!(matches!(items[0].1, crate::ast::StmtNode::Assign { .. }));
                    assert!(default.is_some());
                }
                _ => panic!("Expected Case statement"),
            }
        } else {
            panic!("Expected ClassNode");
        }
    }

    #[test]
    fn test_parse_module_elements() {
        let input = "
            module MyModule;
                assign out_val = in_val & mask;
                always_comb begin
                    next_state = current_state + 1;
                end
                always @(posedge clk) begin
                    q <= d;
                end
                SubModule u_sub (
                    .clk(clk),
                    .rst(rst),
                    .data(d)
                );
            endmodule
        ";
        let lexer = Lexer::new(input);
        let mut parser = Parser::new(lexer);
        let nodes = parser.parse_file();
        
        assert_eq!(nodes.len(), 1);
        if let crate::ast::ASTNode::Module(m) = &nodes[0] {
            assert_eq!(m.name, "MyModule");
            
            // Verify continuous assignment
            assert_eq!(m.continuous_assigns.len(), 1);
            let (lhs, rhs) = &m.continuous_assigns[0];
            assert!(matches!(lhs, crate::ast::ExprNode::Variable(ref name) if name == "out_val"));
            assert!(matches!(rhs, crate::ast::ExprNode::BinaryOp { ref op, .. } if op == "&"));
            
            // Verify always blocks
            assert_eq!(m.always_blocks.len(), 2);
            assert_eq!(m.always_blocks[0].kind, "always_comb");
            assert_eq!(m.always_blocks[0].event_control, None);
            
            assert_eq!(m.always_blocks[1].kind, "always");
            assert_eq!(m.always_blocks[1].event_control, Some("@(posedge clk )".to_string()));
            
            // Verify module instance
            assert_eq!(m.instances.len(), 1);
            let inst = &m.instances[0];
            assert_eq!(inst.module_name, "SubModule");
            assert_eq!(inst.instance_name, "u_sub");
            assert_eq!(inst.connections.len(), 3);
            assert_eq!(inst.connections[0].0, "clk");
            assert!(matches!(inst.connections[0].1, crate::ast::ExprNode::Variable(ref name) if name == "clk"));
        } else {
            panic!("Expected ModuleNode");
        }
    }

    #[test]
    fn test_parse_anonymous_struct_and_union() {
        let input = "
            class Packet;
                struct {
                    int id;
                    logic [7:0] data;
                } header;
                
                union {
                    int i_val;
                    real r_val;
                } payload;
            endclass
        ";
        let lexer = Lexer::new(input);
        let mut parser = Parser::new(lexer);
        let nodes = parser.parse_file();
        
        assert_eq!(nodes.len(), 3);
        
        let packet_class = nodes.iter().find(|n| matches!(n, crate::ast::ASTNode::Class(c) if c.name == "Packet")).unwrap();
        if let crate::ast::ASTNode::Class(cls) = packet_class {
            assert_eq!(cls.variables.len(), 2);
            assert_eq!(cls.variables[0].name, "header");
            assert!(cls.variables[0].data_type.starts_with("_anon_struct_"));
            
            assert_eq!(cls.variables[1].name, "payload");
            assert!(cls.variables[1].data_type.starts_with("_anon_union_"));
            
            let anon_struct_type = &cls.variables[0].data_type;
            let struct_node = nodes.iter().find(|n| matches!(n, crate::ast::ASTNode::Class(c) if &c.name == anon_struct_type)).unwrap();
            if let crate::ast::ASTNode::Class(c) = struct_node {
                assert!(c.is_struct);
                assert!(!c.is_union);
                assert_eq!(c.variables.len(), 2);
                assert_eq!(c.variables[0].name, "id");
                assert_eq!(c.variables[1].name, "data");
            }
            
            let anon_union_type = &cls.variables[1].data_type;
            let union_node = nodes.iter().find(|n| matches!(n, crate::ast::ASTNode::Class(c) if &c.name == anon_union_type)).unwrap();
            if let crate::ast::ASTNode::Class(c) = union_node {
                assert!(!c.is_struct);
                assert!(c.is_union);
                assert_eq!(c.variables.len(), 2);
                assert_eq!(c.variables[0].name, "i_val");
                assert_eq!(c.variables[1].name, "r_val");
            }
        }
    }

    #[test]
    fn test_parse_packed_struct_and_union() {
        let input = "
            typedef struct packed {
                logic [7:0] ctrl;
                logic [15:0] addr;
            } my_header_t;
            
            typedef union tagged {
                int error_code;
                string error_msg;
            } my_result_t;
        ";
        let lexer = Lexer::new(input);
        let mut parser = Parser::new(lexer);
        let nodes = parser.parse_file();
        
        assert_eq!(nodes.len(), 2);
        
        let header_node = nodes.iter().find(|n| matches!(n, crate::ast::ASTNode::Class(c) if c.name == "my_header_t")).unwrap();
        if let crate::ast::ASTNode::Class(cls) = header_node {
            assert!(cls.is_struct);
            assert!(!cls.is_union);
            assert!(cls.is_packed);
            assert_eq!(cls.variables.len(), 2);
            assert_eq!(cls.variables[0].name, "ctrl");
            assert_eq!(cls.variables[1].name, "addr");
        }
        
        let result_node = nodes.iter().find(|n| matches!(n, crate::ast::ASTNode::Class(c) if c.name == "my_result_t")).unwrap();
        if let crate::ast::ASTNode::Class(cls) = result_node {
            assert!(!cls.is_struct);
            assert!(cls.is_union);
            assert!(!cls.is_packed);
            assert_eq!(cls.variables.len(), 2);
            assert_eq!(cls.variables[0].name, "error_code");
            assert_eq!(cls.variables[1].name, "error_msg");
        }
    }

    #[test]
    fn test_parse_interface_class_multiple_inheritance() {
        let input = "
            interface class MyInterface;
                pure virtual function void do_something();
            endclass
            
            class MyImpl extends MyBase implements MyInterface, AnotherInterface;
                virtual function void do_something();
                endfunction
            endclass
        ";
        let lexer = Lexer::new(input);
        let mut parser = Parser::new(lexer);
        let nodes = parser.parse_file();
        
        assert_eq!(nodes.len(), 2);
        
        let intf_node = nodes.iter().find(|n| matches!(n, crate::ast::ASTNode::Class(c) if c.name == "MyInterface")).unwrap();
        if let crate::ast::ASTNode::Class(cls) = intf_node {
            assert!(cls.is_interface_class);
            assert_eq!(cls.methods.len(), 1);
            assert_eq!(cls.methods[0].method_name, "do_something");
        } else {
            panic!("Expected ClassNode for interface class");
        }
        
        let impl_node = nodes.iter().find(|n| matches!(n, crate::ast::ASTNode::Class(c) if c.name == "MyImpl")).unwrap();
        if let crate::ast::ASTNode::Class(cls) = impl_node {
            assert!(!cls.is_interface_class);
            assert_eq!(cls.parent_class, Some("MyBase".to_string()));
            assert_eq!(cls.implements_classes, vec!["MyInterface".to_string(), "AnotherInterface".to_string()]);
        } else {
            panic!("Expected ClassNode for standard class");
        }
    }

    #[test]
    fn test_parse_localparam_and_parameter() {
        let input = "
            module MyModule;
                parameter int WIDTH = 8;
                localparam DOUBLE_WIDTH = WIDTH * 2;
            endmodule

            class MyClass;
                parameter int DEPTH = 16;
                localparam DOUBLE_DEPTH = DEPTH * 2;
            endclass
        ";
        let lexer = Lexer::new(input);
        let mut parser = Parser::new(lexer);
        let nodes = parser.parse_file();

        assert_eq!(nodes.len(), 2);

        let mod_node = nodes.iter().find(|n| matches!(n, crate::ast::ASTNode::Module(m) if m.name == "MyModule")).unwrap();
        if let crate::ast::ASTNode::Module(m) = mod_node {
            assert_eq!(m.parameters.len(), 2);
            assert_eq!(m.parameters[0].name, "WIDTH");
            assert!(!m.parameters[0].is_localparam);
            assert_eq!(m.parameters[1].name, "DOUBLE_WIDTH");
            assert!(m.parameters[1].is_localparam);
        } else {
            panic!("Expected ModuleNode");
        }

        let cls_node = nodes.iter().find(|n| matches!(n, crate::ast::ASTNode::Class(c) if c.name == "MyClass")).unwrap();
        if let crate::ast::ASTNode::Class(c) = cls_node {
            assert_eq!(c.parameters.len(), 2);
            assert_eq!(c.parameters[0].name, "DEPTH");
            assert!(!c.parameters[0].is_localparam);
            assert_eq!(c.parameters[1].name, "DOUBLE_DEPTH");
            assert!(c.parameters[1].is_localparam);
        } else {
            panic!("Expected ClassNode");
        }
    }

    #[test]
    fn test_parse_parameterized_base_and_interfaces() {
        let input = "
            class MyImpl extends MyBase #(int, 10) implements MyInterface #(.T(logic)), AnotherInterface;
            endclass
        ";
        let lexer = Lexer::new(input);
        let mut parser = Parser::new(lexer);
        let nodes = parser.parse_file();

        assert_eq!(nodes.len(), 1);
        if let crate::ast::ASTNode::Class(cls) = &nodes[0] {
            assert_eq!(cls.name, "MyImpl");
            assert_eq!(cls.parent_class, Some("MyBase".to_string()));
            
            // Check parent class parameters
            let parent_params = cls.parent_class_parameters.as_ref().unwrap();
            assert_eq!(parent_params.len(), 2);
            assert_eq!(parent_params[0].name, "int");
            assert_eq!(parent_params[1].name, "10");

            // Check implements classes and their parameters
            assert_eq!(cls.implements_classes.len(), 2);
            assert_eq!(cls.implements_classes[0], "MyInterface");
            assert_eq!(cls.implements_classes[1], "AnotherInterface");

            assert_eq!(cls.implements_classes_parameters.len(), 2);
            let intf1_params = &cls.implements_classes_parameters[0];
            assert_eq!(intf1_params.len(), 1);
            assert_eq!(intf1_params[0].name, "T");

            let intf2_params = &cls.implements_classes_parameters[1];
            assert_eq!(intf2_params.len(), 0);
        } else {
            panic!("Expected ClassNode");
        }
    }

    #[test]
    fn test_parse_nested_class() {
        let input = "
            class OuterClass;
                int outer_x;
                class InnerClass;
                    int inner_y;
                endclass
            endclass
        ";
        let lexer = Lexer::new(input);
        let mut parser = Parser::new(lexer);
        let nodes = parser.parse_file();

        assert_eq!(nodes.len(), 2);
        
        let outer_node = nodes.iter().find(|n| matches!(n, crate::ast::ASTNode::Class(c) if c.name == "OuterClass")).unwrap();
        if let crate::ast::ASTNode::Class(c) = outer_node {
            assert_eq!(c.nested_classes.len(), 1);
            assert_eq!(c.nested_classes[0].name, "OuterClass::InnerClass");
        } else {
            panic!("Expected ClassNode for OuterClass");
        }

        let inner_node = nodes.iter().find(|n| matches!(n, crate::ast::ASTNode::Class(c) if c.name == "OuterClass::InnerClass")).unwrap();
        if let crate::ast::ASTNode::Class(c) = inner_node {
            assert_eq!(c.variables.len(), 1);
            assert_eq!(c.variables[0].name, "inner_y");
        } else {
            panic!("Expected ClassNode for InnerClass");
        }
    }
}
