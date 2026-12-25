//! Reads and writes Embrilliance designs (`.be`). Written from scratch; how the file is put together is in `FORMAT.md`.

mod across;
mod file;
mod intent;
mod line;
mod pack;
mod rails;
#[cfg(test)]
mod tests;
mod write;

use embroidery_intent::{Document, Warning};
use plugin_common::Plugin;
use std::path::Path;
use std::process::ExitCode;

const INFO: &str = concat!(r#"{
  "contract": 1,
  "version": ""#, env!("CARGO_PKG_VERSION"), r#"",
  "id": "be",
  "name": "Embrilliance designs",
  "extensions": [".be"],
  "reads": {"design": ["satin", "fill", "run", "manual"]},
  "writes": {"design": ["satin", "fill", "run", "manual"]}
}"#);

fn read(name: &Path) -> Result<Document, String> {
    let data = std::fs::read(name).map_err(|e| format!("{}: {e}", name.display()))?;
    intent::document(&file::parse(&data)?)
}

fn write(doc: &Document, name: &Path) -> Result<Vec<Warning>, String> {
    let (data, warnings) = write::write(doc)?;
    std::fs::write(name, data).map_err(|e| format!("{}: {e}", name.display()))?;
    Ok(warnings)
}

fn main() -> ExitCode {
    Plugin { info: INFO, read: Some(read), write: Some(write), recognizes: None }.run()
}
