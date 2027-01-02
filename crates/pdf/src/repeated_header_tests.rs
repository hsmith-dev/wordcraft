//! A table's header rows drawn again at the top of each page it runs onto (#12973): in the tagged
//! PDF's structure once, the copies being pagination artifacts.

use std::sync::Arc;

use hayro_syntax::Pdf;
use hayro_syntax::object::{Array, Dict, Name, Object};
use wordcraft_doc::props::RowProps;
use wordcraft_doc::{Block, Cell, CharProps, Document, Paragraph, Row, Table, para_block};

use crate::{PdfOptions, export};

fn tagged(d: &Document, pages: Option<Vec<usize>>) -> Vec<u8> {
    export(d, &PdfOptions { tagged: true, compress: false, pages, ..Default::default() }).unwrap()
}

/// The structure tree as `Table[TR[TH[P[#]]]]`: `#` is marked content and `@` an annotation.
fn tree(bytes: &[u8]) -> String {
    fn list(parent: &Dict) -> String {
        let kids: Vec<Object> = match parent.get::<Object>(b"K") {
            Some(Object::Array(a)) => a.iter::<Object>().collect(),
            Some(one) => vec![one],
            None => Vec::new(),
        };
        let one = |k: &Object| match k {
            Object::Dict(d) if d.get::<Name>(b"Type").is_some_and(|t| t.as_ref() == b"OBJR") => "@".to_owned(),
            Object::Dict(d) if d.contains_key(b"S") => {
                let (role, inside) = (d.get::<Name>(b"S").unwrap().as_str().to_owned(), list(d));
                if inside.is_empty() { role } else { format!("{role}[{inside}]") }
            }
            _ => "#".to_owned(),
        };
        kids.iter().map(one).collect::<Vec<_>>().join(" ")
    }
    let pdf = Pdf::new(bytes.to_vec()).unwrap();
    let top = pdf.xref().get::<Dict>(pdf.xref().root_id()).unwrap().get::<Dict>(b"StructTreeRoot").unwrap();
    let all = list(&top);
    all.strip_prefix("Document[").and_then(|s| s.strip_suffix(']')).map(str::to_owned).unwrap_or(all)
}

fn page_count(bytes: &[u8]) -> usize {
    Pdf::new(bytes.to_vec()).unwrap().pages().len()
}

/// Every piece of marked content with an MCID has its structure parent, and every link annotation
/// has a `Link` one.
fn assert_all_content_has_a_parent(bytes: &[u8]) {
    let pdf = Pdf::new(bytes.to_vec()).unwrap();
    let root = pdf.xref().get::<Dict>(pdf.xref().root_id()).unwrap().get::<Dict>(b"StructTreeRoot").unwrap();
    let nums: Vec<Object> = root.get::<Dict>(b"ParentTree").unwrap().get::<Array>(b"Nums").unwrap().iter::<Object>().collect();
    let (mut parents, mut annotations) = (0, 0);
    for pair in nums.as_chunks::<2>().0 {
        match &pair[1] {
            Object::Array(of_page) => {
                assert!(of_page.iter::<Object>().all(|p| matches!(p, Object::Dict(_))), "marked content without a structure parent");
                parents += of_page.iter::<Object>().count();
            }
            Object::Dict(of_annotation) => {
                assert_eq!(of_annotation.get::<Name>(b"S").unwrap().as_str(), "Link");
                annotations += 1;
            }
            other => panic!("unexpected parent {other:?}"),
        }
    }
    assert_eq!(String::from_utf8_lossy(bytes).matches("/MCID ").count(), parents, "each MCID has one structure parent");
    let drawn: usize = pdf.pages().iter().map(|p| p.raw().get::<Array>(b"Annots").map_or(0, |a| a.iter::<Dict>().count())).sum();
    assert_eq!(drawn, annotations, "each link annotation has a structure parent");
}

/// Marked-content sections that are pagination artifacts.
fn pagination_artifacts(bytes: &[u8]) -> usize {
    let raw = String::from_utf8_lossy(bytes);
    raw.matches("/Type /Pagination").count() + raw.matches("/Type/Pagination").count()
}

fn header_row(cells: Vec<Cell>) -> Row {
    Row { props: RowProps { header: true, ..Default::default() }, cells, ..Default::default() }
}

