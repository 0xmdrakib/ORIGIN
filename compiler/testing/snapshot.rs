use super::*;
use std::{collections::BTreeSet, fs};
#[derive(Debug)]
pub(super) struct Snapshot {
    root: PathBuf,
    pub sources: BTreeMap<String, String>,
    pub errors: BTreeMap<String, String>,
    pub bytes: usize,
    limits: Limits,
    overflow: bool,
    folded: BTreeSet<String>,
    reader: Option<crate::transaction::SourceRead>,
}
impl Snapshot {
    pub fn new(root: PathBuf, limits: Limits) -> Result<Self, ProjectDiagnostic> {
        let reader = Some(crate::transaction::SourceRead::new(&root)?);
        let mut value = Self {
            root,
            sources: BTreeMap::new(),
            errors: BTreeMap::new(),
            bytes: 0,
            limits,
            overflow: false,
            folded: BTreeSet::new(),
            reader,
        };
        for module in crate::stdlib::MODULES {
            value.insert(module.key, module.source.into())?;
        }
        Ok(value)
    }
    fn insert(&mut self, path: &str, source: String) -> Result<(), ProjectDiagnostic> {
        if self.sources.len() + self.errors.len() >= self.limits.sources
            || self
                .bytes
                .checked_add(source.len())
                .is_none_or(|n| n > self.limits.source_bytes)
        {
            self.overflow = true;
            return Err(error(
                path,
                "E0812",
                "test source snapshot capacity exceeded",
            ));
        }
        self.bytes += source.len();
        self.folded.insert(path.to_ascii_lowercase());
        self.sources.insert(path.into(), source);
        Ok(())
    }
    pub fn check(&self) -> Result<(), ProjectDiagnostic> {
        if let Some(reader) = &self.reader {
            reader.check()?;
        }
        if self.overflow {
            Err(error(
                "<tests>",
                "E0812",
                "test source snapshot capacity exceeded",
            ))
        } else {
            Ok(())
        }
    }
    pub fn freeze(&mut self) -> Result<(), ProjectDiagnostic> {
        self.check()?;
        self.reader = None;
        Ok(())
    }
    pub fn read(&mut self, path: &str) -> Result<String, String> {
        if let Some(source) = self.sources.get(path) {
            return Ok(source.clone());
        }
        if let Some(error) = self.errors.get(path) {
            return Err(error.clone());
        }
        if self.sources.len() + self.errors.len() >= self.limits.sources {
            self.overflow = true;
            return Err("test source snapshot capacity exceeded".into());
        }
        let folded = path.to_ascii_lowercase();
        if !self.folded.insert(folded) {
            let message = "test snapshot paths differ only in letter case".to_string();
            self.errors.insert(path.into(), message.clone());
            return Err(message);
        }
        let result = (|| {
            let target = fs::canonicalize(self.root.join(path))
                .map_err(|e| format!("source lookup failed ({:?})", e.kind()))?;
            if !target.starts_with(&self.root) {
                return Err("canonical target escapes the test root".into());
            }
            if !fs::metadata(&target)
                .map_err(|e| format!("source metadata failed ({:?})", e.kind()))?
                .is_file()
            {
                return Err("source is not a regular file".into());
            }
            self.reader
                .as_mut()
                .expect("unfrozen snapshot")
                .read(&target)
        })();
        match result {
            Ok(source) => {
                self.insert(path, source.clone())
                    .map_err(|_| "test source snapshot capacity exceeded".to_string())?;
                Ok(source)
            }
            Err(message) => {
                self.errors.insert(path.into(), message.clone());
                Err(message)
            }
        }
    }
    pub fn frozen(&self, path: &str) -> Result<String, String> {
        self.sources.get(path).cloned().ok_or_else(|| {
            self.errors
                .get(path)
                .cloned()
                .unwrap_or_else(|| "source is absent from the frozen test snapshot".into())
        })
    }
}
