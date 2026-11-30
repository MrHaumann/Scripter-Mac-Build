//! Scripter's manuscript vocabulary, stored as ordinary paragraph styles so existing
//! history, pagination, DOCX/JSON saves and PDF export keep working without a second editor.

mod lexicon;
pub use lexicon::{NAMES, dictionary_cue, speakers};
mod preset;
pub use preset::Preset;
pub(crate) mod transfer;
use std::sync::Arc;

use wordcraft_doc::props::{Align, CharProps, LineSpacing, ParaProps};
use wordcraft_doc::styles::Style;
use wordcraft_doc::{Block, Document, Paragraph};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Element {
    Scene,
    Action,
    Character,
    Dialogue,
    Parenthetical,
    SceneNumber,
    Transition,
}

impl Element {
    pub const ALL: [Self; 7] = [Self::Scene, Self::Action, Self::Character, Self::Dialogue, Self::Parenthetical, Self::SceneNumber, Self::Transition];

    pub fn id(self) -> &'static str {
        match self {
            Self::SceneNumber => "ScriptSceneNumber",
            Self::Scene => "ScriptScene",
            Self::Action => "ScriptAction",
            Self::Character => "ScriptCharacter",
            Self::Dialogue => "ScriptDialogue",
            Self::Parenthetical => "ScriptParenthetical",
            Self::Transition => "ScriptTransition",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::SceneNumber => "Scenenummer",
            Self::Scene => "Sceneoverskrift",
            Self::Action => "Handling",
            Self::Character => "Karakter",
            Self::Dialogue => "Dialog",
            Self::Parenthetical => "Parentes",
            Self::Transition => "Overgang",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::SceneNumber => "Skriv fx SCENE 4.",
            Self::Scene => "INT. eller EXT. · sted · tidspunkt",
            Self::Action => "Beskriv det, vi ser og hører.",
            Self::Character => "Hvem taler? Skriv karakterens navn.",
            Self::Dialogue => "Skriv det, karakteren siger.",
            Self::Parenthetical => "En kort anvisning til replikken.",
            Self::Transition => "For eksempel: KLIP TIL:",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.id() == id)
    }

    pub fn next(self) -> Self {
        match self {
            Self::SceneNumber => Self::Scene,
            Self::Character | Self::Parenthetical => Self::Dialogue,
            _ => Self::Action,
        }
    }

    pub fn cycle(self, backwards: bool) -> Self {
        let at = Self::ALL.iter().position(|e| *e == self).unwrap_or(0);
        let step = if backwards { Self::ALL.len() - 1 } else { 1 };
        Self::ALL.get((at + step) % Self::ALL.len()).copied().unwrap_or(Self::Action)
    }
}

/// Add only missing styles: a reopened manuscript retains the writer's custom settings.
pub fn install_styles(doc: &mut Document) {
    if Element::ALL.into_iter().all(|element| doc.styles.get(element.id()).is_some()) {
        return;
    }
    let sheet = Arc::make_mut(&mut doc.styles);
    for element in Element::ALL {
        if sheet.get(element.id()).is_some() {
            continue;
        }
        let (left, right) = match element {
            Element::Character => (155.9, 0.0),
            Element::Dialogue => (70.87, 70.87),
            Element::Parenthetical => (107.72, 99.21),
            _ => (0.0, 0.0),
        };
        sheet.upsert(Style {
            id: element.id().into(),
            name: element.label().into(),
            next: Some(element.next().id().into()),
            para: ParaProps {
                align: Some(if element == Element::Transition { Align::Right } else { Align::Left }),
                indent_left: Some(left),
                indent_right: Some(right),
                indent_first: Some(0.0),
                space_before: Some(0.0),
                space_after: Some(if matches!(element, Element::SceneNumber | Element::Character | Element::Parenthetical) { 0.0 } else { 12.0 }),
                line_spacing: Some(LineSpacing::Exactly(12.0)),
                keep_next: Some(matches!(element, Element::SceneNumber | Element::Scene | Element::Character | Element::Parenthetical)),
                keep_lines: Some(true),
                widow_control: Some(true),
                ..Default::default()
            },
            chr: CharProps {
                font: Some("Courier New".into()),
                size: Some(12.0),
                caps: Some(matches!(element, Element::SceneNumber | Element::Scene | Element::Character | Element::Transition)),
                bold: Some(false),
                italic: Some(false),
                ..Default::default()
            },
            quick: true,
            ..Default::default()
        });
    }
}

