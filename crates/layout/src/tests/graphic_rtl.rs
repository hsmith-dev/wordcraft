//! Right-to-left text in a chart or diagram (`GraphicItem::Text`, #11919): an Arabic or Hebrew
//! title, legend entry, axis or data label is placed right to left, as a paragraph's line is.

use std::sync::Arc;

use wordcraft_doc::graphic::{Graphic, GraphicItem, GraphicKind, TextAlign};
use wordcraft_doc::para::InlineObject;
use wordcraft_doc::props::Rgb;
use wordcraft_doc::{Document, Pos};

use super::{flat, lay};
use crate::display::{self, Draw};

const BOX: [f32; 4] = [20.0, 60.0, 180.0, 20.0];

/// The glyph draws of a chart whose only text is `label`, turned `angle` degrees.
fn label_draws(label: &str, align: TextAlign, angle: f32) -> Vec<Draw> {
    crate::test_fonts();
    let items = vec![GraphicItem::Text { rect: BOX, text: label.into(), size: 10.0, color: Rgb::BLACK, bold: false, align, font: None, angle }];
    let graphic = Graphic { kind: GraphicKind::Chart, items, ..Default::default() };
    let obj = InlineObject::Graphic { w: 216.0, h: 144.0, alt: String::new(), float: Default::default(), graphic: Arc::new(graphic) };
    let mut d = Document::new();
    d.insert_object(&Pos::body(0, 0), obj, &Default::default()).unwrap();
    flat(display::page_display(&d, &lay(&d).pages[0], &Default::default()))
        .into_iter()
        .flat_map(|x| if let Draw::Rotated { items, .. } = x { items } else { vec![x] })
        .filter(|x| matches!(x, Draw::Glyphs { .. }))
        .collect()
}

/// Where each character of `label` is drawn: (its byte offset, the x of its first glyph), in the
/// label's order. Also checks that the draws carry the label whole and in order, for the PDF's
/// text.
fn char_xs(label: &str, draws: &[Draw]) -> Vec<(usize, f32)> {
    let mut out: Vec<(usize, f32)> = Vec::new();
    let mut at = 0;
    for d in draws {
        let Draw::Glyphs { glyphs, text, ranges, .. } = d else { continue };
        assert_eq!(glyphs.len(), ranges.len(), "a range per glyph");
        for (g, r) in glyphs.iter().zip(ranges) {
            if out.last().is_none_or(|(off, _)| *off != at + r.start) {
                out.push((at + r.start, g.1));
            }
        }
        at += text.len();
    }
    assert_eq!(draws.iter().map(|d| if let Draw::Glyphs { text, .. } = d { text.as_str() } else { "" }).collect::<String>(), label);
    assert!(out.windows(2).all(|w| w[0].0 < w[1].0), "glyphs stay in the text's order: {out:?}");
    out
}

fn x_of(xs: &[(usize, f32)], label: &str, c: char) -> f32 {
    let off = label.find(c).unwrap();
    xs.iter().find(|(o, _)| *o == off).unwrap_or_else(|| panic!("{c} of {label} has no glyph: {xs:?}")).1
}

#[test]
fn right_to_left_graphic_text_is_placed_right_to_left() {
    // Arabic and Hebrew, level and as a vertical axis title; aligned each way, as titles
    // (centred), legend entries (left) and value labels (right) are.
    for label in ["شمال", "المخطط الدائري", "צפון"] {
        for align in [TextAlign::Left, TextAlign::Center, TextAlign::Right] {
            for angle in [0.0, -90.0] {
                let xs = char_xs(label, &label_draws(label, align, angle));
                assert_eq!(xs.len(), label.chars().count(), "{label}: a glyph per letter: {xs:?}");
                assert!(xs.windows(2).all(|w| w[0].1 > w[1].1), "{label} {align:?} {angle}: each letter is left of the one before: {xs:?}");
            }
        }
    }
    // The same path still places left-to-right text left to right.
    let xs = char_xs("North", &label_draws("North", TextAlign::Center, 0.0));
    assert!(xs.windows(2).all(|w| w[0].1 < w[1].1), "{xs:?}");
}