/// The issue's table: `rows` rows of two columns, the first a repeating header row.
fn long_table(rows: usize, head: [Cell; 2]) -> Table {
    let mut t = Table::new(rows, 2, 400.0);
    t.rows[0] = header_row(head.to_vec());
    for (i, row) in t.rows.iter_mut().enumerate().skip(1) {
        row.cells = vec![Cell::with_text(&format!("Row {i}")), Cell::with_text("x")];
    }
    t
}

fn body(t: Table) -> Document {
    let mut d = Document::new();
    d.body = vec![Arc::new(Block::Table(t))];
    d
}

fn linked(text: &str, target: &str) -> Cell {
    let mut c = Cell::with_text("");
    c.blocks = vec![para_block(Paragraph::with_text(text, CharProps { link: Some(target.into()), ..Default::default() }))];
    c
}

/// Links in the running header and footer: read between the pages, they split a table that
/// continues over them into a `Table` for each page (#8928).
fn with_links_between_pages(mut d: Document) -> Document {
    let site = |text: &str, target: &str| vec![para_block(Paragraph::with_text(text, CharProps { link: Some(target.into()), ..Default::default() }))];
    let header = d.add_part(wordcraft_doc::PartKind::Header, site("Header site", "https://header.example.com"));
    let footer = d.add_part(wordcraft_doc::PartKind::Footer, site("Footer site", "https://footer.example.com"));
    d.last_section.headers.default = Some(header);
    d.last_section.footers.default = Some(footer);
    d
}

#[test]
fn a_repeated_header_row_is_in_the_structure_once() {
    let bytes = tagged(&body(long_table(70, [Cell::with_text("Item"), Cell::with_text("Count")])), None);
    let pages = page_count(&bytes);
    assert!(pages > 1, "the table runs onto a second page");
    let tree = tree(&bytes);
    assert_eq!(tree.matches("Table").count(), 1, "one table: {tree}");
    assert!(tree.starts_with("Table[TR[TH[P[#]] TH[P[#]]] TR[TD["), "each header cell holds its text once: {tree}");
    assert_eq!(tree.matches("TH").count(), 2, "{tree}");
    assert_eq!(tree.matches("TR").count(), 70, "{tree}");
    // The copies on the later pages: a pagination artifact for each cell's text.
    assert_eq!(pagination_artifacts(&bytes), (pages - 1) * 2);
    let raw = String::from_utf8_lossy(&bytes);
    assert_eq!(raw.matches("/Scope /Column").count() + raw.matches("/Scope/Column").count(), 2, "the header cells keep their scope");
    assert_all_content_has_a_parent(&bytes);
}

/// A link in the header row is one `Link`; the annotation over each page's copy is another of its
/// objects, so every copy can be clicked and none is a second link to a screen reader.
#[test]
fn a_link_in_a_repeated_header_row_is_one_link_with_each_page_s_annotation() {
    let head = [linked("Item", "https://example.com/item"), Cell::with_text("Count")];
    let bytes = tagged(&body(long_table(70, head)), None);
    let pages = page_count(&bytes);
    assert!(pages > 1, "the table runs onto a second page");
    let tree = tree(&bytes);
    assert_eq!(tree.matches("Link").count(), 1, "{tree}");
    let objects = vec!["@"; pages].join(" ");
    assert!(tree.starts_with(&format!("Table[TR[TH[P[Link[{objects} #]]] TH[P[#]]] TR[TD[")), "one annotation a page, in the one link: {tree}");
    assert_eq!(tree.matches("Table").count(), 1, "the copies' annotations don't split the table: {tree}");
    let pdf = Pdf::new(bytes.clone()).unwrap();
    for page in pdf.pages().iter() {
        assert_eq!(page.raw().get::<Array>(b"Annots").map_or(0, |a| a.iter::<Dict>().count()), 1, "each page's copy can be clicked");
    }
    assert_all_content_has_a_parent(&bytes);
}

/// Where the rows on the next page are a `Table` of their own (#8928), its copy of the header row
/// is its only source of column headers and stays content.
#[test]
fn a_table_part_on_the_next_page_keeps_its_header_row() {
    let head = [linked("Item", "https://example.com/item"), Cell::with_text("Count")];
    let bytes = tagged(&with_links_between_pages(body(long_table(70, head))), None);
    assert_eq!(page_count(&bytes), 2);
    let tree = tree(&bytes);
    let parts: Vec<&str> = tree.split("Table[").skip(1).collect();
    assert_eq!(parts.len(), 2, "the links between the pages split the table: {tree}");
    for part in parts {
        assert!(part.starts_with("TR[TH[P[Link[@ #]]] TH[P[#]]] TR[TD["), "each part has its header row: {tree}");
    }
    assert_eq!(pagination_artifacts(&bytes), 0);
    assert_all_content_has_a_parent(&bytes);
}

