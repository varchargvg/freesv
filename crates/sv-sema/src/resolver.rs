use std::collections::{HashMap, HashSet};

pub struct NamespaceResolver {
    pub package_symbols: HashMap<String, HashSet<String>>,
    pub imports: Vec<String>,
}

impl NamespaceResolver {
    pub fn new() -> Self {
        Self {
            package_symbols: HashMap::new(),
            imports: Vec::new(),
        }
    }

    pub fn register_package_symbol(&mut self, package_name: &str, symbol_name: &str) {
        self.package_symbols
            .entry(package_name.to_string())
            .or_insert(HashSet::new())
            .insert(symbol_name.to_string());
    }

    pub fn resolve_symbol(&self, name: &str, local_declarations: &HashSet<String>) -> Option<String> {
        if name.contains("::") {
            return Some(name.to_string());
        }

        if local_declarations.contains(name) {
            return Some(name.to_string());
        }

        for imp in &self.imports {
            if let Some(syms) = self.package_symbols.get(imp) {
                if syms.contains(name) {
                    return Some(format!("{}::{}", imp, name));
                }
            }
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_namespace_resolution() {
        let mut resolver = NamespaceResolver::new();
        resolver.register_package_symbol("uvm_pkg", "uvm_driver");
        resolver.register_package_symbol("my_pkg", "my_class");

        // Active imports
        resolver.imports.push("uvm_pkg".to_string());

        let local_declarations = HashSet::new();

        // Should resolve uvm_driver via uvm_pkg import
        let resolved = resolver.resolve_symbol("uvm_driver", &local_declarations);
        assert_eq!(resolved, Some("uvm_pkg::uvm_driver".to_string()));

        // Should NOT resolve my_class since my_pkg is not imported
        let unresolved = resolver.resolve_symbol("my_class", &local_declarations);
        assert_eq!(unresolved, None);
    }
}