fn paragraph(element: Element, text: &str) -> Block {
    Block::Para(Paragraph::with_text(text, CharProps::default()).styled(element.id()))
}

/// Danish A4 manuscript with a binding margin and a separate first-page header.
pub fn blank_document() -> Document {
    let mut doc = Document::new();
    install_styles(&mut doc);
    doc.core.title = "Nyt manuskript".into();
    Arc::make_mut(&mut doc.styles).default_chr.lang = Some("da-DK".into());
    doc.last_section.page_w = 595.28;
    doc.last_section.page_h = 841.89;
    doc.last_section.margin_left = 107.72;
    doc.last_section.margin_right = 70.87;
    doc.last_section.margin_top = 70.87;
    doc.last_section.margin_bottom = 70.87;
    let mut header = Paragraph::new().styled("Header");
    header.props.align = Some(Align::Right);
    let _ = header.insert_object(
        0,
        wordcraft_doc::para::InlineObject::Field {
            instr: "PAGE".into(),
            result: "2".into(),
            locked: false,
            dirty: false,
            code: false,
            form: String::new(),
        },
        &CharProps::default(),
    );
    doc.last_section.headers.default = Some(doc.add_part(wordcraft_doc::PartKind::Header, vec![Arc::new(Block::Para(header))]));
    doc.last_section.title_page = true;
    doc.body = vec![Arc::new(paragraph(Element::Scene, ""))];
    doc
}

/// Original demonstration text; no external templates or artwork.
pub fn sample_document() -> Document {
    use Element::{Action, Character, Dialogue, Parenthetical, Scene, Transition};
    let mut doc = blank_document();
    doc.core.title = "Sidste afgang".into();
    // The sample is Danish, so English proofing must not mark its words as mistakes.
    Arc::make_mut(&mut doc.styles).default_chr.lang = Some("da-DK".into());
    doc.body = [
        (Scene, "EXT. FÆRGELEJE - AFTEN"),
        (Action, "Regnen tegner ringe i havnen. Den sidste færge ligger ved kaj. Motoren summer bag en lukket port."),
        (Action, "ALMA, 32, standser med en kuffert i hver hånd. På den anden side af hegnet venter hendes bror, NOAH."),
        (Character, "NOAH"),
        (Dialogue, "Jeg troede, du havde ombestemt dig."),
        (Character, "ALMA"),
        (Parenthetical, "(ser mod færgen)"),
        (Dialogue, "Det har jeg også. Tre gange på vej herhen."),
        (Action, "Noah tager den tungeste kuffert. Den er lettere, end han havde ventet."),
        (Character, "NOAH"),
        (Dialogue, "Er det alt?"),
        (Character, "ALMA"),
        (Dialogue, "Resten må blive en anden historie."),
        (Transition, "KLIP TIL:"),
        (Scene, "INT. FÆRGE - SALON - AFTEN"),
        (Action, "To papkrus glider hen over et bord, da færgen sætter i gang. Alma griber det ene. Noah griber det andet."),
        (Character, "ALMA"),
        (Dialogue, "Du spurgte ikke, hvorfor jeg ringede."),
        (Character, "NOAH"),
        (Dialogue, "Du ringede. Det var nok."),
        (Action, "Gennem ruden bliver havnens lys til en smal streg. For første gang slipper Alma håndtaget på sin kuffert."),
        (Scene, "EXT. FÆRGE - DÆK - NAT"),
        (Action, "Vinden har lagt sig. Alma åbner sin telefon, sletter en kladde og lægger den tilbage i lommen."),
        (Character, "ALMA"),
        (Dialogue, "Lad os tage den næste, når vi kommer frem."),
        (Action, "Noah nikker. Foran dem tændes et fyr."),
    ]
    .into_iter()
    .map(|(element, text)| Arc::new(paragraph(element, text)))
    .collect();
    doc
}

pub fn cover_len(doc: &Document) -> usize {
    doc.body.iter().take_while(|node| matches!(node.as_ref(),Block::Para(p) if p.props.style.as_deref().is_some_and(|id| matches!(id,"ScriptCovertitle"|"ScriptCoverauthor"|"ScriptCoverversion"|"ScriptCovercontact")))).count()
}

pub fn bold_speakers(doc: &Document) -> bool {
    let id = Element::Character.id();
    doc.styles.get(id).is_some() && doc.styles.resolve_char(Some(id), &CharProps::default()).bold
}
