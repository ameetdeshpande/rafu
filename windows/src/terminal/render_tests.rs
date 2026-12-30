//! Exercise the real VT parser, complete window layout and egui tessellation
//! without requiring a shell, graphics driver or an interactive desktop.
use super::*;
use crate::{App, Content, groups::Pane, view};

fn fixture() -> Terminal {
    Terminal {
        #[cfg(windows)]
        process: CloseHandle::default(),
        endpoint: None,
        display: Arc::new(Mutex::new(vt100::Parser::new_with_callbacks(
            90,
            120,
            1500,
            Replies::default(),
        ))),
        repaint_pending: Arc::default(),
        send: mpsc::sync_channel(1).0,
        done: mpsc::channel().1,
        end: None,
        name: "Command Prompt".into(),
        dimensions: (90, 120),
        focus: true,
        scroll: 0.,
        overflow: false,
    }
}

#[test]
fn burst_requests_one_output_frame_until_polled() {
    let ctx = Context::default();
    let mut t = fixture();
    let _ = ctx.run(Default::default(), |_| {});
    for _ in 0..5000 {
        request_output_frame(&ctx, &t.repaint_pending);
    }
    assert_eq!(ctx.repaint_causes().len(), 0);
    let _ = ctx.run(Default::default(), |_| {});
    assert_eq!(ctx.repaint_causes().len(), 1);
    t.poll();
    assert!(!t.repaint_pending.load(Ordering::Relaxed));
    request_output_frame(&ctx, &t.repaint_pending);
    assert!(t.repaint_pending.load(Ordering::Relaxed));
}

#[test]
fn three_way_cmd_output_at_192_dpi_stays_inside_each_pane() {
    let ctx = Context::default();
    view::theme(&ctx);
    ctx.enable_accesskit();
    let mut app = App {
        root: Some("fixture".into()),
        viewport: vec2(1000., 500.),
        ..Default::default()
    };
    app.tree.insert(
        Default::default(),
        Arc::new(
            (0..25)
                .map(|i| (format!("example-{i}.cmd").into(), false))
                .collect(),
        ),
    );
    for i in 0..3 {
        app.add(Content::Terminal(Shell::Command), String::new());
        app.board.cards[i].terminal = Some(fixture());
    }
    let split = |down, a, b| Pane::Split {
        down,
        ratio: 0.5,
        children: Box::new([a, b]),
    };
    app.board.groups.push(split(
        false,
        Pane::Leaf(0),
        split(true, Pane::Leaf(1), Pane::Leaf(2)),
    ));
    app.expanded_terminal = Some(2);
    // Give each terminal an unmistakable background color. Only its pane
    // may submit triangles with that color, even while dimensions change.
    let mut peak = 0;
    for (frame, size) in [
        vec2(1280., 709.),
        vec2(1180., 640.),
        vec2(1280., 709.),
        vec2(1280., 709.),
    ]
    .into_iter()
    .enumerate()
    {
        if frame < 3 {
            for (i, card) in app.board.cards.iter().enumerate() {
                let mut vt = card.terminal.as_ref().unwrap().display.lock().unwrap();
                let start = frame * 2000 + 1;
                let end = ((frame + 1) * 2000).min(5000);
                for line in start..=end {
                    vt.process(format!("{line}\r\n").as_bytes());
                }
                vt.process(format!("\x1b[48;2;23;51;{}m", 100 + i).as_bytes());
                for _ in 0..50 {
                    vt.process(b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUV\r\n");
                }
                vt.process(format!("\x1b[0mDONE-{end}-{i}\r\nC:\\QA>").as_bytes());
            }
        }
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(2.);
        let mut panes = [Rect::NOTHING; 3];
        let out = ctx.run(input, |ctx| {
            app.top(ctx);
            app.side(ctx);
            CentralPanel::default()
                .frame(Frame::new().inner_margin(12))
                .show(ctx, |ui| {
                    app.tabs(ui);
                    app.canvas(ui);
                    for (n, pane) in panes.iter_mut().enumerate() {
                        *pane = ctx
                            .read_response(ui.id().with(("terminal-tab", app.board_generation, n)))
                            .unwrap()
                            .interact_rect;
                        assert!(
                            pane.left() > 232.
                                && pane.top() > 100.
                                && pane.right() <= size.x
                                && pane.bottom() <= size.y
                        );
                    }
                });
            view::sync_gl(&ctx.debug_painter());
        });
        assert_eq!(out.pixels_per_point, 2.);
        let tree = out.platform_output.accesskit_update.unwrap();
        for name in ["Workspace", "Files", "example-0.cmd", "Split right"] {
            assert!(
                tree.nodes.iter().any(|(_, n)| n.label() == Some(name)),
                "Missing {name}"
            );
        }
        if frame >= 2 {
            for i in 0..3 {
                let marker = format!("DONE-5000-{i}");
                assert!(
                    tree.nodes
                        .iter()
                        .any(|(_, n)| n.value().is_some_and(|v| v.contains(&marker))),
                    "Missing {marker}"
                );
            }
        }
        let row_height = ctx.fonts_mut(|f| f.row_height(&FontId::monospace(14.)));
        let mut colored = [0; 3];
        for primitive in ctx.tessellate(out.shapes, out.pixels_per_point) {
            let epaint::Primitive::Mesh(mesh) = primitive.primitive else {
                continue;
            };
            assert!(mesh.is_valid() && mesh.indices.len() % 3 == 0);
            peak = peak.max(mesh.vertices.len());
            assert!(mesh.vertices.len() < 65536);
            for v in mesh.vertices {
                assert!(v.pos.is_finite() && v.uv.is_finite());
                let [23, 51, b @ 100..=102, 255] = v.color.to_array() else {
                    continue;
                };
                let i = usize::from(b - 100);
                assert!(panes[i].contains_rect(primitive.clip_rect));
                assert!(primitive.clip_rect.height() <= 8. * row_height + 2.01);
                colored[i] += 1;
            }
        }
        for (vertices, pane) in colored.into_iter().zip(panes) {
            // A solid row must use one background quad, not a quad per cell.
            assert!(vertices > 0 && vertices as f32 <= 4. * (pane.height() / row_height).ceil());
        }
    }
    println!("3 panes, 5000 lines per pane, 192 DPI, peak {peak} vertices per draw");
}