/// Exporting only the later pages: the first header row drawn is the table's, whichever page it is on.
#[test]
fn the_first_header_row_exported_is_content() {
    let bytes = tagged(&body(long_table(120, [Cell::with_text("Item"), Cell::with_text("Count")])), Some(vec![1, 2]));
    assert_eq!(page_count(&bytes), 2);
    let tree = tree(&bytes);
    assert!(tree.starts_with("Table[TR[TH[P[#]] TH[P[#]]] TR[TD["), "{tree}");
    assert_eq!(tree.matches("TH").count(), 2, "{tree}");
    assert_eq!(pagination_artifacts(&bytes), 2, "the copy on the second page exported");
}

/// Two header rows, the first holding a table with a header row of its own, over a body cell that
/// holds a table long enough to break across the page.
#[test]
fn header_rows_of_nested_tables_and_of_more_than_one_row_are_there_once() {
    let holding = |inner: Table| {
        let mut holder = Cell::with_text("");
        holder.blocks.insert(0, Arc::new(Block::Table(inner)));
        holder
    };
    let small = Table { grid: vec![90.0, 90.0], rows: vec![header_row(vec![Cell::with_text("In"), Cell::with_text("Head")])], ..Default::default() };
    let mut long = long_table(70, [Cell::with_text("Inner"), Cell::with_text("Head")]);
    long.grid = vec![90.0, 90.0];
    let outer = Table {
        grid: vec![200.0, 200.0],
        rows: vec![
            header_row(vec![holding(small), Cell::with_text("One")]),
            header_row(vec![Cell::with_text("Second"), Cell::with_text("Two")]),
            Row { cells: vec![holding(long), Cell::with_text("Beside")], ..Default::default() },
        ],
        ..Default::default()
    };
    let bytes = tagged(&body(outer), None);
    let pages = page_count(&bytes);
    assert!(pages > 1, "the long inner table runs onto a second page");
    let tree = tree(&bytes);
    let header_rows = "TR[TH[Table[TR[TH[P[#]] TH[P[#]]]]] TH[P[#]]] TR[TH[P[#]] TH[P[#]]]";
    assert!(tree.starts_with(&format!("Table[{header_rows} TR[TD[Table[TR[TH[P[#]] TH[P[#]]] TR[TD[")), "{tree}");
    assert_eq!(tree.matches("Table").count(), 3, "the outer table and the two in it: {tree}");
    assert_eq!(tree.matches("TH").count(), 8, "{tree}");
    // The five texts of the outer header rows are drawn again on each later page.
    assert!(pagination_artifacts(&bytes) >= (pages - 1) * 5);
    assert_all_content_has_a_parent(&bytes);
}

/// In two columns the header row is drawn again at the top of the second column of the same
/// page: a copy there too, also of the header row a table part on a later page keeps.
#[test]
fn a_header_row_repeated_in_the_next_column_is_a_copy() {
    let columns = |split: bool| {
        let mut t = long_table(200, [Cell::with_text("Item"), Cell::with_text("Count")]);
        t.grid = vec![100.0, 100.0];
        let mut d = body(t);
        d.last_section.columns = wordcraft_doc::section::Columns { count: 2, space: 36.0, separator: false, widths: Vec::new() };
        tagged(&if split { with_links_between_pages(d) } else { d }, None)
    };
    let whole = columns(false);
    let tree_of_whole = tree(&whole);
    assert!(page_count(&whole) > 1);
    assert_eq!((tree_of_whole.matches("Table").count(), tree_of_whole.matches("TH").count()), (1, 2), "{tree_of_whole}");
    assert_all_content_has_a_parent(&whole);

    let split = columns(true);
    let (pages, tree_of_split) = (page_count(&split), tree(&split));
    assert!(pages > 1);
    let parts: Vec<&str> = tree_of_split.split("Table[").skip(1).collect();
    assert_eq!(parts.len(), pages, "a table for each page: {tree_of_split}");
    for part in parts {
        assert!(part.starts_with("TR[TH[P[#]] TH[P[#]]] TR[TD["), "each part has its header row: {tree_of_split}");
        assert_eq!(part.matches("TH").count(), 2, "and has it once: {tree_of_split}");
    }
    assert!(pagination_artifacts(&split) >= pages - 1, "the second columns' copies");
    assert_all_content_has_a_parent(&split);
}
