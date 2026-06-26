use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct Symbol {
    pub name: String,
    pub data_type: String,
    pub kind: SymbolKind,
}

#[derive(Debug, Clone)]
pub enum SymbolKind {
    Variable,
    Method,
    Class,
}

pub struct SymbolTable {
    // Maps class name -> (variable name -> Symbol)
    pub table: HashMap<String, HashMap<String, Symbol>>,
}

impl SymbolTable {
    pub fn new() -> Self {
        Self { table: HashMap::new() }
    }

    pub fn define_variable(&mut self, class_name: &str, name: String, data_type: String) {
        let class_entry = self.table.entry(class_name.to_string()).or_insert(HashMap::new());
        class_entry.insert(name.clone(), Symbol {
            name,
            data_type,
            kind: SymbolKind::Variable,
        });
    }

    pub fn lookup(&self, class_name: &str, var_name: &str) -> Option<&Symbol> {
        self.table.get(class_name)?.get(var_name)
    }

    /// Recursively looks up a variable in the class and its parents
    pub fn lookup_with_inheritance(
        &self, 
        class_name: &str, 
        var_name: &str, 
        parent_map: &HashMap<String, String>
    ) -> Option<&Symbol> {
        // 1. Check current class
        if let Some(sym) = self.lookup(class_name, var_name) {
            return Some(sym);
        }
        
        // 2. Check parent if it exists
        if let Some(parent_name) = parent_map.get(class_name) {
            return self.lookup_with_inheritance(parent_name, var_name, parent_map);
        }
        
        None
    }
}
