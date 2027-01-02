//! Presses through a written task and photographs each step, for looking at a route as its
//! author meets it.
use super::*;

/// `ENEDI_WALK=script.txt cargo test walk_script -- --ignored --nocapture`. Each line is one of
/// `flow NAME`, `page NAME`, `click KEY` or `type TEXT`. The pictures, a list of what can be
/// pressed in each and the number of presses so far go to `/tmp/walk`.
#[test]
#[ignore]
fn walk_script() {
    std::fs::create_dir_all("/tmp/walk").expect("folder for the pictures");
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
    let script = std::fs::read_to_string(std::env::var("ENEDI_WALK").expect("script")).unwrap();
    let gpu = Gpu::headless();
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let target = Offscreen::new(&gpu.device, 1440, 900);
    let mut rt: Option<Runtime<Studio>> = None;
    let (mut flow, mut n, mut presses) = (String::new(), 0, 0);
    for line in script.lines().filter(|l| !l.trim().is_empty()) {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        if word == "flow" {
            let env = Env {
                system_dark: true,
                scale: 1.0,
            };
            let mut fresh = Runtime::new(Studio::sample(), view, (1440.0, 900.0), env);
            fresh.state.ui_zoom_user = 0.75;
            for font in [
                &include_bytes!("../../assets/fonts/IMFeENrm28P.ttf")[..],
                include_bytes!("../../assets/fonts/IMFeENsc28P.ttf"),
                include_bytes!("../../assets/fonts/Alegreya-Regular.ttf"),
                include_bytes!("../../assets/fonts/Alegreya-Medium.ttf"),
            ] {
                fresh.add_font(font.to_vec());
            }
            fresh.set_font_families("Alegreya", "ui-monospace");
            fresh.frame(0.0);
            rt = Some(fresh);
            flow = rest.into();
            (n, presses) = (0, 0);
            continue;
        }
        let rt = rt.as_mut().unwrap();
        match word {
            "page" => match rest {
                "play" => rt.state.show_play(),
                "scenarios" => rt.state.show_custom(),
                "board" => rt.state.open_scenario_board("ember-hollow"),
                "rules" => rt.state.show_my_rules(),
                "shop" => rt.state.show_library(),
                other => rt.state.open_ruleset(other),
            },
            "click" => {
                rt.invalidate();
                settle(rt);
                if let Some((x, y)) = rt.find(rest) {
                    rt.pointer_move(x, y);
                    rt.pointer_down(x, y);
                    rt.pointer_up(x, y);
                    presses += 1;
                    if !(0.0..=1200.0).contains(&y) {
                        println!("{flow}: {rest} OFF SCREEN at {x},{y}");
                    }
                } else {
                    println!("{flow}: NO {rest}");
                }
            }
            "type" => type_into(rt, rest),
            _ => panic!("{word}"),
        }
        rt.invalidate();
        settle(rt);
        n += 1;
        renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, rt);
        let path = format!("/tmp/walk/{flow}-{n:02}.png");
        rune::render::write_png(
            std::path::Path::new(&path),
            1440,
            900,
            &target.read(&gpu.device),
        )
        .unwrap();
        std::fs::write(format!("/tmp/walk/{flow}-{n:02}.json"), rt.a11y_json()).unwrap();
        println!(
            "{flow} {n:02} [{presses}] {line} -> status: {}",
            rt.state.status
        );
    }
}
