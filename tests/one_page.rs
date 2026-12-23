//! Drawing one page alone gives what that page has when all are drawn.

use nightingale_core::draw::draw_high_level::render_score;
use nightingale_core::ngl::{interpret_heap, NglFile};
use nightingale_core::render::{CommandRenderer, RenderCommand};

#[test]
fn a_page_alone_is_the_same() {
    let mut pages = 0;
    for entry in std::fs::read_dir("tests/fixtures").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "ngl") {
            continue;
        }
        let ngl = NglFile::read_from_bytes(&std::fs::read(&path).unwrap()).unwrap();
        let score = interpret_heap(&ngl).unwrap();
        let mut all = CommandRenderer::new();
        render_score(&score, &mut all);
        for part in all
            .commands()
            .split_inclusive(|c| *c == RenderCommand::EndPage)
        {
            let RenderCommand::BeginPage(number) = part
                .iter()
                .find(|c| matches!(c, RenderCommand::BeginPage(_)))
                .unwrap()
            else {
                unreachable!()
            };
            let mut one = CommandRenderer::new();
            one.set_only_page(*number);
            render_score(&score, &mut one);
            let mut found = one
                .commands()
                .split_inclusive(|c| *c == RenderCommand::EndPage)
                .filter(|p| p.contains(&RenderCommand::BeginPage(*number)));
            assert!(found.next() == Some(part), "{path:?} page {number}");
            pages += 1;
        }
    }
    assert!(pages > 100);
}
