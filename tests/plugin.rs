//! Started by Restitcher, like any plugin. What it reads is tested in `src/tests.rs`.
use restitcher_core::plugin::Plugin;
use std::path::Path;

#[test]
fn is_a_read_only_plugin_that_explains_itself() {
    let plugin = Plugin::load(Path::new(env!("CARGO_BIN_EXE_restitcher-plugin-be"))).unwrap();
    assert_eq!((plugin.info.id.as_str(), plugin.info.writes.is_empty()), ("be", true));
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("something else.be");
    std::fs::write(&file, "hello").unwrap();
    let e = plugin.read(&file).unwrap_err().to_string();
    assert!(e.contains("not an Embrilliance design"), "{e}");
}
