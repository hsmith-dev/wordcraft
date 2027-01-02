//! #12903: Enter at the end of a heading starts body text in the language being written. The
//! paragraph that follows takes the heading's next style and none of its character formatting,
//! but a proofing language is not the heading's look.

use super::run;
use crate::Session;
use serde_json::json;
use wordcraft_doc::{Document, Pos};

/// The proofing language text typed at the caret gets, as the status bar shows it.
fn typing_language(s: &mut Session) -> serde_json::Value {
    run(s, "format.state", json!({}))["lang"].clone()
}

/// A document marked Spanish as a whole, with a heading typed in it and the caret at its end.
fn spanish_heading() -> Session {
    let mut s = Session::new(Document::new());
    run(&mut s, "select.all", json!({}));
    run(&mut s, "review.language", json!({"lang": "es-ES"}));
    run(&mut s, "styles.apply", json!({"style": "Heading 1"}));
    run(&mut s, "text.insert", json!({"text": "Capítulo primero"}));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "caret.docEnd", json!({}));
    s
}

#[test]
fn enter_after_a_heading_keeps_the_proofing_language() {
    let mut s = spanish_heading();
    let document_default = crate::cmd::doc_lang(&s.doc);
    let heading = typing_language(&mut s);
    run(&mut s, "text.newParagraph", json!({}));
    assert_ne!(Some(heading.as_str().unwrap()), document_default.as_deref(), "the heading is not in the document's default language");
    assert_eq!(typing_language(&mut s), heading, "the empty paragraph after the heading");
    run(&mut s, "text.insert", json!({"text": "Había una vez"}));
    let body = s.doc.para_at(&Pos::body(1, 0)).unwrap();
    assert_eq!(body.props_of_char(0).lang, s.doc.para_at(&Pos::body(0, 0)).unwrap().props_of_char(0).lang);
    // Only the language carries: the new paragraph is body text, not bold like the heading.
    assert_ne!(body.props.style, s.doc.para_at(&Pos::body(0, 0)).unwrap().props.style);
    assert_eq!(body.props_of_char(0).bold, None);

    // Saved and opened again, Enter after the heading still goes on in its language.
    let bytes = crate::io::save_bytes("capitulo.docx", &s.doc).unwrap();
    let mut back = Session::new(crate::io::open_bytes("capitulo.docx", &bytes).unwrap());
    let end = back.doc.para_at(&Pos::body(0, 0)).unwrap().len();
    run(&mut back, "caret.set", json!({"pos": {"story": "body", "path": [0], "off": end}}));
    run(&mut back, "text.newParagraph", json!({}));
    assert_eq!(typing_language(&mut back), heading, "after the heading of the reopened document");
}
