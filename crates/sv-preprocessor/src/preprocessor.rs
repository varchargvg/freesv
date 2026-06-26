use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use crate::source_mgr::SourceManager;

#[derive(Debug, Clone)]
pub struct MacroArg {
    pub name: String,
    pub default_value: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MacroDef {
    pub name: String,
    pub args: Option<Vec<MacroArg>>,
    pub body: String,
}

pub struct Preprocessor<'a> {
    pub source_mgr: &'a mut SourceManager,
    pub macro_env: HashMap<String, MacroDef>,
    pub active_stack: Vec<bool>,
    pub include_dirs: Vec<PathBuf>,
}

impl<'a> Preprocessor<'a> {
    pub fn new(source_mgr: &'a mut SourceManager) -> Self {
        Self {
            source_mgr,
            macro_env: HashMap::new(),
            active_stack: vec![true],
            include_dirs: Vec::new(),
        }
    }

    pub fn add_include_dir<P: AsRef<Path>>(&mut self, path: P) {
        self.include_dirs.push(path.as_ref().to_path_buf());
    }

    pub fn preprocess_file(&mut self, path: &Path) -> Result<String, String> {
        let file = self.source_mgr.load_file(path)
            .map_err(|e| format!("Failed to load include file '{}': {}", path.display(), e))?;
        
        let parent_dir = path.parent().unwrap_or_else(|| Path::new("."));
        self.preprocess_str(&file.source, parent_dir)
    }

    pub fn is_code_active(&self) -> bool {
        *self.active_stack.last().unwrap_or(&true)
    }

    pub fn preprocess_str(&mut self, source: &str, current_dir: &Path) -> Result<String, String> {
        let mut buffer: VecDeque<char> = source.chars().collect();
        let mut output = String::new();

        while let Some(ch) = buffer.pop_front() {
            if ch == '/' {
                if buffer.front() == Some(&'/') {
                    // Line comment
                    if self.is_code_active() {
                        output.push('/');
                        output.push(buffer.pop_front().unwrap());
                        while let Some(c) = buffer.pop_front() {
                            output.push(c);
                            if c == '\n' {
                                break;
                            }
                        }
                    } else {
                        buffer.pop_front();
                        while let Some(c) = buffer.pop_front() {
                            if c == '\n' {
                                break;
                            }
                        }
                    }
                } else if buffer.front() == Some(&'*') {
                    // Block comment
                    if self.is_code_active() {
                        output.push('/');
                        output.push(buffer.pop_front().unwrap());
                        while let Some(c) = buffer.pop_front() {
                            output.push(c);
                            if c == '*' && buffer.front() == Some(&'/') {
                                output.push(buffer.pop_front().unwrap());
                                break;
                            }
                        }
                    } else {
                        buffer.pop_front();
                        while let Some(c) = buffer.pop_front() {
                            if c == '*' && buffer.front() == Some(&'/') {
                                buffer.pop_front();
                                break;
                            }
                        }
                    }
                } else {
                    if self.is_code_active() {
                        output.push(ch);
                    }
                }
            } else if ch == '"' {
                // String literal
                if self.is_code_active() {
                    output.push(ch);
                    while let Some(c) = buffer.pop_front() {
                        output.push(c);
                        if c == '"' {
                            break;
                        } else if c == '\\' {
                            if let Some(esc) = buffer.pop_front() {
                                output.push(esc);
                            }
                        }
                    }
                } else {
                    while let Some(c) = buffer.pop_front() {
                        if c == '"' {
                            break;
                        } else if c == '\\' {
                            buffer.pop_front();
                        }
                    }
                }
            } else if ch == '`' {
                // Preprocessor directive or macro expansion
                let directive = self.read_identifier(&mut buffer);
                self.handle_directive(&directive, &mut buffer, &mut output, current_dir)?;
            } else {
                if self.is_code_active() {
                    output.push(ch);
                }
            }
        }

        Ok(output)
    }

