//! Started by Restitcher, like any plugin. What it reads and writes is tested in `src/tests.rs`.
use embroidery_intent::{Document, Object, ObjectKind, Thread};
use restitcher_core::plugin::Plugin;
use std::path::Path;

#[test]
fn reads_writes_and_explains_itself() {
    let plugin = Plugin::load(Path::new(env!("CARGO_BIN_EXE_restitcher-plugin-be"))).unwrap();
    assert_eq!((plugin.info.id.as_str(), plugin.info.writes.is_empty()), ("be", false));
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("something else.be");
    std::fs::write(&file, "hello").unwrap();
    let e = plugin.read(&file).unwrap_err().to_string();
    assert!(e.contains("not an Embrilliance design"), "{e}");

    let mut doc = Document::design("test");
    assert!(plugin.write(&doc, &file).is_err(), "a design without anything");
    doc.palette = vec![Thread { id: "t1".into(), hex: "#204080".into(), ..Default::default() }];
    doc.objects = Some(vec![Object { id: "o1".into(), thread: Some("t1".into()), kind: ObjectKind::Run, path: Some("M 0,0 L 20,0 L 20,15".into()), ..Default::default() }]);
    assert!(plugin.write(&doc, &file).unwrap().is_empty());
    let back = plugin.read(&file).unwrap().objects.unwrap();
    assert_eq!((back.len(), back[0].kind, back[0].path.as_deref()), (1, ObjectKind::Run, Some("M -10,-7.5 L 10,-7.5 L 10,7.5")));
}

/// From here to Ink/Stitch and ZigZag, from each of them to here, and back: where is the design on the hoop?
#[test]
fn a_design_keeps_its_place_on_the_hoop() {
    let own = Plugin::load(Path::new(env!("CARGO_BIN_EXE_restitcher-plugin-be"))).unwrap();
    let all = [
        own,
        Plugin::built_in(|words, input| restitcher_plugin_inkstitch::PLUGIN.answer(words, || Ok(input.into()))).unwrap(),
        Plugin::built_in(|words, input| restitcher_plugin_zigzag::PLUGIN.answer(words, || Ok(input.into()))).unwrap(),
    ];
    let folder = tempfile::tempdir().unwrap();
    let out = restitcher_core::kit::place(&all.iter().collect::<Vec<_>>(), folder.path()).unwrap();
    assert_eq!(out.failed, Vec::<String>::new());
    let announced = out.passed.iter().filter(|p| p.contains("announced")).count();
    assert_eq!((out.passed.len(), announced), (3 * 3 * 5, 0));
}
