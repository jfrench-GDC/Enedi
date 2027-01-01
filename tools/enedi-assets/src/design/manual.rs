//! The printed companion to the guide, page by page.

use super::print::{self, Align, Face, Printer};
use super::{text as field, Places};
use krilla::image::Image;
use serde_json::Value;
use Align::{Centre, Left, Right};
use Face::{Body, Fell, Medium, SmallCaps};

pub const PAGES: usize = 37;

type Done = Result<(), String>;

struct Manual<'a> {
    out: Printer,
    places: &'a Places,
    data: &'a Value,
    ink: &'a str,
    bone: &'a str,
    red: &'a str,
    paper: &'a str,
    soft: &'a str,
}

impl Manual<'_> {
    fn label(&mut self, x: f32, y: f32, words: &str) -> Done {
        self.out.text(x, y, words, SmallCaps, 13.0, self.red, Left)
    }

    fn words(&mut self, x: f32, y: f32, words: &str, width: f32, size: f32) -> Result<f32, String> {
        self.out.para(x, y, words, width, size, Body, self.ink)
    }

    fn art(&self, name: &str) -> Result<Image, String> {
        print::picture(&self.places.art.join(format!("{name}.svg")))
    }

    fn drawing(&mut self, name: &str, x: f32, y: f32, w: f32, h: f32) -> Done {
        let image = self.art(name)?;
        self.out.picture(&image, x, y, w, h)
    }

    fn page(&mut self, section: &str, name: &str, key: Option<&str>) -> Done {
        self.out.page(Some(name), key);
        self.out
            .rect(0.0, 0.0, print::WIDTH, print::HEIGHT, self.paper)?;
        self.out.rect(42.0, 49.0, 528.0, 1.0, self.red)?;
        self.label(42.0, 38.0, section)?;
        self.out.text(
            570.0,
            38.0,
            "Enedi Engine",
            SmallCaps,
            13.0,
            self.ink,
            Right,
        )?;
        let size = (520.0 / self.out.width(name, Fell, 1.0)?).min(40.0);
        self.out
            .text(42.0, 107.0, name, Fell, size, self.ink, Left)?;
        self.out.rect(42.0, 741.0, 528.0, 0.65, self.soft)?;
        let foot = "Brand & Design System    /    First edition";
        self.out
            .text(42.0, 762.0, foot, SmallCaps, 11.0, self.soft, Left)?;
        let number = format!("{:02}", self.out.number());
        self.out
            .text(570.0, 762.0, &number, Medium, 13.0, self.red, Right)
    }

    fn plate(&mut self, index: usize, section: &str, key: Option<&str>) -> Done {
        let data = self.data;
        let chapter = &data["chapters"][index];
        self.page(section, field(chapter, "title"), key)?;
        self.out.para(
            43.0,
            147.0,
            field(chapter, "intro"),
            522.0,
            19.0,
            Fell,
            self.red,
        )?;
        self.drawing(field(chapter, "art"), 54.0, 192.0, 504.0, 283.0)?;
        for (j, part) in ["a", "b", "c"].into_iter().enumerate() {
            let y = 511.0 + j as f32 * 75.0;
            self.label(43.0, y, &format!("0{}", j + 1))?;
            self.words(86.0, y, field(chapter, part), 478.0, 13.5)?;
        }
        Ok(())
    }

    fn rows(&mut self, y: f32, gap: f32, rows: &[(&str, &str)]) -> Done {
        for (j, (name, words)) in rows.iter().enumerate() {
            let y = y + j as f32 * gap;
            self.out.rect(42.0, y - 23.0, 528.0, 0.5, self.soft)?;
            self.out.para(42.0, y, name, 143.0, 17.0, Fell, self.red)?;
            if self.words(201.0, y, words, 365.0, 13.4)? > y + gap {
                return Err(format!("The row {name:?} runs into the next"));
            }
        }
        Ok(())
    }

    fn cover(&mut self) -> Done {
        self.out.page(None, None);
        self.out
            .rect(0.0, 0.0, print::WIDTH, print::HEIGHT, self.bone)?;
        self.out.rect(0.0, 0.0, 612.0, 8.0, self.red)?;
        self.drawing("lockup", 191.0, 46.0, 230.0, 61.0)?;
        self.drawing("hero-woodcut", 100.0, 135.0, 412.0, 374.0)?;
        self.out.text(
            306.0,
            579.0,
            "Brand & Design System",
            Fell,
            49.0,
            self.ink,
            Centre,
        )?;
        let line = "A field guide for designing, writing and building Enedi";
        self.out
            .text(306.0, 624.0, line, Body, 17.0, self.red, Centre)?;
        self.out.rect(42.0, 704.0, 528.0, 1.0, self.red)?;
        self.label(42.0, 731.0, "First edition    /    Release candidate 1")?;
        self.out.text(
            570.0,
            731.0,
            "Workbench v1.3",
            SmallCaps,
            13.0,
            self.ink,
            Right,
        )
    }

    fn contents(&mut self) -> Done {
        self.page("Reader’s guide", "Using this book", None)?;
        self.words(42.0, 155.0, "Begin with the decision a person is trying to make. Find its pattern, inspect the reference screen and use the check to review the result.", 509.0, 18.0)?;
        for (j, (name, key, page)) in [
            ("Brand and voice", "brand", 3),
            ("Visual identity", "visual", 5),
            ("Design foundations", "base", 7),
            ("Component catalogue", "parts", 11),
            ("Interaction and rule behaviour", "ux", 17),
            ("Product patterns and screen atlas", "products", 19),
            ("Implementation and review", "release", 37),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 256.0 + j as f32 * 51.0;
            self.out.rect(42.0, y - 27.0, 528.0, 0.5, self.soft)?;
            self.label(42.0, y, &format!("0{}", j + 1))?;
            self.out.text(89.0, y, name, Fell, 21.0, self.ink, Left)?;
            self.out.text(
                566.0,
                y,
                &format!("{page:02}"),
                Medium,
                15.0,
                self.red,
                Right,
            )?;
            self.out.link(42.0, y - 25.0, 528.0, 37.0, key)?;
        }
        self.out.rect(42.0, 609.0, 528.0, 104.0, self.ink)?;
        let bone = self.bone;
        self.out.text(
            59.0,
            637.0,
            "How to read the evidence",
            SmallCaps,
            14.0,
            bone,
            Left,
        )?;
        self.out.para(59.0, 662.0, "The light press and v1.3 captures are references. Component checks, motion, spacing and future marketplace patterns are proposals. The acceptance suite defines engine behaviour. A picture cannot prove it.", 484.0, 12.7, Body, bone)?;
        Ok(())
    }

    fn identity(&mut self) -> Done {
        self.page(
            "02    Visual identity",
            "The standing stone",
            Some("visual"),
        )?;
        self.drawing("lockup", 81.0, 149.0, 450.0, 112.0)?;
        self.out.rect(42.0, 299.0, 528.0, 176.0, self.ink)?;
        self.drawing("lockup-dark", 81.0, 331.0, 450.0, 112.0)?;
        self.drawing("mark", 48.0, 521.0, 90.0, 90.0)?;
        self.drawing("wordmark", 188.0, 511.0, 360.0, 104.0)?;
        self.words(42.0, 657.0, "Use the supplied drawing, including the red rule. Keep it upright and undistorted. On crowded bars use the stone alone with an accessible name. Start with clear space of half the stone’s height. Increase it when the surrounding art is busy.", 520.0, 14.0)?;
        Ok(())
    }

    fn palette(&mut self) -> Done {
        self.page(
            "03    Design foundations",
            "The press palette",
            Some("base"),
        )?;
        let data = self.data;
        for (index, name) in [
            "paper",
            "ink",
            "oxblood",
            "bone-2",
            "ink-deep",
            "ink-raise",
            "reading",
            "reading-soft",
            "kicker",
        ]
        .into_iter()
        .enumerate()
        {
            let x = 42.0 + 176.0 * (index % 3) as f32;
            let y = 144.0 + (index / 3) as f32 * 109.0;
            let colour = field(&data["tokens"]["palette"], name);
            let light = matches!(name, "paper" | "bone-2" | "kicker");
            let on = if light { self.ink } else { self.bone };
            let mut shown = name.replace('-', " ");
            shown[..1].make_ascii_uppercase();
            self.out.rect(x, y, 176.0, 109.0, colour)?;
            self.out
                .text(x + 14.0, y + 38.0, &shown, Fell, 20.0, on, Left)?;
            self.out
                .text(x + 14.0, y + 83.0, colour, Medium, 14.0, on, Left)?;
        }
        self.rows(517.0, 77.0, &[
            ("Paper", "Bone carries reading and authoring. Put darker reading ink on the Book page. Use a paler sheet only to distinguish an object."),
            ("Ink", "Deep ink grounds the rail. Raised ink identifies an active plate. Pair it with a leading rule or current marker."),
            ("Oxblood", "Use for the primary action, links and focus on paper. Use bone for focus on ink. Reserve status colours for meaning."),
        ])
    }

    fn pairs(&mut self) -> Done {
        self.page("03    Design foundations", "Accessible pairs", None)?;
        self.words(42.0, 143.0, "Each strip uses its real foreground and background. Ratios come from design/tokens.yaml and the measured relative luminance.", 517.0, 15.0)?;
        let data = self.data;
        let pairs = data["tokens"]["pairs"]
            .as_object()
            .ok_or("No colour pairs")?;
        for (i, (name, pair)) in pairs.iter().enumerate() {
            let y = 190.0 + i as f32 * 41.0;
            let (fg, bg) = (field(pair, "fg"), field(pair, "bg"));
            self.out.rect(42.0, y, 528.0, 41.0, bg)?;
            self.out
                .text(54.0, y + 26.0, name, Medium, 13.0, fg, Left)?;
            self.out.text(
                287.0,
                y + 26.0,
                &format!("{fg}  /  {bg}"),
                Body,
                13.0,
                fg,
                Left,
            )?;
            let ratio = format!("{} : 1", pair["ratio"]);
            self.out
                .text(548.0, y + 26.0, &ratio, Medium, 13.0, fg, Right)?;
        }
        self.words(42.0, 680.0, "Keep text at 4.5 : 1 or better. Recheck the final render over grain or artwork. Add a word and a recovery action to every warning. Colour alone cannot explain a failure.", 524.0, 13.5)?;
        Ok(())
    }

    fn type_and_rhythm(&mut self) -> Done {
        self.page("03    Design foundations", "Type and rhythm", None)?;
        self.label(42.0, 160.0, "IM Fell English    /    Heading")?;
        self.out
            .text(42.0, 228.0, "Look harder", Fell, 62.0, self.ink, Left)?;
        self.label(42.0, 278.0, "IM Fell English SC    /    Navigation")?;
        self.out.text(
            42.0,
            320.0,
            "Ruleset overview",
            SmallCaps,
            29.0,
            self.ink,
            Left,
        )?;
        self.label(42.0, 371.0, "Alegreya    /    Reading and figures")?;
        self.words(42.0, 413.0, "A lantern burns on top of a barrel. There is a mark in the wax. What do you want to do?", 492.0, 23.0)?;
        self.rows(521.0, 74.0, &[
            ("Studio", "Set the page title at 30–44 px and row titles at 21 px. Use 17 px body text, rising to 18 px in wide editors."),
            ("Details", "Choose lining, tabular figures for prices, odds and rolls. Keep small caps in their natural case. Reserve monospace for technical IDs."),
            ("Public pages", "Fraunces 600 is for the hero duty line and section headings. Keep other titles in Fell. The wordmark is drawn artwork."),
        ])
    }

    fn frame(&mut self) -> Done {
        self.page("03    Design foundations", "The working frame", None)?;
        for (x, w, fill, on, name, size) in [
            (42.0, 91.0, self.ink, self.bone, "Rail", "220"),
            (133.0, 301.0, self.bone, self.ink, "Paper", "Fluid"),
            (434.0, 136.0, self.ink, self.bone, "Inspector", "315–388"),
        ] {
            self.out.rect(x, 142.0, w, 153.0, fill)?;
            self.out
                .text(x + w / 2.0, 210.0, name, Fell, 19.0, on, Centre)?;
            self.out
                .text(x + w / 2.0, 238.0, size, Medium, 14.0, on, Centre)?;
        }
        self.rows(345.0, 78.0, &[
            ("Desktop", "Use 25vw for the inspector within its limits. At 1200 px or less the rail becomes 183 px and the inspector 296 px."),
            ("Menu", "At 1020 px replace the rail with Menu and use a 314 px inspector. At 780 px use a drawer up to 93vw or 360 px. Stack at 550 px."),
            ("Gutters", "Allow 23 px around paper and 29 by 25 px in the inspector. On narrow paper use 19 by 17 px. Start with 4, 6, 8, 12, 16, 24, 32, 48 and 64 px."),
            ("Controls", "Studio buttons start at 36 px with a 7 px gap. Aim for 44 px on touch. Public controls use 48 px and a 52 px primary."),
            ("Motion", "Try 120 ms for feedback and 180 ms for a drawer. With reduced motion, show the end state immediately. Use a 2 px focus ring with a 3 px gap."),
        ])
    }

    fn components(&mut self) -> Done {
        let data = self.data;
        let all = data["components"].as_array().ok_or("No components")?;
        for (j, group) in all.chunks(4).enumerate() {
            let key = (j == 0).then_some("parts");
            self.page("04    Component catalogue", field(&group[0], "family"), key)?;
            for (k, part) in group.iter().enumerate() {
                let y = 154.0 + 145.0 * k as f32;
                self.out.rect(42.0, y - 23.0, 528.0, 0.7, self.soft)?;
                self.label(42.0, y, &format!("{:02}", 4 * j + k + 1))?;
                self.out
                    .text(82.0, y, field(part, "name"), Fell, 22.0, self.ink, Left)?;
                let anatomy = field(part, "anatomy");
                self.out
                    .text(82.0, y + 23.0, anatomy, Medium, 12.5, self.soft, Left)?;
                self.words(82.0, y + 48.0, field(part, "behavior"), 480.0, 13.2)?;
                self.out.rect(82.0, y + 82.0, 2.0, 29.0, self.red)?;
                let check = field(part, "check");
                self.out
                    .para(93.0, y + 92.0, check, 467.0, 12.5, Body, self.red)?;
            }
        }
        Ok(())
    }

    fn outcomes(&mut self) -> Done {
        self.page(
            "05    Interaction and rule behaviour",
            "From passage to outcome",
            Some("ux"),
        )?;
        self.rows(163.0, 94.0, &[
            ("01    Book", "Write “Study the wax”. Bind the passage to Look harder by identity. Keep a return anchor. Let the author know whether the link opens a definition or runs a procedure."),
            ("02    Engine values", "Define a shared difficulty of 12. List its readers and any local overrides. A change to this value must invalidate stale previews."),
            ("03    Engine", "Read the target in Compare. Check Vision before charging it. Trace the branch, the spend and the knowledge grant separately."),
            ("04    Try It", "Start from a clean fixture. Compare a total of 12 against the edited target. At zero Vision the refusal happens before spending."),
            ("05    Table", "If the sigil is visible, offer Recall for 1 Insight. Keep this a separate decision. The barrel remains sealed."),
            ("06    Review", "Reload the draft. Verify that the Book, the procedure and the trace agree. Run an unrelated latch check to catch accidental changes."),
        ])?;
        self.page(
            "05    Interaction and rule behaviour",
            "What changed?",
            None,
        )?;
        self.words(42.0, 150.0, "A worked example for the rule lab. The fixture uses 10 + 2 and a partial band three points wide. Each row starts from a fresh state.", 516.0, 16.0)?;
        for (j, row) in [
            ["Target", "Vision", "Result", "Features", "Recall"],
            ["12", "1 to 0", "Success", "2", "Available"],
            ["15", "1 to 0", "Partial", "1", "Available"],
            ["16", "1 to 0", "Miss", "0", "Locked"],
            ["12", "0 to 0", "Refused", "0", "Locked"],
        ]
        .into_iter()
        .enumerate()
        {
            let y = 211.0 + j as f32 * 42.0;
            let (fill, on) = match j {
                0 => (self.ink, self.bone),
                _ if j % 2 == 1 => (self.bone, self.ink),
                _ => (self.paper, self.ink),
            };
            self.out.rect(42.0, y, 528.0, 42.0, fill)?;
            for (x, words) in [55.0, 147.0, 244.0, 364.0, 463.0].into_iter().zip(row) {
                self.out.text(x, y + 26.0, words, Medium, 14.0, on, Left)?;
            }
        }
        self.rows(474.0, 87.0, &[
            ("Preserve", "The barrel stays sealed. The independent latch difficulty stays at 9. A changed result alone cannot establish that the change was scoped correctly."),
            ("Explain", "A failed roll spends Vision. A refusal does not. Show the cost and next available action in words. Avoid exposing any unrevealed clue."),
            ("Recover", "A failed write keeps the draft. Retry from the same state. For a broken binding, link to the affected step and let the author select a replacement."),
        ])
    }

    fn atlas(&mut self) -> Done {
        for j in 0..4 {
            let key = (j == 0).then_some("products");
            self.plate(j + 3, "06    Product patterns", key)?;
        }
        let data = self.data;
        for (j, screen) in data["screens"].as_array().into_iter().flatten().enumerate() {
            let section = format!("06    Workbench v1.3    /    Plate {:02}", j + 1);
            self.page(&section, field(screen, "name"), None)?;
            let file = format!("{}.png", field(screen, "id"));
            let wide = print::picture(&self.places.refs.join(&file))?;
            let phone = print::picture(&self.places.refs.join("390x844").join(&file))?;
            self.out.picture(&wide, 42.0, 136.0, 528.0, 330.0)?;
            self.out.picture(&phone, 458.0, 486.0, 111.0, 242.0)?;
            let intent = field(screen, "intent");
            self.out
                .para(42.0, 508.0, intent, 393.0, 20.0, Fell, self.red)?;
            self.words(42.0, 563.0, field(screen, "action"), 392.0, 14.0)?;
            self.label(42.0, 641.0, "Acceptance check")?;
            self.words(42.0, 669.0, field(screen, "proof"), 392.0, 14.0)?;
        }
        Ok(())
    }

    fn release(&mut self) -> Done {
        self.page(
            "07    Implementation and review",
            "One change, one review",
            Some("release"),
        )?;
        self.rows(164.0, 94.0, &[
            ("Authority", "Use the press site for identity, the v1.3 workbench for authoring layout and the acceptance catalogue for behaviour. Check native regressions against current Studio."),
            ("Edit", "Update design/tokens.yaml for semantic pairs. Put extra foundations in foundations.json and editorial patterns in catalogue.txt. Keep source illustrations in the existing asset library."),
            ("Generate", "Run cargo enedi-assets design. Commit system.json, tokens.css and tokens.rs together. Native and web owners opt into the exports in their own implementations."),
            ("Exercise", "Run the fixture tests and the relevant product tests. Try a blank draft, a populated project, an invalid reference, a failed write and a restored session."),
            ("Inspect", "Capture desktop, tablet and phone. Check enlarged text, reduced motion, keyboard traversal and focus restoration. Compare the same fixture before and after."),
            ("Release", "Record the affected pattern, source revision, evidence and any gaps. Version breaking token changes with a migration path. Regenerate both guides together."),
        ])
    }
}

pub fn render(places: &Places, data: &Value) -> Result<Vec<u8>, String> {
    let palette = &data["tokens"]["palette"];
    let mut manual = Manual {
        out: Printer::new(&places.fonts)?,
        places,
        data,
        ink: field(palette, "ink"),
        bone: field(palette, "paper"),
        red: field(palette, "oxblood"),
        paper: field(palette, "bone-2"),
        soft: field(palette, "reading-soft"),
    };
    manual.cover()?;
    manual.contents()?;
    manual.plate(0, "01    Brand and voice", Some("brand"))?;
    manual.plate(1, "01    Brand and voice", None)?;
    manual.identity()?;
    manual.plate(2, "02    Visual identity", None)?;
    manual.palette()?;
    manual.pairs()?;
    manual.type_and_rhythm()?;
    manual.frame()?;
    manual.components()?;
    manual.outcomes()?;
    manual.atlas()?;
    manual.release()?;
    if manual.out.number() != PAGES {
        return Err(format!(
            "The printed guide has {} pages, not {PAGES}",
            manual.out.number()
        ));
    }
    manual
        .out
        .finish("Enedi  /  Brand & Design System", "Enedi Engine")
}