    fn handle_directive(
        &mut self,
        directive: &str,
        buffer: &mut VecDeque<char>,
        output: &mut String,
        current_dir: &Path,
    ) -> Result<(), String> {
        match directive {
            "define" => {
                if self.is_code_active() {
                    self.skip_whitespace(buffer);
                    let name = self.read_identifier(buffer);
                    if name.is_empty() {
                        return Err("Expected macro name after `define".to_string());
                    }

                    let mut args = None;
                    if buffer.front() == Some(&'(') {
                        buffer.pop_front(); // consume '('
                        let mut arg_list = Vec::new();
                        loop {
                            self.skip_whitespace(buffer);
                            let arg_name = self.read_identifier(buffer);
                            if arg_name.is_empty() {
                                self.skip_whitespace(buffer);
                                if buffer.front() == Some(&')') {
                                    buffer.pop_front();
                                }
                                break;
                            }
                            self.skip_whitespace(buffer);
                            let mut default_value = None;
                            if buffer.front() == Some(&'=') {
                                buffer.pop_front(); // consume '='
                                self.skip_whitespace(buffer);
                                let mut def_val = String::new();
                                let mut depth = 0;
                                while let Some(&c) = buffer.front() {
                                    if c == '(' {
                                        depth += 1;
                                    } else if c == ')' {
                                        if depth == 0 {
                                            break;
                                        }
                                        depth -= 1;
                                    } else if c == ',' {
                                        if depth == 0 {
                                            break;
                                        }
                                    }
                                    def_val.push(buffer.pop_front().unwrap());
                                }
                                default_value = Some(def_val.trim().to_string());
                            }
                            arg_list.push(MacroArg {
                                name: arg_name,
                                default_value,
                            });
                            self.skip_whitespace(buffer);
                            match buffer.front() {
                                Some(&',') => {
                                    buffer.pop_front();
                                }
                                Some(&')') => {
                                    buffer.pop_front();
                                    break;
                                }
                                Some(other) => {
                                    return Err(format!("Unexpected character '{}' in macro parameter list", other));
                                }
                                None => {
                                    return Err("Unterminated macro parameter list".to_string());
                                }
                            }
                        }
                        args = Some(arg_list);
                    }

                    // Read body (spaces on current line are skipped before reading body)
                    self.skip_whitespace_no_newline(buffer);
                    let mut body = String::new();
                    while let Some(c) = buffer.pop_front() {
                        if c == '\n' {
                            break;
                        }
                        if c == '\\' {
                            if buffer.front() == Some(&'\n') {
                                buffer.pop_front(); // consume newline
                                body.push('\n');
                                continue;
                            }
                        }
                        body.push(c);
                    }
                    let body = body.trim().to_string();

                    self.macro_env.insert(name.clone(), MacroDef {
                        name,
                        args,
                        body,
                    });
                } else {
                    // Just skip name and body
                    self.skip_whitespace(buffer);
                    self.read_identifier(buffer);
                    while let Some(c) = buffer.pop_front() {
                        if c == '\n' {
                            break;
                        }
                        if c == '\\' && buffer.front() == Some(&'\n') {
                            buffer.pop_front();
                        }
                    }
                }
            }
            "include" => {
                if self.is_code_active() {
                    self.skip_whitespace(buffer);
                    let path_char = buffer.front().cloned();
                    if path_char == Some('"') {
                        buffer.pop_front(); // consume '"'
                        let mut inc_path_str = String::new();
                        while let Some(c) = buffer.pop_front() {
                            if c == '"' {
                                break;
                            }
                            inc_path_str.push(c);
                        }

                        // Try finding file
                        let mut resolved_path = current_dir.join(&inc_path_str);
                        if !resolved_path.exists() {
                            let mut found = false;
                            for dir in &self.include_dirs {
                                let p = dir.join(&inc_path_str);
                                if p.exists() {
                                    resolved_path = p;
                                    found = true;
                                    break;
                                }
                            }
                            if !found {
                                return Err(format!("Could not find include file '{}'", inc_path_str));
                            }
                        }

                        let preprocessed = self.preprocess_file(&resolved_path)?;
                        output.push_str(&preprocessed);
                    } else if path_char == Some('<') {
                        buffer.pop_front(); // consume '<'
                        let mut inc_path_str = String::new();
                        while let Some(c) = buffer.pop_front() {
                            if c == '>' {
                                break;
                            }
                            inc_path_str.push(c);
                        }

                        let mut resolved_path = None;
                        for dir in &self.include_dirs {
                            let p = dir.join(&inc_path_str);
                            if p.exists() {
                                resolved_path = Some(p);
                                break;
                            }
                        }
                        
                        let path = resolved_path.ok_or_else(|| {
                            format!("Could not find system include file '<{}>'", inc_path_str)
                        })?;

                        let preprocessed = self.preprocess_file(&path)?;
                        output.push_str(&preprocessed);
                    } else {
                        return Err("Expected file path after `include".to_string());
                    }
                } else {
                    // Skip include path
                    self.skip_whitespace(buffer);
                    if buffer.front() == Some(&'"') {
                        buffer.pop_front();
                        while let Some(c) = buffer.pop_front() {
                            if c == '"' { break; }
                        }
                    } else if buffer.front() == Some(&'<') {
                        buffer.pop_front();
                        while let Some(c) = buffer.pop_front() {
                            if c == '>' { break; }
                        }
                    }
                }
            }
            "ifdef" => {
                self.skip_whitespace(buffer);
                let name = self.read_identifier(buffer);
                let parent_active = *self.active_stack.last().unwrap_or(&true);
                let exists = self.macro_env.contains_key(&name);
                self.active_stack.push(parent_active && exists);
            }
            "ifndef" => {
                self.skip_whitespace(buffer);
                let name = self.read_identifier(buffer);
                let parent_active = *self.active_stack.last().unwrap_or(&true);
                let exists = self.macro_env.contains_key(&name);
                self.active_stack.push(parent_active && !exists);
            }
            "else" => {
                if self.active_stack.len() >= 2 {
                    let parent_active = self.active_stack[self.active_stack.len() - 2];
                    let current_active = self.active_stack.last_mut().unwrap();
                    *current_active = parent_active && !*current_active;
                } else if let Some(current_active) = self.active_stack.last_mut() {
                    *current_active = !*current_active;
                }
            }
            "endif" => {
                if self.active_stack.len() > 1 {
                    self.active_stack.pop();
                }
            }
            "uvm_component_utils" => {
                // Hardcoded fallback for compatibility
                if self.is_code_active() {
                    self.skip_whitespace(buffer);
                    if buffer.front() == Some(&'(') {
                        buffer.pop_front();
                        let mut name = String::new();
                        while let Some(c) = buffer.pop_front() {
                            if c == ')' {
                                break;
                            }
                            name.push(c);
                        }
                        let name = name.trim().to_string();
                        let boilerplate = format!(
                            "typedef uvm_object_registry#({}, \"{}\") type_id; \
                             static function type_id get_type(); \
                             return type_id::get(); endfunction", 
                            name, name
                        );
                        for ch in boilerplate.chars().rev() {
                            buffer.push_front(ch);
                        }
                    }
                }
            }
            _ => {
                // It is a macro expansion!
                if self.is_code_active() {
                    if let Some(mdef) = self.macro_env.get(directive).cloned() {
                        let mut actuals = Vec::new();
                        if mdef.args.is_some() {
                            self.skip_whitespace(buffer);
                            if buffer.front() == Some(&'(') {
                                buffer.pop_front(); // consume '('
                                let mut current_arg = String::new();
                                let mut depth = 0;
                                while let Some(c) = buffer.pop_front() {
                                    if c == '(' {
                                        depth += 1;
                                        current_arg.push(c);
                                    } else if c == ')' {
                                        if depth == 0 {
                                            actuals.push(current_arg.trim().to_string());
                                            break;
                                        } else {
                                            depth -= 1;
                                            current_arg.push(c);
                                        }
                                    } else if c == ',' {
                                        if depth == 0 {
                                            actuals.push(current_arg.trim().to_string());
                                            current_arg.clear();
                                        } else {
                                            current_arg.push(c);
                                        }
                                    } else {
                                        current_arg.push(c);
                                    }
                                }
                            } else {
                                return Err(format!("Macro '{}' expects arguments but none were provided", directive));
                            }
                        }

                        // Perform macro substitution
                        let substituted = if let Some(ref formals) = mdef.args {
                            self.substitute_macro_args(&mdef.body, formals, &actuals)
                        } else {
                            mdef.body.clone()
                        };

                        // Token pasting `` and stringification `"
                        let cleaned = self.process_token_pasting(&substituted);
                        let stringified = cleaned.replace("`\"", "\"");

                        // Push substituted body back to the buffer for recursive preprocessing
                        for ch in stringified.chars().rev() {
                            buffer.push_front(ch);
                        }
                    } else {
                        // Unrecognized macro: keep it as a token for the lexer
                        output.push('`');
                        output.push_str(directive);
                    }
                }
            }
        }
        Ok(())
    }

