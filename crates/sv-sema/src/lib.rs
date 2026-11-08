pub mod symbol_table;
pub mod elaborator;
pub mod ty;
pub mod const_fold;
pub mod resolver;

pub use symbol_table::{SymbolTable, Symbol, SymbolKind};
pub use elaborator::{Elaborator, ElaboratedModule};
pub use ty::{Type, TypeChecker};
pub use const_fold::fold_expression;
pub use resolver::NamespaceResolver;
