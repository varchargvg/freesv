use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc; // Added missing Arc import

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

pub struct SourceFile {
    pub path: PathBuf,
    pub source: String,
    pub line_offsets: Vec<usize>,
}

impl SourceFile { // Fixed typo from 'SoruceFile'
    pub fn new(path: PathBuf, source: String) -> Self { // Fixed 'pathBuf' to 'PathBuf'
        let mut line_offsets = vec![0];
        for (i, ch) in source.char_indices() {
            if ch == '\n' {
                line_offsets.push(i + 1);
            }
        }
        Self { path, source, line_offsets }
    }

    pub fn get_line_col(&self, offset: usize) -> (usize, usize) { // Fixed 'unsize' to 'usize'
        let line = match self.line_offsets.binary_search(&offset) {
            Ok(idx) => idx,
            Err(idx) => idx - 1,
        };
        let col = offset - self.line_offsets[line];
        (line + 1, col + 1) 
    }
}

pub struct SourceManager {
    pub files: Vec<Arc<SourceFile>>,
}

impl SourceManager {
    pub fn new() -> Self {
        Self { files: Vec::new() }
    }

    pub fn load_file(&mut self, path: &Path) -> std::io::Result<Arc<SourceFile>> {
        let source = fs::read_to_string(path)?;
        let file = Arc::new(SourceFile::new(path.to_path_buf(), source));
        self.files.push(Arc::clone(&file));
        Ok(file)
    }
}