    fn substitute_macro_args(&self, body: &str, formals: &[MacroArg], actuals: &[String]) -> String {
        let mut result = String::new();
        let mut chars: VecDeque<char> = body.chars().collect();
        while let Some(c) = chars.pop_front() {
            if c.is_alphanumeric() || c == '_' {
                let mut id = String::new();
                id.push(c);
                while let Some(&next_c) = chars.front() {
                    if next_c.is_alphanumeric() || next_c == '_' {
                        id.push(chars.pop_front().unwrap());
                    } else {
                        break;
                    }
                }
                
                if let Some(idx) = formals.iter().position(|f| f.name == id) {
                    let mut val = None;
                    if idx < actuals.len() && !actuals[idx].is_empty() {
                        val = Some(actuals[idx].clone());
                    } else if let Some(ref def) = formals[idx].default_value {
                        val = Some(def.clone());
                    }
                    if let Some(v) = val {
                        result.push_str(&v);
                    }
                } else {
                    result.push_str(&id);
                }
            } else {
                result.push(c);
            }
        }
        result
    }

    fn process_token_pasting(&self, body: &str) -> String {
        let mut cleaned = String::new();
        let parts: Vec<&str> = body.split("``").collect();
        for (i, part) in parts.iter().enumerate() {
            if i == 0 {
                cleaned.push_str(part);
            } else {
                let trimmed_cleaned = cleaned.trim_end().to_string();
                let trimmed_part = part.trim_start();
                cleaned = trimmed_cleaned + trimmed_part;
            }
        }
        cleaned
    }