#[test]
fn right_to_left_graphic_text_keeps_its_width_and_alignment() {
    // Reordering moves the letters inside the label; the label stands where it did. "اب" and
    // "با" are the same two letters, so one is as wide as the other whatever face draws them.
    let span = |label: &str, align| {
        let draws = label_draws(label, align, 0.0);
        let xs: Vec<f32> =
            draws.iter().flat_map(|d| if let Draw::Glyphs { glyphs, .. } = d { glyphs.iter().map(|g| g.1).collect() } else { Vec::new() }).collect();
        (xs.iter().copied().fold(f32::INFINITY, f32::min), xs.iter().copied().fold(f32::NEG_INFINITY, f32::max))
    };
    let (left_aligned, centred, right_aligned) = (span("שלום", TextAlign::Left), span("שלום", TextAlign::Center), span("שלום", TextAlign::Right));
    assert!(left_aligned.0 < centred.0 && centred.0 < right_aligned.0, "{left_aligned:?} {centred:?} {right_aligned:?}");
    let latin = span("North", TextAlign::Left);
    assert!((left_aligned.0 - latin.0).abs() < 0.5, "a left-aligned label starts at the box's left edge: {left_aligned:?} {latin:?}");
}

#[test]
fn mixed_graphic_text_takes_its_direction_from_its_first_letter() {
    // Latin first: the label reads left to right, with the Arabic word right to left inside it.
    let label = "Q1 شرق";
    let xs = char_xs(label, &label_draws(label, TextAlign::Center, 0.0));
    let x = |c| x_of(&xs, label, c);
    assert!(x('Q') < x('1') && x('1') < x('ق') && x('ق') < x('ر') && x('ر') < x('ش'), "{xs:?}");
    // Arabic first: the label reads right to left, and the Latin inside it left to right.
    let label = "شرق Q1";
    let xs = char_xs(label, &label_draws(label, TextAlign::Center, 0.0));
    let x = |c| x_of(&xs, label, c);
    assert!(x('Q') < x('1') && x('1') < x('ق') && x('ق') < x('ر') && x('ر') < x('ش'), "{xs:?}");
    // A percentage after an Arabic label (a pie's data label) stays readable: 3 before 8.
    let label = "شمال 38%";
    let xs = char_xs(label, &label_draws(label, TextAlign::Center, 0.0));
    let x = |c| x_of(&xs, label, c);
    assert!(x('3') < x('8') && x('8') < x('ل') && x('ل') < x('ش'), "{xs:?}");
}

/// Brackets around a right-to-left word still enclose it: each is drawn at the other's end, turned
/// round (UAX #9 rule L4), though the label's own face draws them and another the word.
#[test]
fn brackets_around_right_to_left_graphic_text_are_mirrored() {
    // The first glyph (its id and x) of the character `c` of `label`.
    let glyph = |label: &str, c: char| {
        let draws = label_draws(label, TextAlign::Center, 0.0);
        let mut at = 0;
        for d in &draws {
            let Draw::Glyphs { text, glyphs, ranges, .. } = d else { continue };
            if let Some(k) = ranges.iter().position(|r| at + r.start == label.find(c).unwrap()) {
                return (glyphs[k].0, glyphs[k].1);
            }
            at += text.len();
        }
        panic!("{c} of {label} has no glyph: {draws:?}")
    };
    let ((open, open_x), (close, close_x)) = (glyph("(שלום)", '('), glyph("(שלום)", ')'));
    let ((latin_open, _), (latin_close, _)) = (glyph("(North)", '('), glyph("(North)", ')'));
    assert!(open_x > close_x, "the bracket typed first is at the right: {open_x} {close_x}");
    // A font mirrors with glyphs made for it or with the other bracket's: either way not the
    // glyph the same bracket takes in left-to-right text.
    assert!(open != latin_open && close != latin_close, "mirrored: {open} {close}, left to right {latin_open} {latin_close}");
}

/// The letters of an Arabic word join in a chart as they do in a paragraph: the glyphs drawn are
/// the ones the shaper gives the word shaped right to left, not the isolated letters.
#[test]
fn arabic_graphic_text_is_drawn_with_joined_letters() {
    let label = "ببب";
    let draws = label_draws(label, TextAlign::Center, 0.0);
    let [Draw::Glyphs { face, glyphs, .. }] = draws.as_slice() else { panic!("one run: {draws:?}") };
    if !face.covers('ب') {
        eprintln!("skipped: no font with Arabic letters installed");
        return;
    }
    let drawn: Vec<u32> = glyphs.iter().map(|g| g.0).collect();
    let isolated: Vec<u32> = wordcraft_fonts::shape_run(face.get(), "ب", &[], |c| c, true).iter().map(|g| g.gid).collect();
    assert!(!drawn.contains(&0), "{drawn:?}");
    assert_ne!(drawn, isolated.repeat(3), "initial, medial and final forms, not three isolated letters");
}
