//! Reads Embrilliance designs (`.be`). Written from scratch; how the file is put together is in `FORMAT.md`.

mod across;
mod file;
mod intent;
mod line;
mod rails;
#[cfg(test)]
mod tests;

use std::process::ExitCode;

const INFO: &str = r#"{
  "contract": 1,
  "id": "be",
  "name": "Embrilliance designs",
  "extensions": [".be"],
  "reads": {"design": ["satin", "fill", "run", "manual"]},
  "writes": {}
}"#;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match (words.first(), words.last()) {
        (Some(&"info"), _) => Ok(INFO.to_string()),
        (Some(&"read"), Some(name)) if words.len() > 1 => std::fs::read(name)
            .map_err(|e| format!("{name}: {e}"))
            .and_then(|data| file::parse(&data))
            .and_then(|page| intent::document(&page))
            .map(|doc| serde_json::to_string(&doc).expect("a document is always JSON")),
        (Some(&"write"), _) => Err("Embrilliance files can only be read".into()),
        _ => Err("use: info | read FILE".into()),
    };
    match done {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