    fn read_identifier(&self, buffer: &mut VecDeque<char>) -> String {
        let mut id = String::new();
        while let Some(&c) = buffer.front() {
            if c.is_alphanumeric() || c == '_' {
                id.push(buffer.pop_front().unwrap());
            } else {
                break;
            }
        }
        id
    }

    fn skip_whitespace(&self, buffer: &mut VecDeque<char>) {
        while let Some(&c) = buffer.front() {
            if c.is_whitespace() {
                buffer.pop_front();
            } else {
                break;
            }
        }
    }

    fn skip_whitespace_no_newline(&self, buffer: &mut VecDeque<char>) {
        while let Some(&c) = buffer.front() {
            if c.is_whitespace() && c != '\n' {
                buffer.pop_front();
            } else {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source_mgr::SourceManager;

    #[test]
    fn test_preprocessor_simple_macro() {
        let mut src_mgr = SourceManager::new();
        let mut preprocessor = Preprocessor::new(&mut src_mgr);
        let input = "`define MY_VAL 42\nint x = `MY_VAL;";
        let output = preprocessor.preprocess_str(input, Path::new(".")).unwrap();
        assert_eq!(output.trim(), "int x = 42;");
    }

    #[test]
    fn test_preprocessor_parameterized_macro() {
        let mut src_mgr = SourceManager::new();
        let mut preprocessor = Preprocessor::new(&mut src_mgr);
        let input = "`define ADD(a, b) a + b\nint x = `ADD(10, 20);";
        let output = preprocessor.preprocess_str(input, Path::new(".")).unwrap();
        assert_eq!(output.trim(), "int x = 10 + 20;");
    }

    #[test]
    fn test_preprocessor_conditionals() {
        let mut src_mgr = SourceManager::new();
        let mut preprocessor = Preprocessor::new(&mut src_mgr);
        let input = "
            `define FOO
            `ifdef FOO
                int x = 1;
            `else
                int x = 2;
            `endif
            `ifndef BAR
                int y = 3;
            `endif
        ";
        let output = preprocessor.preprocess_str(input, Path::new(".")).unwrap();
        assert!(output.contains("int x = 1;"));
        assert!(!output.contains("int x = 2;"));
        assert!(output.contains("int y = 3;"));
    }

    #[test]
    fn test_preprocessor_pasting_and_stringification() {
        let mut src_mgr = SourceManager::new();
        let mut preprocessor = Preprocessor::new(&mut src_mgr);
        let input = "
            `define GLUE(a, b) a `` b
            `define STRINGIFY(a) `\"a`\"
            int `GLUE(var, _name) = 10;
            string s = `STRINGIFY(hello);
        ";
        let output = preprocessor.preprocess_str(input, Path::new(".")).unwrap();
        assert!(output.contains("int var_name = 10;"));
        assert!(output.contains("string s = \"hello\";"));
    }

    #[test]
    fn test_preprocessor_comments() {
        let mut src_mgr = SourceManager::new();
        let mut preprocessor = Preprocessor::new(&mut src_mgr);
        let input = "
            // `define SHOULD_NOT_EXIST
            /*
            `define ALSO_SHOULD_NOT_EXIST
            */
            `ifdef SHOULD_NOT_EXIST
                int x = 1;
            `endif
        ";
        let output = preprocessor.preprocess_str(input, Path::new(".")).unwrap();
        assert!(!output.contains("int x = 1;"));
    }

    #[test]
    fn test_preprocessor_default_arguments() {
        let mut src_mgr = SourceManager::new();
        let mut preprocessor = Preprocessor::new(&mut src_mgr);
        let input = "
            `define MULTIPLY(a = 10, b = 20) a * b
            int val1 = `MULTIPLY(5, 6);
            int val2 = `MULTIPLY(5);
            int val3 = `MULTIPLY(, 15);
            int val4 = `MULTIPLY();
        ";
        let output = preprocessor.preprocess_str(input, Path::new(".")).unwrap();
        assert!(output.contains("int val1 = 5 * 6;"));
        assert!(output.contains("int val2 = 5 * 20;"));
        assert!(output.contains("int val3 = 10 * 15;"));
        assert!(output.contains("int val4 = 10 * 20;"));
    }
}

