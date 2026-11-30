use super::*;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use winfiles_geom::{Margins, mm_to_pt};

/// Una pagina di prova: MediaBox, TrimBox, Rotate e contenuto.
struct TestPage {
    media: [f64; 4],
    trim: Option<[f64; 4]>,
    rotate: i64,
    content: &'static str,
    resources: &'static str,
}

/// Quadrato rosso nell'angolo in alto a sinistra di una pagina 200 × 100 (non ruotata).
const RED_TOP_LEFT: &str = "1 0 0 rg 0 80 20 20 re f";

fn page(media: [f64; 4], rotate: i64, content: &'static str) -> TestPage {
    TestPage {
        media,
        trim: None,
        rotate,
        content,
        resources: "<< >>",
    }
}

/// PDF con offset xref corretti.
fn pdf(pages: &[TestPage]) -> Vec<u8> {
    pdf_extra(pages, &[])
}

/// Come [`pdf`], con altri oggetti dopo le pagine (numerati da 3 + 2 × pagine).
fn pdf_extra(pages: &[TestPage], extra: &[&str]) -> Vec<u8> {
    let n = pages.len();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {n} >>",
            (0..n)
                .map(|i| format!("{} 0 R", 3 + 2 * i))
                .collect::<Vec<_>>()
                .join(" ")
        ),
    ];
    let r = |v: [f64; 4]| format!("[{} {} {} {}]", v[0], v[1], v[2], v[3]);
    for (i, p) in pages.iter().enumerate() {
        let trim = p.trim.map(|t| format!(" /TrimBox {}", r(t))).unwrap_or_default();
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox {}{trim} /Rotate {} /Contents {} 0 R /Resources {} >>",
            r(p.media),
            p.rotate,
            4 + 2 * i,
            p.resources
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{}\nendstream",
            p.content.len() + 1,
            p.content
        ));
    }
    objects.extend(extra.iter().map(|o| o.to_string()));
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    for off in offsets {
        out.extend(format!("{off:010} 00000 n \n").bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .bytes(),
    );
    out
}

fn editor(pages: &[TestPage]) -> Editor {
    Editor::new(
        PdfFile::from_bytes(pdf(pages)).unwrap(),
        PathBuf::from("prova.pdf"),
    )
}

/// Il PDF salvato, riletto da hayro come lo leggerà l'anteprima.
fn reread(e: &Editor) -> Pdf {
    Pdf::new(e.to_bytes().unwrap()).unwrap()
}

/// La pagina disegnata a 1 pixel per punto: RGBA, larghezza, altezza.
fn render(pdf: &Pdf, page: usize) -> (Vec<u8>, u32, u32) {
    let page = &pdf.pages()[page];
    let pix = hayro::render(
        page,
        &RenderCache::new(),
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: 1.0,
            y_scale: 1.0,
            bg_color: hayro::vello_cpu::color::palette::css::WHITE,
        },
    );
    (
        pix.data_as_u8_slice().to_vec(),
        u32::from(pix.width()),
        u32::from(pix.height()),
    )
}

/// Colore del pixel (x, y) contati dall'alto a sinistra.
fn pixel(img: &(Vec<u8>, u32, u32), x: u32, y: u32) -> [u8; 3] {
    let i = ((y * img.1 + x) * 4) as usize;
    [img.0[i], img.0[i + 1], img.0[i + 2]]
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.05
}

#[test]
fn misure_con_rotazione_e_formato_finito() {
    let mut p = page([0.0, 0.0, 200.0, 100.0], 90, RED_TOP_LEFT);
    p.trim = Some([10.0, 10.0, 190.0, 90.0]);
    let e = editor(&[p]);
    let info = e.pages()[0];
    assert_eq!(info.rotation, 90);
    assert!(near(info.size.w, pt_to_mm(100.0)) && near(info.size.h, pt_to_mm(200.0)));
    let trim = info.trim.unwrap();
    assert!(near(trim.w, pt_to_mm(80.0)) && near(trim.h, pt_to_mm(180.0)));
}

#[test]
fn ruota_elimina_sposta_e_annulla() {
    let mut e = editor(&[
        page([0.0, 0.0, 100.0, 100.0], 0, ""),
        page([0.0, 0.0, 200.0, 100.0], 0, ""),
        page([0.0, 0.0, 300.0, 100.0], 0, ""),
    ]);
    e.rotate(&[0], 1).unwrap();
    assert_eq!(e.pages()[0].rotation, 90);
    e.delete(&[1]).unwrap();
    assert_eq!(e.page_count(), 2);
    e.move_pages(&[1], 0).unwrap();
    let widths: Vec<f64> = e.pages().iter().map(|p| p.size.w).collect();
    assert!(near(widths[0], pt_to_mm(300.0)) && near(widths[1], pt_to_mm(100.0)));
    assert_eq!(e.undo_label(), Some("Sposta pagine"));
    assert!(e.undo());
    assert!(e.undo());
    assert_eq!(e.page_count(), 3);
    assert!(e.redo());
    assert_eq!(e.page_count(), 2);
    // Dopo una modifica nuova non si rifà più nulla.
    e.rotate(&[0], -1).unwrap();
    assert!(!e.redo());
    // Le impronte seguono le pagine: spostare non cambia quella di una pagina.
    let keys = e.page_keys();
    e.move_pages(&[1], 0).unwrap();
    let moved = e.page_keys();
    assert_eq!((moved[0], moved[1]), (keys[1], keys[0]));
    e.rotate(&[0], 1).unwrap();
    assert_ne!(e.page_keys()[0], moved[0]);
    // Il file salvato ha le stesse pagine.
    let pdf = reread(&e);
    assert_eq!(pdf.pages().len(), 2);
}

#[test]
fn non_si_eliminano_tutte_le_pagine() {
    let mut e = editor(&[page([0.0, 0.0, 100.0, 100.0], 0, "")]);
    assert!(matches!(e.delete(&[0]), Err(EditError::LastPage)));
    assert!(!e.is_modified());
    assert_eq!(e.undo_label(), None);
}

#[test]
fn rifila_al_formato_finito() {
    let mut with_trim = page([0.0, 0.0, 200.0, 100.0], 0, "");
    with_trim.trim = Some([10.0, 10.0, 190.0, 90.0]);
    let mut e = editor(&[with_trim, page([0.0, 0.0, 100.0, 100.0], 0, "")]);
    assert_eq!(e.trim(&[0, 1]).unwrap(), 1);
    let info = e.pages();
    assert!(near(info[0].size.w, pt_to_mm(180.0)) && near(info[0].size.h, pt_to_mm(80.0)));
    assert_eq!(info[0].trim, None);
    // Niente da rifilare: nessuna modifica e niente da annullare in più.
    assert_eq!(e.trim(&[0, 1]).unwrap(), 0);
    assert!(e.undo());
    assert_eq!(e.undo_label(), None);
}

#[test]
fn margini_colorati_attorno_al_contenuto() {
    let mut e = editor(&[page([0.0, 0.0, 200.0, 100.0], 0, RED_TOP_LEFT)]);
    let m = Margins {
        top: pt_to_mm(10.0),
        right: pt_to_mm(20.0),
        bottom: pt_to_mm(30.0),
        left: pt_to_mm(40.0),
    };
    e.add_margins(&[0], m, [0, 0, 255]).unwrap();
    let info = e.pages()[0];
    assert!(near(info.size.w, pt_to_mm(260.0)) && near(info.size.h, pt_to_mm(140.0)));
    let img = render(&reread(&e), 0);
    assert_eq!((img.1, img.2), (260, 140));
    // Margine blu a sinistra e in alto, il quadrato rosso spostato di 40 a destra e 10 in giù.
    assert_eq!(pixel(&img, 5, 70), [0, 0, 255]);
    assert_eq!(pixel(&img, 100, 5), [0, 0, 255]);
    assert_eq!(pixel(&img, 50, 20), [255, 0, 0]);
    // Il bianco della pagina resta bianco.
    assert_eq!(pixel(&img, 150, 70), [255, 255, 255]);
}

#[test]
fn margini_su_una_pagina_ruotata() {
    // Pagina 200 × 100 girata di 90°: si vede 100 × 200, col quadrato rosso in alto a destra.
    let mut e = editor(&[page([0.0, 0.0, 200.0, 100.0], 90, RED_TOP_LEFT)]);
    let before = render(&reread(&e), 0);
    assert_eq!((before.1, before.2), (100, 200));
    assert_eq!(pixel(&before, 90, 10), [255, 0, 0]);
    e.add_margins(&[0], Margins::uniform(pt_to_mm(10.0)), [0, 255, 0])
        .unwrap();
    assert_eq!(e.pages()[0].rotation, 0);
    let after = render(&reread(&e), 0);
    assert_eq!((after.1, after.2), (120, 220));
    assert_eq!(pixel(&after, 100, 20), [255, 0, 0]);
    assert_eq!(pixel(&after, 3, 100), [0, 255, 0]);
}

#[test]
fn margini_negativi_tolgono_dai_bordi() {
    let mut e = editor(&[page([0.0, 0.0, 200.0, 100.0], 0, RED_TOP_LEFT)]);
    let m = Margins {
        top: pt_to_mm(-10.0),
        right: pt_to_mm(-50.0),
        bottom: pt_to_mm(-20.0),
        left: pt_to_mm(-5.0),
    };
    e.add_margins(&[0], m, [0, 0, 255]).unwrap();
    let info = e.pages()[0];
    assert!(near(info.size.w, pt_to_mm(145.0)) && near(info.size.h, pt_to_mm(70.0)));
    let img = render(&reread(&e), 0);
    assert_eq!((img.1, img.2), (145, 70));
    // Il quadrato rosso (0..20 × 0..20 dall'alto) ora parte da 0 e arriva a 15 × 10.
    assert_eq!(pixel(&img, 2, 2), [255, 0, 0]);
    assert_eq!(pixel(&img, 14, 9), [255, 0, 0]);
    assert_eq!(pixel(&img, 20, 2), [255, 255, 255]);
    // Niente fasce blu: i margini negativi tolgono, non aggiungono.
    assert_eq!(pixel(&img, 140, 65), [255, 255, 255]);
}

#[test]
fn margini_negativi_non_tolgono_tutta_la_pagina() {
    let mut e = editor(&[page([0.0, 0.0, 200.0, 100.0], 0, RED_TOP_LEFT)]);
    let m = Margins::uniform(pt_to_mm(-60.0));
    assert!(e.add_margins(&[0], m, [255, 255, 255]).is_err());
    assert_eq!(e.undo_label(), None);
}

#[test]
fn la_taglierina_tiene_solo_il_riquadro() {
    let mut e = editor(&[
        page([0.0, 0.0, 200.0, 100.0], 0, RED_TOP_LEFT),
        page([0.0, 0.0, 100.0, 50.0], 0, RED_TOP_LEFT),
    ]);
    // Il quadrato rosso in alto a sinistra, 20 × 20 punti, con un po' d'aria a destra e sotto.
    let cut = winfiles_geom::Rect::new(0.0, 0.0, pt_to_mm(30.0), pt_to_mm(30.0));
    assert_eq!(e.crop(&[0], cut).unwrap(), 1);
    let info = e.pages()[0];
    assert!(near(info.size.w, pt_to_mm(30.0)) && near(info.size.h, pt_to_mm(30.0)));
    let img = render(&reread(&e), 0);
    assert_eq!(pixel(&img, 10, 10), [255, 0, 0]);
    assert_eq!(pixel(&img, 25, 25), [255, 255, 255]);
    // La seconda pagina non era tra quelle scelte.
    assert!(near(e.pages()[1].size.w, pt_to_mm(100.0)));
    assert_eq!(e.undo_label(), Some("Taglia"));
}

#[test]
fn la_taglierina_si_ferma_al_bordo_della_pagina() {
    let mut e = editor(&[
        page([0.0, 0.0, 200.0, 100.0], 0, RED_TOP_LEFT),
        page([0.0, 0.0, 100.0, 50.0], 0, RED_TOP_LEFT),
    ]);
    // Più largo della seconda pagina: su quella si taglia solo quello che c'è.
    let cut = winfiles_geom::Rect::new(pt_to_mm(10.0), pt_to_mm(10.0), pt_to_mm(150.0), pt_to_mm(80.0));
    assert_eq!(e.crop(&[0, 1], cut).unwrap(), 2);
    let pages = e.pages();
    assert!(near(pages[0].size.w, pt_to_mm(150.0)) && near(pages[0].size.h, pt_to_mm(80.0)));
    assert!(near(pages[1].size.w, pt_to_mm(90.0)) && near(pages[1].size.h, pt_to_mm(40.0)));
    // Un riquadro fuori dalla pagina non la tocca.
    let outside = winfiles_geom::Rect::new(pt_to_mm(500.0), 0.0, 10.0, 10.0);
    assert_eq!(e.crop(&[1], outside).unwrap(), 0);
}

#[test]
fn adatta_ad_a4_in_orizzontale() {
    let mut p = page([0.0, 0.0, 200.0, 100.0], 0, RED_TOP_LEFT);
    p.trim = Some([10.0, 10.0, 190.0, 90.0]);
    let mut e = editor(&[p]);
    e.fit_paper(&[0], Paper::A4).unwrap();
    let info = e.pages()[0];
    assert!(near(info.size.w, 297.0) && near(info.size.h, 210.0), "{info:?}");
    // Scala 297/200 in larghezza (in altezza ci starebbe di più): il formato finito segue.
    let s = mm_to_pt(297.0) / 200.0;
    let trim = info.trim.unwrap();
    assert!(near(trim.w, pt_to_mm(180.0 * s)) && near(trim.h, pt_to_mm(80.0 * s)));
}

#[test]
fn ridimensiona_in_proporzione_e_al_centro() {
    let mut e = editor(&[page([0.0, 0.0, 200.0, 100.0], 0, RED_TOP_LEFT)]);
    e.resize(&[0], Size::new(pt_to_mm(400.0), pt_to_mm(400.0)))
        .unwrap();
    let img = render(&reread(&e), 0);
    assert_eq!((img.1, img.2), (400, 400));
    // Scala 2, centrato in verticale: il contenuto va da y = 100 a y = 300 (dall'alto).
    assert_eq!(pixel(&img, 20, 120), [255, 0, 0]);
    assert_eq!(pixel(&img, 20, 90), [255, 255, 255]);
    assert!(e.resize(&[0], Size::new(0.0, 10.0)).is_err());
}

#[test]
fn estrai_e_dividi() {
    let e = editor(&[
        page([0.0, 0.0, 100.0, 100.0], 0, ""),
        page([0.0, 0.0, 200.0, 100.0], 0, ""),
        page([0.0, 0.0, 300.0, 100.0], 0, ""),
    ]);
    let part = e.extract(&[2, 0]).unwrap();
    let bytes = part.to_bytes().unwrap();
    let pdf = Pdf::new(bytes).unwrap();
    assert_eq!(pdf.pages().len(), 2);
    assert!(near(f64::from(pdf.pages()[0].render_dimensions().0), 300.0));
    assert_eq!(split_ranges(3, &[1]), vec![0..1, 1..3]);
}

#[test]
fn unisci_due_pdf() {
    let a = PdfFile::from_bytes(pdf(&[page([0.0, 0.0, 100.0, 100.0], 0, "")])).unwrap();
    let b = PdfFile::from_bytes(pdf(&[
        page([0.0, 0.0, 200.0, 100.0], 0, ""),
        page([0.0, 0.0, 300.0, 100.0], 0, ""),
    ]))
    .unwrap();
    let all = combine(&[("a", &a), ("b", &b)]).unwrap();
    let mut e = Editor::new(all, PathBuf::from("unito.pdf"));
    assert_eq!(e.page_count(), 3);
    e.insert_from(&a, &[0], 1).unwrap();
    assert_eq!(e.page_count(), 4);
}

#[test]
fn salva_senza_rovinare_il_file_se_fallisce() {
    let dir = std::env::temp_dir().join(format!("winfiles-pdf-edit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("prova.pdf");
    std::fs::write(&path, pdf(&[page([0.0, 0.0, 100.0, 100.0], 0, "")])).unwrap();
    let mut e = Editor::open(&path).unwrap();
    e.rotate(&[0], 2).unwrap();
    assert!(e.is_modified());
    e.save(&path).unwrap();
    assert!(!e.is_modified());
    let again = Editor::open(&path).unwrap();
    assert_eq!(again.pages()[0].rotation, 180);
    // Una cartella al posto del file: errore, nessun file temporaneo rimasto.
    assert!(e.save(&dir).is_err());
    let leftovers = std::fs::read_dir(&dir).unwrap().count();
    assert_eq!(leftovers, 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn file_non_pdf() {
    assert!(PdfFile::from_bytes(b"ciao".to_vec()).is_err());
}

/// Due tinte piatte: un Pantone (nome con spazi) e un oro, più un DeviceN con il Pantone.
const SPOT_RESOURCES: &str = "<< /ColorSpace << \
    /P [/Separation /PANTONE#20185#20C /DeviceCMYK << /FunctionType 2 /Domain [0 1] /C0 [0 0 0 0] /C1 [0 0.9 0.8 0] /N 1 >>] \
    /O [/Separation /Oro /DeviceCMYK << /FunctionType 2 /Domain [0 1] /C0 [0 0 0 0] /C1 [0 0.2 0.8 0.2] /N 1 >>] \
    /R [/Separation /All /DeviceCMYK << /FunctionType 2 /Domain [0 1] /C0 [0 0 0 0] /C1 [1 1 1 1] /N 1 >>] \
    >> /ExtGState << /Sovra << /OP true /op true >> >> >>";

/// Un quadrato Pantone, uno blu, una linea oro, una croce di registrazione.
const SPOT_CONTENT: &str = "/P cs 1 sc 0 0 50 50 re f 0 0 1 rg 50 50 20 20 re f \
    /O CS 1 SC 0 0 m 100 100 l S /R CS 1 SC 90 0 m 100 0 l S";

fn spot_page() -> TestPage {
    let mut p = page([0.0, 0.0, 200.0, 100.0], 0, SPOT_CONTENT);
    p.resources = SPOT_RESOURCES;
    p
}

#[test]
fn elenca_le_tinte_piatte_senza_registrazione() {
    let e = editor(&[
        spot_page(),
        page([0.0, 0.0, 200.0, 100.0], 0, RED_TOP_LEFT),
        spot_page(),
    ]);
    let spots = e.spots().unwrap();
    let names: Vec<_> = spots.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Oro", "PANTONE 185 C"]);
    assert!(spots.iter().all(|s| s.pages == [0, 2]));
    assert!(spots.iter().all(|s| s.overprint == Overprint::None));
    // Il Pantone 185 è rosso: 0 90 80 0 in CMYK.
    assert_eq!(spots[1].swatch, Some([255, 25, 51]));
}

#[test]
fn rinomina_una_tinta() {
    let mut e = editor(&[spot_page()]);
    e.rename_spot(b"Oro", "PANTONE 871 C").unwrap();
    let names: Vec<_> = e.spots().unwrap().into_iter().map(|s| s.name).collect();
    assert_eq!(names, ["PANTONE 185 C", "PANTONE 871 C"]);
    // Rinominata come l'altra, le due diventano una lastra sola.
    e.rename_spot(b"PANTONE 871 C", "PANTONE 185 C").unwrap();
    assert_eq!(e.spots().unwrap().len(), 1);
    // Il PDF salvato si rilegge e si disegna.
    let img = render(&reread(&e), 0);
    assert_eq!((img.1, img.2), (200, 100));
    assert!(e.rename_spot(b"Nessuna", "X").is_err());
}

#[test]
fn sovrastampa_solo_sulla_tinta_scelta() {
    let mut e = editor(&[spot_page()]);
    assert_eq!(e.set_spot_overprint(b"PANTONE 185 C", true).unwrap(), 1);
    let spots = e.spots().unwrap();
    let get = |n: &str| spots.iter().find(|s| s.name == n).unwrap().overprint;
    assert_eq!(get("PANTONE 185 C"), Overprint::All);
    assert_eq!(get("Oro"), Overprint::None);
    // Già in sovrastampa: niente da fare, niente da annullare.
    assert_eq!(e.set_spot_overprint(b"PANTONE 185 C", true).unwrap(), 0);
    assert_eq!(e.undo_label(), Some("Sovrastampa"));
    // Il quadrato blu dopo il Pantone non è in sovrastampa: il disegno resta quello di prima.
    let before = render(&Pdf::new(pdf(&[spot_page()])).unwrap(), 0);
    let img = render(&reread(&e), 0);
    assert_eq!(pixel(&img, 60, 40), pixel(&before, 60, 40));
    // E si toglie.
    e.set_spot_overprint(b"PANTONE 185 C", false).unwrap();
    let spots = e.spots().unwrap();
    assert!(spots.iter().all(|s| s.overprint == Overprint::None));
}

#[test]
fn la_sovrastampa_del_documento_si_legge() {
    let mut p = page(
        [0.0, 0.0, 200.0, 100.0],
        0,
        "/Sovra gs /P cs 1 sc 0 0 50 50 re f /O CS 1 SC 0 0 m 100 100 l S",
    );
    p.resources = SPOT_RESOURCES;
    let e = editor(&[p]);
    assert!(e.spots().unwrap().iter().all(|s| s.overprint == Overprint::All));
}

#[test]
fn la_sovrastampa_entra_nei_moduli() {
    // La pagina disegna un modulo (oggetto 5) che dipinge col Pantone.
    let mut p = page([0.0, 0.0, 200.0, 100.0], 0, "/F Do");
    p.resources = "<< /XObject << /F 5 0 R >> >>";
    let form_content = "/P cs 1 sc 0 0 50 50 re f";
    let form = format!(
        "<< /Type /XObject /Subtype /Form /BBox [0 0 200 100] /Resources {SPOT_RESOURCES} /Length {} >>\nstream\n{form_content}\nendstream",
        form_content.len() + 1
    );
    let mut e = Editor::new(
        PdfFile::from_bytes(pdf_extra(&[p], &[&form])).unwrap(),
        PathBuf::from("prova.pdf"),
    );
    let spots = e.spots().unwrap();
    // L'oro è definito nelle risorse ma il modulo non lo usa.
    assert_eq!(spots[0].name, "Oro");
    assert_eq!(spots[0].overprint, Overprint::Unused);
    assert!(spots[0].pages.is_empty());
    assert_eq!(spots[1].pages, [0]);
    assert_eq!(e.set_spot_overprint(b"PANTONE 185 C", true).unwrap(), 1);
    assert_eq!(e.spots().unwrap()[1].overprint, Overprint::All);
    let img = render(&reread(&e), 0);
    assert_eq!((img.1, img.2), (200, 100));
}

#[test]
fn le_sfumature_a_pattern_contano_come_la_loro_tinta() {
    // Una sfumatura di Illustrator: riempimento con un pattern di sfumatura sull'Argento.
    let mut p = page(
        [0.0, 0.0, 200.0, 100.0],
        0,
        "/Pattern cs /S0 scn 0 0 200 100 re f 0 0 1 rg 10 10 20 20 re f",
    );
    p.resources = "<< /Pattern << /S0 << /PatternType 2 /Shading << /ShadingType 2 \
        /ColorSpace [/Separation /Argento /DeviceCMYK << /FunctionType 2 /Domain [0 1] \
        /C0 [0 0 0 0] /C1 [0 0 0 0.4] /N 1 >>] /Coords [0 0 200 0] \
        /Function << /FunctionType 2 /Domain [0 1] /C0 [0] /C1 [1] /N 1 >> >> >> >> >>";
    let mut e = editor(&[p]);
    let spots = e.spots().unwrap();
    assert_eq!(spots.len(), 1);
    assert_eq!(spots[0].name, "Argento");
    assert_eq!(spots[0].pages, vec![0]);
    assert_eq!(spots[0].overprint, Overprint::None);
    assert_eq!(e.set_spot_overprint(b"Argento", true).unwrap(), 1);
    assert_eq!(e.spots().unwrap()[0].overprint, Overprint::All);
}

#[test]
fn rinomina_anche_le_parti_indirette_delle_devicen() {
    // Come le scrive Illustrator: l'elenco dei nomi, gli attributi e i Colorants in oggetti a sé.
    let mut p = page([0.0, 0.0, 200.0, 100.0], 0, "/DN cs 1 sc 0 0 50 50 re f");
    p.resources = "<< /ColorSpace << /DN [/DeviceN 5 0 R /DeviceCMYK \
        << /FunctionType 2 /Domain [0 1] /C0 [0 0 0 0] /C1 [0 0.2 0.8 0.25] /N 1 >> 6 0 R] >> >>";
    let sep = "[/Separation /Oro /DeviceCMYK << /FunctionType 2 /Domain [0 1] /C0 [0 0 0 0] \
        /C1 [0 0.2 0.8 0.25] /N 1 >>]";
    let colorants = format!("<< /Oro {sep} >>");
    let mut e = Editor::new(
        PdfFile::from_bytes(pdf_extra(
            &[p],
            &[
                "[/Oro]",
                "<< /Subtype /DeviceN /Colorants 7 0 R /MixingHints << /PrintingOrder [/Oro] \
                 /Solidities << /Oro 0.5 >> >> >>",
                &colorants,
            ],
        ))
        .unwrap(),
        PathBuf::from("prova.pdf"),
    );
    e.rename_spot(b"Oro", "Oro lucido").unwrap();
    // Nel file salvato e riletto il vecchio nome non c'è più da nessuna parte.
    let again = Editor::new(
        PdfFile::from_bytes(e.to_bytes().unwrap()).unwrap(),
        PathBuf::from("prova.pdf"),
    );
    let doc = &again.doc;
    for (_, o) in doc.scan_objects_subset(doc.object_numbers()) {
        assert!(!names_in(&o.unwrap()).iter().any(|n| n == b"Oro"));
    }
    let names: Vec<_> = e.spots().unwrap().into_iter().map(|s| s.name).collect();
    assert_eq!(names, ["Oro lucido"]);
}

#[test]
fn toglie_la_copia_di_illustrator() {
    let mut p = page([0.0, 0.0, 200.0, 100.0], 0, "0 0 1 rg 0 0 50 50 re f");
    p.resources = "<< >> /PieceInfo << /Illustrator << /LastModified (D:20261016) \
        /Private 5 0 R >> /Altro << /Dato 1 >> >>";
    let mut e = Editor::new(
        PdfFile::from_bytes(pdf_extra(
            &[p],
            &[
                "<< /AIMetaData 6 0 R /ContainerVersion 12 >>",
                "<< /Length 9 >>\nstream\n%AI12_File\nendstream",
            ],
        ))
        .unwrap(),
        PathBuf::from("prova.pdf"),
    );
    assert!(e.has_illustrator_data());
    assert_eq!(e.strip_illustrator_data().unwrap(), 1);
    assert!(!e.has_illustrator_data());
    // Riletto il file salvato: la copia non c'è più, le altre voci di PieceInfo restano.
    let again = Editor::new(
        PdfFile::from_bytes(e.to_bytes().unwrap()).unwrap(),
        PathBuf::from("prova.pdf"),
    );
    assert!(!again.has_illustrator_data());
    let doc = &again.doc;
    let objects: Vec<_> = doc
        .scan_objects_subset(doc.object_numbers())
        .filter_map(|(_, o)| o.ok())
        .collect();
    let piece = objects.iter().find_map(|o| match &**o {
        pdfcraft_cos::Object::Dict(d) => d.get(b"PieceInfo").and_then(|p| doc.dict(p)),
        _ => None,
    });
    assert!(piece.is_some_and(|p| p.get(b"Altro").is_some()));
    // La copia stessa, non più raggiunta da niente, non è stata scritta.
    assert!(!objects.iter().any(|o| match &**o {
        pdfcraft_cos::Object::Dict(d) => d.get(b"ContainerVersion").is_some(),
        _ => false,
    }));
    let img = render(&reread(&e), 0);
    assert_eq!((img.1, img.2), (200, 100));
    // Annullabile, e senza copia non c'è niente da fare.
    assert!(e.undo());
    assert!(e.has_illustrator_data());
    let mut plain = editor(&[page([0.0, 0.0, 200.0, 100.0], 0, "")]);
    assert_eq!(plain.strip_illustrator_data().unwrap(), 0);
    assert_eq!(plain.undo_label(), None);
}

/// Tutti i nomi e le chiavi di un oggetto, a qualsiasi profondità.
fn names_in(o: &pdfcraft_cos::Object) -> Vec<Vec<u8>> {
    use pdfcraft_cos::Object;
    match o {
        Object::Name(n) => vec![n.clone()],
        Object::Array(a) => a.iter().flat_map(names_in).collect(),
        Object::Dict(d) => d
            .iter()
            .flat_map(|(k, v)| [vec![k.clone()], names_in(v)].concat())
            .collect(),
        Object::Stream(s) => names_in(&Object::Dict(s.dict.clone())),
        _ => Vec::new(),
    }
}

/// Un filetto magenta chiuso sopra un fondo blu: la fustella fatta in quadricromia.
const HAIRLINE: &str = "0 0 1 rg 0 0 200 100 re f 0 1 0 0 K 4 w 10 10 m 50 10 l 50 50 l 10 50 l h S";

#[test]
fn legge_i_tracciati_con_colore_spessore_e_posizione() {
    let e = editor(&[page([0.0, 0.0, 200.0, 100.0], 0, HAIRLINE)]);
    let scan = e.scan_page(0).unwrap();
    assert_eq!(scan.paths.len(), 2);
    assert!(near(scan.width, pt_to_mm(200.0)) && near(scan.height, pt_to_mm(100.0)));
    let fondo = &scan.paths[0];
    assert!(fondo.line.is_none());
    assert_eq!(fondo.fill.as_ref().unwrap().ink, Ink::Rgb([0.0, 0.0, 1.0]));
    let filetto = &scan.paths[1];
    assert!(filetto.fill.is_none() && filetto.closed() && !filetto.in_form);
    let line = filetto.line.as_ref().unwrap();
    assert_eq!(line.ink, Ink::Cmyk([0.0, 1.0, 0.0, 0.0]));
    assert!(near(line.width, pt_to_mm(4.0)));
    // In millimetri dall'alto a sinistra: y del PDF 10..50 su una pagina alta 100.
    let b = filetto.bounds;
    assert!(near(b[0], pt_to_mm(10.0)) && near(b[1], pt_to_mm(50.0)));
    assert!(near(b[2], pt_to_mm(50.0)) && near(b[3], pt_to_mm(90.0)));
    assert!(near(filetto.length, pt_to_mm(160.0)));
}

#[test]
fn le_pagine_ruotate_si_leggono_come_si_vedono() {
    let e = editor(&[page([0.0, 0.0, 200.0, 100.0], 90, "0 0 0 1 k 0 80 20 20 re f")]);
    let scan = e.scan_page(0).unwrap();
    assert!(near(scan.width, pt_to_mm(100.0)) && near(scan.height, pt_to_mm(200.0)));
    // Ruotata di 90° in senso orario, l'angolo in alto a sinistra va in alto a destra.
    let b = scan.paths[0].bounds;
    assert!(near(b[0], pt_to_mm(80.0)) && near(b[1], 0.0));
    assert!(near(b[2], pt_to_mm(100.0)) && near(b[3], pt_to_mm(20.0)));
}

#[test]
fn il_filetto_diventa_una_fustella_in_tinta() {
    let mut e = editor(&[page([0.0, 0.0, 200.0, 100.0], 0, HAIRLINE)]);
    let before = render(&reread(&e), 0);
    let id = e.scan_page(0).unwrap().paths[1].id;
    let change = Restyle {
        part: Part::Line,
        ink: Some(NewInk::Spot {
            name: "CutContour".into(),
            cmyk: [0.0, 1.0, 0.0, 0.0],
        }),
        width: None,
        overprint: Some(true),
    };
    let r = e.restyle_paths(0, &[id], &change).unwrap();
    assert_eq!((r.done, r.skipped), (1, 0));
    assert_eq!(r.ids, [e.scan_page(0).unwrap().paths[1].id]);
    assert_eq!(e.undo_label(), Some("Tracciati in tinta"));
    let spots = e.spots().unwrap();
    assert_eq!(spots.len(), 1);
    assert_eq!(spots[0].name, "CutContour");
    assert_eq!(spots[0].overprint, Overprint::All);
    let scan = e.scan_page(0).unwrap();
    let line = scan.paths[1].line.as_ref().unwrap();
    assert_eq!(
        line.ink,
        Ink::Spot {
            name: "CutContour".into(),
            tint: 1.0
        }
    );
    assert!(line.overprint && near(line.width, pt_to_mm(4.0)));
    // Il fondo dopo la linea resta senza sovrastampa e com'era.
    assert!(!scan.paths[0].fill.as_ref().unwrap().overprint);
    let img = render(&reread(&e), 0);
    assert_eq!(pixel(&img, 120, 50), pixel(&before, 120, 50));
    // Lo spessore si cambia a parte.
    let thin = Restyle {
        part: Part::Line,
        ink: None,
        width: Some(0.1),
        overprint: None,
    };
    let id = e.scan_page(0).unwrap().paths[1].id;
    assert_eq!(e.restyle_paths(0, &[id], &thin).unwrap().done, 1);
    let line = e.scan_page(0).unwrap().paths[1].line.clone().unwrap();
    assert!(near(line.width, 0.1));
    assert_eq!(
        line.ink,
        Ink::Spot {
            name: "CutContour".into(),
            tint: 1.0
        }
    );
}

#[test]
fn un_tracciato_che_ritaglia_non_si_cambia() {
    let mut e = editor(&[page(
        [0.0, 0.0, 200.0, 100.0],
        0,
        "0 1 0 0 K 10 10 50 50 re W S 0 0 1 rg 0 0 200 100 re f",
    )]);
    let scan = e.scan_page(0).unwrap();
    assert!(scan.paths[0].clips);
    let change = Restyle {
        part: Part::Line,
        ink: Some(NewInk::Cmyk([0.0, 0.0, 0.0, 1.0])),
        width: None,
        overprint: None,
    };
    let r = e.restyle_paths(0, &[scan.paths[0].id], &change).unwrap();
    assert_eq!((r.done, r.skipped), (0, 1));
    assert!(e.undo_label().is_none());
    // Il fondo blu, ritagliato, sta dentro il ritaglio.
    let b = scan.paths[1].bounds;
    assert!(near(b[2] - b[0], 200.0 * 25.4 / 72.0));
    assert!(scan.others.is_empty());
}

#[test]
fn i_tracciati_dei_moduli_si_trovano_e_si_cambiano() {
    let mut p = page([0.0, 0.0, 200.0, 100.0], 0, "q 1 0 0 1 100 0 cm /F Do Q");
    p.resources = "<< /XObject << /F 5 0 R >> >>";
    let form_content = "0 1 0 0 K 1 w 0 0 m 50 50 l S";
    let form = format!(
        "<< /Type /XObject /Subtype /Form /BBox [0 0 200 100] /Length {} >>\nstream\n{form_content}\nendstream",
        form_content.len() + 1
    );
    let mut e = Editor::new(
        PdfFile::from_bytes(pdf_extra(&[p], &[&form])).unwrap(),
        PathBuf::from("prova.pdf"),
    );
    let scan = e.scan_page(0).unwrap();
    let path = &scan.paths[0];
    assert!(path.in_form && !path.closed());
    assert!(near(path.bounds[0], pt_to_mm(100.0)));
    let change = Restyle {
        part: Part::Line,
        ink: Some(NewInk::Spot {
            name: "Cordonatura".into(),
            cmyk: [0.0, 1.0, 0.0, 0.0],
        }),
        width: None,
        overprint: None,
    };
    assert_eq!(e.restyle_paths(0, &[path.id], &change).unwrap().done, 1);
    assert_eq!(e.spots().unwrap()[0].name, "Cordonatura");
    let img = render(&reread(&e), 0);
    assert_eq!((img.1, img.2), (200, 100));
}

#[test]
fn immagini_e_formato_finito() {
    let mut p = page([0.0, 0.0, 200.0, 100.0], 0, "q 100 0 0 50 0 0 cm /Im Do Q");
    p.trim = Some([10.0, 10.0, 190.0, 90.0]);
    p.resources = "<< /XObject << /Im 5 0 R >> >>";
    let img = "<< /Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 8 /Length 1 >>\nstream\n\u{0}\nendstream";
    let e = Editor::new(
        PdfFile::from_bytes(pdf_extra(&[p], &[img])).unwrap(),
        PathBuf::from("prova.pdf"),
    );
    let scan = e.scan_page(0).unwrap();
    let t = scan.trim.unwrap();
    assert!(near(t[0], pt_to_mm(10.0)) && near(t[1], pt_to_mm(10.0)));
    assert_eq!(scan.others.len(), 1);
    let o = scan.others[0];
    assert!(
        near(o[0], 0.0)
            && near(o[1], pt_to_mm(50.0))
            && near(o[2], pt_to_mm(100.0))
            && near(o[3], pt_to_mm(100.0))
    );
}

#[test]
fn colore_in_quadricromia_sul_riempimento() {
    let mut e = editor(&[page([0.0, 0.0, 200.0, 100.0], 0, HAIRLINE)]);
    let id = e.scan_page(0).unwrap().paths[0].id;
    let change = Restyle {
        part: Part::Fill,
        ink: Some(NewInk::Cmyk([0.0, 0.0, 0.0, 1.0])),
        width: None,
        overprint: None,
    };
    assert_eq!(e.restyle_paths(0, &[id], &change).unwrap().done, 1);
    assert_eq!(e.undo_label(), Some("Colore dei tracciati"));
    let scan = e.scan_page(0).unwrap();
    assert_eq!(
        scan.paths[0].fill.as_ref().unwrap().ink,
        Ink::Cmyk([0.0, 0.0, 0.0, 1.0])
    );
    // Il filetto dopo il fondo resta magenta.
    assert_eq!(
        scan.paths[1].line.as_ref().unwrap().ink,
        Ink::Cmyk([0.0, 1.0, 0.0, 0.0])
    );
    let img = render(&reread(&e), 0);
    // Il nero in quadricromia a schermo è un grigio molto scuro (conversione CMYK).
    assert!(pixel(&img, 120, 50).iter().all(|v| *v < 60));
}

/// Striscia rossa larga 5 punti a sinistra, il resto verde, e una linea magenta (la fustella
/// finta) 3 punti dentro il bordo sinistro, su una pagina 200 × 100 senza abbondanza.
const NO_BLEED: &str = "0 1 0 rg 0 0 200 100 re f 1 0 0 rg 0 0 5 100 re f 0 1 0 0 K 1 w 3 20 m 3 80 l S";

fn bleed_spec(mode: BleedMode, sides: [bool; 4]) -> BleedSpec {
    BleedSpec {
        finished: [0.0, 0.0, pt_to_mm(200.0), pt_to_mm(100.0)],
        amount: pt_to_mm(10.0),
        sides,
        mode,
    }
}

#[test]
fn abbondanza_a_specchio_con_formato_finito() {
    let mut e = editor(&[page([0.0, 0.0, 200.0, 100.0], 0, NO_BLEED)]);
    let left = e
        .add_bleed(0, &bleed_spec(BleedMode::Mirror, [true; 4]), &[], &[], &[])
        .unwrap();
    assert_eq!(left, 0);
    assert_eq!(e.undo_label(), Some("Crea abbondanza"));
    let info = e.pages();
    assert!(near(info[0].size.w, pt_to_mm(220.0)) && near(info[0].size.h, pt_to_mm(120.0)));
    let trim = info[0].trim.unwrap();
    assert!(near(trim.w, pt_to_mm(200.0)) && near(trim.h, pt_to_mm(100.0)));
    let img = render(&reread(&e), 0);
    // A sinistra del taglio (x = 10) la grafica ribaltata attorno a x = 11 (un punto dentro, per
    // non lasciare fili nell'anteprima): 2 → 10 dentro (verde), 7 → 5 (rossa).
    assert_eq!(pixel(&img, 2, 60), [0, 255, 0]);
    assert_eq!(pixel(&img, 7, 60), [255, 0, 0]);
    // Sopra e sotto la grafica continua; dentro la pagina è com'era.
    assert_eq!(pixel(&img, 100, 3), [0, 255, 0]);
    assert_eq!(pixel(&img, 12, 3), [255, 0, 0]);
    assert_eq!(pixel(&img, 100, 60), [0, 255, 0]);
    // La fustella finta è ribaltata anche lei (x = 9), perché non è stata tenuta fuori.
    assert!(pixel(&img, 8, 60)[1].min(pixel(&img, 9, 60)[1]) < 200);
    // Il formato finito si legge come TrimBox nella pagina riletta.
    let scan = e.scan_page(0).unwrap();
    let t = scan.trim.unwrap();
    assert!(near(t[0], pt_to_mm(10.0)) && near(t[2], pt_to_mm(210.0)));
}

#[test]
fn la_fustella_non_si_ribalta_nell_abbondanza() {
    let mut e = editor(&[page([0.0, 0.0, 200.0, 100.0], 0, NO_BLEED)]);
    let die = e.scan_page(0).unwrap().paths[2].id;
    let left = e
        .add_bleed(0, &bleed_spec(BleedMode::Mirror, [true; 4]), &[die], &[], &[])
        .unwrap();
    assert_eq!(left, 0);
    let img = render(&reread(&e), 0);
    // Nell'abbondanza al posto della linea c'è la grafica sotto (rossa); la linea vera resta.
    assert_eq!(pixel(&img, 8, 60), [255, 0, 0]);
    assert_eq!(pixel(&img, 9, 60), [255, 0, 0]);
    assert!(pixel(&img, 13, 60)[1] < 100);
    let scan = e.scan_page(0).unwrap();
    assert!(scan.paths.iter().filter(|p| p.line.is_some()).count() >= 1);
}

#[test]
fn abbondanza_allungata_e_solo_su_un_lato() {
    let mut e = editor(&[page([0.0, 0.0, 200.0, 100.0], 0, NO_BLEED)]);
    e.add_bleed(
        0,
        &bleed_spec(BleedMode::Stretch, [false, false, false, true]),
        &[],
        &[],
        &[],
    )
    .unwrap();
    let info = e.pages();
    assert!(near(info[0].size.w, pt_to_mm(210.0)) && near(info[0].size.h, pt_to_mm(100.0)));
    let img = render(&reread(&e), 0);
    // Il bordo rosso si allunga per tutta l'abbondanza.
    assert_eq!(pixel(&img, 1, 50), [255, 0, 0]);
    assert_eq!(pixel(&img, 8, 50), [255, 0, 0]);
    assert_eq!(pixel(&img, 150, 50), [0, 255, 0]);
}

#[test]
fn abbondanza_non_valida() {
    let mut e = editor(&[page([0.0, 0.0, 200.0, 100.0], 0, NO_BLEED)]);
    let mut spec = bleed_spec(BleedMode::Mirror, [false; 4]);
    assert!(e.add_bleed(0, &spec, &[], &[], &[]).is_err());
    spec.sides = [true; 4];
    spec.amount = f64::NAN;
    assert!(e.add_bleed(0, &spec, &[], &[], &[]).is_err());
    spec.amount = 3.0;
    spec.finished = [10.0, 10.0, 10.2, 10.2];
    assert!(e.add_bleed(0, &spec, &[], &[], &[]).is_err());
    assert_eq!(e.undo_label(), None);
}

#[test]
fn abbondanza_su_una_pagina_ruotata() {
    // 100 × 200 ruotata di 90°: si vede 200 × 100. Il quadrato rosso in basso a sinistra del
    // file finisce in alto a sinistra come si vede.
    let mut e = editor(&[page(
        [0.0, 0.0, 100.0, 200.0],
        90,
        "0 1 0 rg 0 0 100 200 re f 1 0 0 rg 0 0 20 20 re f",
    )]);
    e.add_bleed(0, &bleed_spec(BleedMode::Mirror, [true; 4]), &[], &[], &[])
        .unwrap();
    let info = e.pages();
    assert!(near(info[0].size.w, pt_to_mm(220.0)) && near(info[0].size.h, pt_to_mm(120.0)));
    assert_eq!(info[0].rotation, 0);
    let img = render(&reread(&e), 0);
    // Il rosso in alto a sinistra si ribalta anche nell'angolo dell'abbondanza.
    assert_eq!(pixel(&img, 15, 15), [255, 0, 0]);
    assert_eq!(pixel(&img, 5, 5), [255, 0, 0]);
    assert_eq!(pixel(&img, 215, 115), [0, 255, 0]);
}

#[test]
fn nessun_filo_bianco_tra_abbondanza_e_pagina() {
    let mut e = editor(&[page([0.0, 0.0, 200.0, 100.0], 0, "0 1 0 rg 0 0 200 100 re f")]);
    // Il bordo del formato finito cade a metà di un pixel (10,5 punti).
    let mut spec = bleed_spec(BleedMode::Mirror, [true; 4]);
    spec.amount = pt_to_mm(10.5);
    e.add_bleed(0, &spec, &[], &[], &[]).unwrap();
    let img = render(&reread(&e), 0);
    for (x, y) in [(10, 60), (210, 60), (100, 10), (100, 110), (10, 10)] {
        assert_eq!(pixel(&img, x, y), [0, 255, 0], "({x}, {y})");
    }
}

#[test]
fn lavoro_piccolo_su_fondo_bianco_e_fustella_sul_bordo() {
    // Fondo bianco su tutta la pagina, un rettangolo verde 100 × 50 da (50, 25), una fustella
    // magenta spessa 4 proprio sul suo bordo e un segno di taglio nero più in là.
    let mut e = editor(&[page(
        [0.0, 0.0, 200.0, 100.0],
        0,
        "1 1 1 rg 0 0 200 100 re f 0 1 0 rg 50 25 100 50 re f \
         0 1 0 0 K 4 w 50 25 100 50 re S 0 0 0 1 K 0.5 w 30 25 m 42 25 l S",
    )]);
    let die = e.scan_page(0).unwrap().paths[2].id;
    let spec = BleedSpec {
        finished: [pt_to_mm(50.0), pt_to_mm(25.0), pt_to_mm(150.0), pt_to_mm(75.0)],
        amount: pt_to_mm(10.0),
        sides: [true; 4],
        mode: BleedMode::Mirror,
    };
    e.add_bleed(0, &spec, &[die], &[], &[]).unwrap();
    let info = e.pages();
    assert!(near(info[0].size.w, pt_to_mm(120.0)) && near(info[0].size.h, pt_to_mm(70.0)));
    let img = render(&reread(&e), 0);
    // L'abbondanza è verde fino al bordo: niente bianco del fondo, niente segno di taglio.
    for (x, y) in [(3, 35), (6, 35), (60, 3), (116, 66), (2, 2)] {
        assert_eq!(pixel(&img, x, y), [0, 255, 0], "({x}, {y})");
    }
    // La fustella resta intera: anche la metà fuori dal formato finito (x = 9 → 1 punto fuori).
    assert!(pixel(&img, 9, 35)[1] < 100);
    assert!(pixel(&img, 11, 35)[1] < 100);
}

#[test]
fn nessun_filo_bianco_con_il_fondo_bianco_dietro() {
    // Il lavoro verde sta su un fondo bianco e il suo bordo cade a metà di un pixel.
    let mut e = editor(&[page(
        [0.0, 0.0, 200.0, 100.0],
        0,
        "1 1 1 rg 0 0 200 100 re f 0 1 0 rg 50.5 25.5 100 50 re f",
    )]);
    let spec = BleedSpec {
        finished: [pt_to_mm(50.5), pt_to_mm(24.5), pt_to_mm(150.5), pt_to_mm(74.5)],
        amount: pt_to_mm(10.0),
        sides: [true; 4],
        mode: BleedMode::Mirror,
    };
    let paper = e.scan_page(0).unwrap().paths[0].id;
    e.add_bleed(0, &spec, &[], &[paper], &[]).unwrap();
    let img = render(&reread(&e), 0);
    for (x, y) in [
        (10, 35),
        (11, 35),
        (110, 35),
        (60, 10),
        (60, 11),
        (60, 60),
        (10, 10),
        (110, 60),
    ] {
        assert_eq!(pixel(&img, x, y), [0, 255, 0], "({x}, {y})");
    }
}

/// Come il file di prova di Michel: un fondo rosso, una cornice ciano spessa sul suo bordo (la
/// fustella fatta a mano) e una stella gialla, su una pagina 200 × 100.
const BACKGROUND_AND_FRAME: &str = "0 1 1 0 k 10 10 180 80 re f 1 0 0 0 K 4 w 10 10 180 80 re S \
     0 0 1 0 K 1 w 90 30 m 110 30 l 100 70 l h S";

#[test]
fn abbondanza_solo_dello_sfondo_scelto() {
    let mut e = editor(&[page([0.0, 0.0, 200.0, 100.0], 0, BACKGROUND_AND_FRAME)]);
    let red = e.scan_page(0).unwrap().paths[0].id;
    let spec = BleedSpec {
        finished: [pt_to_mm(10.0), pt_to_mm(10.0), pt_to_mm(190.0), pt_to_mm(90.0)],
        amount: pt_to_mm(8.0),
        sides: [true; 4],
        mode: BleedMode::Mirror,
    };
    e.add_bleed(0, &spec, &[], &[], &[red]).unwrap();
    let info = e.pages();
    assert!(near(info[0].size.w, pt_to_mm(196.0)) && near(info[0].size.h, pt_to_mm(96.0)));
    let img = render(&reread(&e), 0);
    // Il rosso arriva al bordo nuovo; la cornice ciano resta una sola, al suo posto (x = 8 → 6..10).
    let red_px = pixel(&img, 1, 48);
    assert!(red_px[0] > 200 && red_px[1] < 80, "{red_px:?}");
    let frame_px = pixel(&img, 8, 48);
    assert!(frame_px[0] < 80 && frame_px[2] > 150, "{frame_px:?}");
    // Nessuna seconda cornice ribaltata nell'abbondanza.
    let inside_bleed = pixel(&img, 3, 48);
    assert!(inside_bleed[0] > 200 && inside_bleed[2] < 80, "{inside_bleed:?}");
    // La stella e la cornice sono ancora tracciati che si possono scegliere.
    let scan = e.scan_page(0).unwrap();
    assert!(scan.paths.iter().any(|p| {
        p.line
            .as_ref()
            .is_some_and(|l| l.ink == Ink::Cmyk([0.0, 0.0, 1.0, 0.0]))
    }));
}

#[test]
fn fustella_dall_unione_dei_tracciati_scelti() {
    // Due rettangoli che si sovrappongono e uno staccato.
    let mut e = editor(&[page(
        [0.0, 0.0, 200.0, 100.0],
        0,
        "0 0 1 rg 10 10 50 50 re f 40 40 50 50 re f 150 10 20 20 re f",
    )]);
    let ids: Vec<PathId> = e.scan_page(0).unwrap().paths.iter().map(|p| p.id).collect();
    let die = NewDie {
        name: "Taglio".into(),
        cmyk: [0.0, 1.0, 0.0, 0.0],
        width: 0.1,
        overprint: true,
    };
    assert_eq!(e.add_die(0, &ids, &die).unwrap(), 2);
    assert_eq!(e.undo_label(), Some("Crea fustella"));
    let scan = e.scan_page(0).unwrap();
    assert_eq!(scan.paths.len(), 4);
    let cut = &scan.paths[3];
    let line = cut.line.as_ref().unwrap();
    assert_eq!(
        line.ink,
        Ink::Spot {
            name: "Taglio".into(),
            tint: 1.0
        }
    );
    assert!(line.overprint && near(line.width, 0.1) && cut.fill.is_none());
    assert_eq!(cut.parts.len(), 2);
    // L'unione dei primi due: da (10, 10) a (90, 90) punti, cioè in mm dall'alto.
    let b = cut.bounds;
    assert!(near(b[0], pt_to_mm(10.0)) && near(b[2], pt_to_mm(170.0)));
    assert!(near(b[1], pt_to_mm(10.0)) && near(b[3], pt_to_mm(90.0)));
    // Il contorno unito ha 8 vertici (una L doppia), non due quadrati sovrapposti.
    let big = cut.parts.iter().max_by_key(|p| p.points.len()).unwrap();
    assert_eq!(big.points.len(), 8);
    assert!(e.spots().unwrap().iter().any(|s| s.name == "Taglio"));
    // Niente area chiusa: errore e nessuna modifica.
    let mut e = editor(&[page([0.0, 0.0, 200.0, 100.0], 0, "0 0 0 1 K 10 10 m 50 50 l S")]);
    let ids: Vec<PathId> = e.scan_page(0).unwrap().paths.iter().map(|p| p.id).collect();
    assert!(e.add_die(0, &ids, &die).is_err());
    assert_eq!(e.undo_label(), None);
}

#[test]
fn fustella_su_una_pagina_ruotata() {
    let mut e = editor(&[page([0.0, 0.0, 100.0, 200.0], 90, "0 0 1 rg 10 20 30 40 re f")]);
    let before = e.scan_page(0).unwrap().paths[0].bounds;
    let ids = [e.scan_page(0).unwrap().paths[0].id];
    let die = NewDie {
        name: "Taglio".into(),
        cmyk: [0.0, 1.0, 0.0, 0.0],
        width: 0.1,
        overprint: true,
    };
    e.add_die(0, &ids, &die).unwrap();
    let after = e.scan_page(0).unwrap().paths[1].bounds;
    for (a, b) in after.iter().zip(before) {
        assert!(near(*a, b), "{after:?} {before:?}");
    }
}

/// Un cerchio (quattro curve) di centro (cx, cy) e raggio r, in punti.
fn circle(cx: f64, cy: f64, r: f64) -> String {
    let k = r * 0.552_284_75;
    format!(
        "{} {cy} m {} {} {} {} {cx} {} c {} {} {} {} {} {cy} c {} {} {} {} {cx} {} c {} {} {} {} {} {cy} c h",
        cx + r,
        cx + r,
        cy + k,
        cx + k,
        cy + r,
        cy + r,
        cx - k,
        cy + r,
        cx - r,
        cy + k,
        cx - r,
        cx - r,
        cy - k,
        cx - k,
        cy - r,
        cy - r,
        cx + k,
        cy - r,
        cx + r,
        cy - k,
        cx + r,
    )
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn is_red(p: [u8; 3]) -> bool {
    p[0] > 200 && p[1] < 60 && p[2] < 60
}

fn is_blue(p: [u8; 3]) -> bool {
    p[2] > 200 && p[0] < 60 && p[1] < 60
}

fn is_white(p: [u8; 3]) -> bool {
    p.iter().all(|v| *v > 240)
}

#[test]
fn abbondanza_che_segue_un_cerchio() {
    // Grafica rossa a sinistra e blu a destra, ritagliata sul cerchio; sopra la fustella nera.
    let c = circle(150.0, 150.0, 100.0);
    let content = leak(format!(
        "q {c} W n 1 0 0 rg 0 0 150 300 re f 0 0 1 rg 150 0 150 300 re f Q 0 0 0 1 K 0.5 w {c} S"
    ));
    let mut e = editor(&[page([0.0, 0.0, 400.0, 300.0], 0, content)]);
    let scan = e.scan_page(0).unwrap();
    let die: Vec<PathId> = scan
        .paths
        .iter()
        .filter(|p| p.line.is_some())
        .map(|p| p.id)
        .collect();
    assert_eq!(outline_is_rectangle(&scan, &die), Some(false));
    e.add_shaped_bleed(0, 5.0, &die, &die, &[], &[]).unwrap();
    assert_eq!(e.undo_label(), Some("Crea abbondanza"));
    let b = mm_to_pt(5.0);
    let size = 200.0 + 2.0 * b;
    let info = &e.pages()[0];
    assert!(near(info.size.w, pt_to_mm(size)) && near(info.size.h, pt_to_mm(size)));
    let img = render(&reread(&e), 0);
    let mid = (size / 2.0) as u32;
    // Fuori dal cerchio, a 2,5 mm: a sinistra il rosso, a destra il blu.
    let out = (100.0 + mm_to_pt(2.5)) as u32;
    assert!(
        is_red(pixel(&img, mid - out, mid)),
        "{:?}",
        pixel(&img, mid - out, mid)
    );
    assert!(
        is_blue(pixel(&img, mid + out, mid)),
        "{:?}",
        pixel(&img, mid + out, mid)
    );
    // Anche in diagonale (dentro un ventaglio o tra due lati).
    let d = ((100.0 + mm_to_pt(2.5)) / 2f64.sqrt()) as u32;
    assert!(is_red(pixel(&img, mid - d, mid - d)));
    assert!(is_blue(pixel(&img, mid + d, mid + d)));
    // Nell'angolo della pagina, oltre l'abbondanza, resta il bianco.
    assert!(is_white(pixel(&img, 3, 3)));
    assert!(is_white(pixel(&img, size as u32 - 3, size as u32 - 3)));
    // La fustella resta: un pixel scuro sul cerchio, in alto.
    let top = (size / 2.0 - 100.0) as u32;
    let dark = (top - 1..=top + 1).any(|y| pixel(&img, mid, y).iter().all(|v| *v < 120));
    assert!(dark, "{:?}", pixel(&img, mid, top));
    // Il formato finito è il rettangolo del cerchio.
    let trim = e.pages()[0].trim.unwrap();
    assert!(
        near(trim.w, pt_to_mm(200.0)) && near(trim.h, pt_to_mm(200.0)),
        "{trim:?}"
    );
}

#[test]
fn abbondanza_che_segue_una_stella() {
    // Una stella a cinque punte rossa: sulle punte (angoli stretti) e negli incavi.
    let (cx, cy) = (150.0, 150.0);
    let mut d = String::from("1 0 0 rg ");
    let mut tips = Vec::new();
    let mut notches = Vec::new();
    for i in 0..10 {
        let a = std::f64::consts::FRAC_PI_2 + i as f64 * std::f64::consts::PI / 5.0;
        let r = if i % 2 == 0 { 120.0 } else { 50.0 };
        let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
        if i % 2 == 0 {
            tips.push(a);
        } else {
            notches.push(a);
        }
        d.push_str(&format!("{x} {y} {} ", if i == 0 { "m" } else { "l" }));
    }
    d.push_str("h f");
    let mut e = editor(&[page([0.0, 0.0, 300.0, 300.0], 0, leak(d))]);
    let id = e.scan_page(0).unwrap().paths[0].id;
    let before = e.scan_page(0).unwrap().paths[0].bounds;
    e.add_shaped_bleed(0, 3.0, &[id], &[], &[], &[]).unwrap();
    let img = render(&reread(&e), 0);
    let b = mm_to_pt(3.0);
    // Il centro della stella sulla pagina nuova (asse y in giù, come i pixel).
    let x0 = mm_to_pt(before[0]) - b;
    let y0 = mm_to_pt(before[1]) - b;
    let (ccx, ccy) = (cx - x0, (300.0 - cy) - y0);
    let at = |a: f64, r: f64| pixel(&img, (ccx + r * a.cos()) as u32, (ccy - r * a.sin()) as u32);
    for a in &tips {
        // Oltre la punta di 1,5 mm.
        let p = at(*a, 120.0 + mm_to_pt(1.5));
        assert!(is_red(p), "punta {a}: {p:?}");
    }
    for a in &notches {
        // Nell'incavo, 1,5 mm fuori.
        let p = at(*a, 50.0 + mm_to_pt(1.5));
        assert!(is_red(p), "incavo {a}: {p:?}");
        // A metà tra due punte, lontano dalla stella: bianco.
        let p = at(*a, 95.0);
        assert!(is_white(p), "fuori {a}: {p:?}");
    }
}

#[test]
fn il_rettangolo_si_riconosce() {
    let c = leak(format!(
        "0 0 1 rg 10 10 100 50 re f {} f 0 0 m 100 0 l 50 80 l h f",
        circle(200.0, 50.0, 30.0)
    ));
    let e = editor(&[page([0.0, 0.0, 300.0, 100.0], 0, c)]);
    let scan = e.scan_page(0).unwrap();
    let id = |i: usize| [scan.paths[i].id];
    assert_eq!(outline_is_rectangle(&scan, &id(0)), Some(true));
    assert_eq!(outline_is_rectangle(&scan, &id(1)), Some(false));
    assert_eq!(outline_is_rectangle(&scan, &id(2)), Some(false));
    assert_eq!(outline_is_rectangle(&scan, &[]), None);
}

#[test]
fn lo_sfondo_sagomato_scelto_si_allarga_in_un_tracciato_solo() {
    // Un cerchio rosso con sopra un testo finto (quadratino blu): si sceglie il cerchio.
    let content = leak(format!(
        "1 0 0 rg {} f 0 0 1 rg 140 140 20 20 re f",
        circle(150.0, 150.0, 100.0)
    ));
    let mut e = editor(&[page([0.0, 0.0, 300.0, 300.0], 0, content)]);
    let before = e.scan_page(0).unwrap();
    let id = before.paths[0].id;
    e.add_shaped_bleed(0, 3.0, &[id], &[], &[], &[id]).unwrap();
    let after = e.scan_page(0).unwrap();
    // Sempre due tracciati: il cerchio, ora più grande di 3 mm per lato, e il quadratino.
    assert_eq!(after.paths.len(), 2);
    let (b0, b1) = (before.paths[0].bounds, after.paths[0].bounds);
    let page_w = pt_to_mm(200.0) + 6.0;
    assert!(near(b1[0], 0.0) && near(b1[1], 0.0), "{b1:?}");
    assert!(
        (b1[2] - page_w).abs() < 0.05 && (b1[3] - page_w).abs() < 0.05,
        "{b1:?} {b0:?}"
    );
    assert_eq!(after.paths[0].parts.len(), 1);
    let info = &e.pages()[0];
    assert!(near(info.size.w, page_w) && near(info.trim.unwrap().w, pt_to_mm(200.0)));
    // Il quadratino è rimasto al suo posto, al centro.
    let q = after.paths[1].bounds;
    assert!(near((q[0] + q[2]) / 2.0, page_w / 2.0));
}

#[test]
fn lo_sfondo_rettangolare_scelto_si_allarga_con_gli_angoli_vivi() {
    let mut e = editor(&[page(
        [0.0, 0.0, 300.0, 200.0],
        0,
        "1 0 0 rg 50 50 200 100 re f 0 0 1 rg 140 90 20 20 re f",
    )]);
    let scan = e.scan_page(0).unwrap();
    let id = scan.paths[0].id;
    let spec = BleedSpec {
        finished: scan.paths[0].bounds,
        amount: 3.0,
        sides: [true; 4],
        mode: BleedMode::Mirror,
    };
    e.add_bleed(0, &spec, &[], &[], &[id]).unwrap();
    let after = e.scan_page(0).unwrap();
    assert_eq!(after.paths.len(), 2);
    let img = render(&reread(&e), 0);
    // Gli angoli della pagina sono rossi: niente angoli tondi.
    assert!(is_red(pixel(&img, 1, 1)) && is_red(pixel(&img, img.1 - 2, img.2 - 2)));
    assert_eq!(after.paths[0].parts[0].points.len(), 4);
}

#[test]
fn gli_oggetti_mascherati_scelti_si_allargano_con_la_maschera() {
    // Una maschera quadrata; dentro, il rosso esce dalla maschera e il blu si ferma sul bordo.
    let mut e = editor(&[page(
        [0.0, 0.0, 300.0, 300.0],
        0,
        "q 50 50 100 100 re W n 1 0 0 rg 0 0 100 300 re f 0 0 1 rg 100 50 50 100 re f Q",
    )]);
    let scan = e.scan_page(0).unwrap();
    assert_eq!(scan.paths.len(), 2);
    let ids: Vec<PathId> = scan.paths.iter().map(|p| p.id).collect();
    // Il formato finito dei due scelti è quello che si vede: la maschera.
    let v = scan.paths[0].visible;
    assert!(near(v[0], pt_to_mm(50.0)) && near(v[2], pt_to_mm(100.0)), "{v:?}");
    let finished = [pt_to_mm(50.0), pt_to_mm(150.0), pt_to_mm(150.0), pt_to_mm(250.0)];
    let spec = BleedSpec {
        finished,
        amount: 3.0,
        sides: [true; 4],
        mode: BleedMode::Mirror,
    };
    e.add_bleed(0, &spec, &[], &[], &ids).unwrap();
    // Sempre due tracciati, senza copie.
    assert_eq!(e.scan_page(0).unwrap().paths.len(), 2);
    let img = render(&reread(&e), 0);
    let (w, h) = (img.1, img.2);
    assert!((f64::from(w) - (100.0 + 2.0 * mm_to_pt(3.0))).abs() < 1.5);
    for y in [1, h / 2, h - 2] {
        assert!(is_red(pixel(&img, 1, y)), "{y}: {:?}", pixel(&img, 1, y));
        assert!(is_blue(pixel(&img, w - 2, y)), "{y}: {:?}", pixel(&img, w - 2, y));
    }
}

#[test]
fn oggetti_mascherati_da_un_cerchio_si_allargano_lungo_il_cerchio() {
    let c = circle(150.0, 150.0, 100.0);
    let content = leak(format!(
        "q {c} W n 1 0 0 rg 0 0 150 300 re f 0 0 1 rg 150 50 100 200 re f Q"
    ));
    let mut e = editor(&[page([0.0, 0.0, 300.0, 300.0], 0, content)]);
    let ids: Vec<PathId> = e.scan_page(0).unwrap().paths.iter().map(|p| p.id).collect();
    assert_eq!(ids.len(), 2);
    e.add_shaped_bleed(0, 5.0, &ids, &[], &[], &ids).unwrap();
    assert_eq!(e.scan_page(0).unwrap().paths.len(), 2);
    let size = 200.0 + 2.0 * mm_to_pt(5.0);
    let info = &e.pages()[0];
    assert!(near(info.size.w, pt_to_mm(size)), "{:?}", info.size);
    let img = render(&reread(&e), 0);
    let mid = (size / 2.0) as u32;
    let out = (100.0 + mm_to_pt(2.5)) as u32;
    assert!(is_red(pixel(&img, mid - out, mid)));
    assert!(
        is_blue(pixel(&img, mid + out, mid)),
        "{:?}",
        pixel(&img, mid + out, mid)
    );
    assert!(is_white(pixel(&img, 3, 3)));
}

#[test]
fn gli_oggetti_sovrapposti_si_allargano_solo_fuori() {
    // Due quadrati che si sovrappongono: il blu sopra copre metà del rosso.
    let mut e = editor(&[page(
        [0.0, 0.0, 300.0, 200.0],
        0,
        "1 0 0 rg 50 50 100 100 re f 0 0 1 rg 100 50 100 100 re f",
    )]);
    let scan = e.scan_page(0).unwrap();
    let ids: Vec<PathId> = scan.paths.iter().map(|p| p.id).collect();
    e.add_shaped_bleed(0, 3.0, &ids, &[], &[], &ids).unwrap();
    let img = render(&reread(&e), 0);
    let b = mm_to_pt(3.0);
    // Dentro, il bordo tra rosso e blu è dov'era (x = 100 della pagina di prima).
    let at = |x: f64, y: f64| pixel(&img, (x - 50.0 + b) as u32, (150.0 - y + b) as u32);
    assert!(is_red(at(98.0, 100.0)) && is_blue(at(102.0, 100.0)));
    // Fuori: sopra il rosso c'è rosso, sopra il blu c'è blu, divisi dove si dividono dentro.
    assert!(is_red(at(98.0, 152.0)) && is_blue(at(102.0, 152.0)));
    assert!(is_red(at(48.0, 100.0)) && is_blue(at(202.0, 100.0)));
}

#[test]
fn la_fustella_aperta_diventa_una_sagoma() {
    // Un quadrato disegnato con quattro tratti aperti che si toccano.
    let content =
        "0 0 0 1 K 0.5 w 50 50 m 250 50 l S 250 50 m 250 250 l S 250 250 m 50 250 l S 50 250 m 50 50 l S";
    let e = editor(&[page([0.0, 0.0, 300.0, 300.0], 0, content)]);
    let scan = e.scan_page(0).unwrap();
    let die: Vec<PathId> = scan.paths.iter().map(|p| p.id).collect();
    assert_eq!(die.len(), 4);
    let shape = die_shape(&scan, &die).unwrap();
    let side = pt_to_mm(200.0);
    let area = shape_area(&shape);
    assert!(
        (area - side * side).abs() < side * 4.0 * 0.2,
        "{area} contro {}",
        side * side
    );
}

#[test]
fn la_o_fatta_di_due_cerchi_ha_il_foro_e_resta_un_pezzo() {
    // Una O (due cerchi, tracciati separati) e un quadratino a parte: due pezzi.
    let outer = circle(100.0, 100.0, 80.0);
    let inner = circle(100.0, 100.0, 40.0);
    let content = leak(format!(
        "0 0 0 1 K 0.5 w {outer} S {inner} S 220 80 m 260 80 l 260 120 l 220 120 l h S"
    ));
    let e = editor(&[page([0.0, 0.0, 300.0, 300.0], 0, content)]);
    let scan = e.scan_page(0).unwrap();
    let die: Vec<PathId> = scan.paths.iter().map(|p| p.id).collect();
    assert_eq!(die.len(), 3);
    let shape = die_shape(&scan, &die).unwrap();
    let (r1, r2, q) = (pt_to_mm(80.0), pt_to_mm(40.0), pt_to_mm(40.0));
    let pi = std::f64::consts::PI;
    let want = pi * (r1 * r1 - r2 * r2) + q * q;
    assert!(
        (shape_area(&shape) - want).abs() < want * 0.02,
        "{} contro {want}",
        shape_area(&shape)
    );
    let pieces = split_shape(&shape);
    assert_eq!(pieces.len(), 2);
    // La O porta con sé il suo foro.
    let o = pieces.iter().find(|p| p.len() == 2).unwrap();
    let o_area = shape_area(o);
    assert!((o_area - pi * (r1 * r1 - r2 * r2)).abs() < o_area * 0.02);
}

#[test]
fn i_fogli_del_nesting_ritagliano_le_copie_sulla_sagoma() {
    // Pagina tutta rossa con una fustella tonda: sul foglio resta il cerchio più l'abbondanza.
    let c = circle(150.0, 150.0, 100.0);
    let content = leak(format!("1 0 0 rg 0 0 300 300 re f 0 0 0 1 K 0.5 w {c} S"));
    let file = PdfFile::from_bytes(pdf(&[page([0.0, 0.0, 300.0, 300.0], 0, content)])).unwrap();
    let scan = file.scan_page(0).unwrap();
    let die: Vec<PathId> = scan
        .paths
        .iter()
        .filter(|p| p.line.is_some())
        .map(|p| p.id)
        .collect();
    let shape = die_shape(&scan, &die).unwrap();
    let r = pt_to_mm(100.0);
    assert!((shape_area(&shape) - std::f64::consts::PI * r * r).abs() < r * r * 0.02);
    let clip = grow_shape(&shape, 3.0);
    let page_mm = pt_to_mm(300.0);
    // Due copie affiancate su un foglio largo due pagine; la seconda girata di 90°.
    let sheet = NestSheet {
        width: 2.0 * page_mm,
        height: page_mm,
        pieces: vec![
            SheetPiece {
                source: 0,
                page: 0,
                matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                clip: clip.clone(),
                hide: Vec::new(),
            },
            SheetPiece {
                source: 0,
                page: 0,
                // (x, y) → (page_mm - y, x) spostato a destra: 90° in senso orario.
                matrix: [0.0, 1.0, -1.0, 0.0, 2.0 * page_mm, 0.0],
                clip,
                hide: Vec::new(),
            },
        ],
        lines: Vec::new(),
    };
    let out = nest_document(&[&file], &[sheet], None).unwrap();
    let pdf = Pdf::new(out.to_bytes().unwrap()).unwrap();
    let img = render(&pdf, 0);
    assert_eq!((img.1, img.2), (600, 300));
    for cx in [150, 450] {
        // Il centro del cerchio è rosso, l'angolo della pagina (fuori dalla sagoma) bianco.
        assert!(is_red(pixel(&img, cx, 150)));
        assert!(
            is_white(pixel(&img, cx - 140, 10)),
            "{:?}",
            pixel(&img, cx - 140, 10)
        );
        // A 2 mm fuori dal cerchio c'è ancora il rosso dell'abbondanza; a 5 mm no.
        let two = (100.0 + mm_to_pt(2.0)) as u32;
        let five = (100.0 + mm_to_pt(5.0)) as u32;
        assert!(
            is_red(pixel(&img, cx, 150 + two)),
            "{:?}",
            pixel(&img, cx, 150 + two)
        );
        assert!(is_white(pixel(&img, cx, 150 + five)));
    }
}

#[test]
fn con_le_linee_comuni_la_fustella_dei_pezzi_sparisce() {
    // Un quadrato rosso con la fustella nera spessa sul bordo: due copie affiancate senza
    // distanza. Le fustelle dei pezzi non si disegnano; sopra c'è una linea sola in tinta Taglio.
    let content = leak("1 0 0 rg 0 0 100 100 re f 0 0 0 1 K 6 w 0 0 100 100 re S".to_string());
    let file = PdfFile::from_bytes(pdf(&[page([0.0, 0.0, 100.0, 100.0], 0, content)])).unwrap();
    let scan = file.scan_page(0).unwrap();
    let die: Vec<PathId> = scan
        .paths
        .iter()
        .filter(|p| p.line.is_some())
        .map(|p| p.id)
        .collect();
    assert_eq!(die.len(), 1);
    let side = pt_to_mm(100.0);
    let piece = |x: f64| SheetPiece {
        source: 0,
        page: 0,
        matrix: [1.0, 0.0, 0.0, 1.0, x, 0.0],
        clip: Vec::new(),
        hide: die.clone(),
    };
    // La linea comune: il lato in mezzo, in verticale.
    let sheet = NestSheet {
        width: 2.0 * side,
        height: side,
        pieces: vec![piece(0.0), piece(side)],
        lines: vec![vec![[side, 0.0], [side, side]]],
    };
    let ink = NewDie {
        name: "Taglio".into(),
        cmyk: [0.0, 1.0, 0.0, 0.0],
        width: 2.0,
        // Senza sovrastampa: sul rosso il magenta in sovrastampa resterebbe rosso.
        overprint: false,
    };
    let out = nest_document(&[&file], &[sheet], Some(&ink)).unwrap();
    let bytes = out.to_bytes().unwrap();
    let pdf = Pdf::new(bytes.clone()).unwrap();
    let img = render(&pdf, 0);
    // Dove c'era la fustella nera (il bordo in alto) ora c'è il rosso della grafica.
    assert!(is_red(pixel(&img, 50, 1)), "{:?}", pixel(&img, 50, 1));
    assert!(is_red(pixel(&img, 150, 1)), "{:?}", pixel(&img, 150, 1));
    // Sul lato comune c'è la linea magenta della tinta, non il nero.
    let p = pixel(&img, 100, 50);
    assert!(p[1] < 120 && p[0] > 150 && p[2] > 60, "{p:?}");
    // La tinta si chiama come deve.
    let scan = out.scan_page(0).unwrap();
    assert!(scan.paths.iter().any(|q| matches!(
        q.line.as_ref().map(|l| &l.ink),
        Some(Ink::Spot { name, .. }) if name == "Taglio"
    )));
    // Senza togliere le fustelle il nero resta.
    let sheet = NestSheet {
        width: side,
        height: side,
        pieces: vec![SheetPiece {
            hide: Vec::new(),
            ..piece(0.0)
        }],
        lines: Vec::new(),
    };
    let out = nest_document(&[&file], &[sheet], None).unwrap();
    let img = render(&Pdf::new(out.to_bytes().unwrap()).unwrap(), 0);
    let p = pixel(&img, 50, 1);
    assert!(p.iter().all(|v| *v < 60), "{p:?}");
}

#[test]
fn i_tracciati_di_ritaglio_sagomati_diventano_fustella() {
    // Un rettangolo di pagina che ritaglia tutto, poi un cerchio che ritaglia la grafica: solo
    // il cerchio conta.
    let c = circle(150.0, 150.0, 100.0);
    let content = leak(format!(
        "q 0 0 400 300 re W n q {c} W n 1 0 0 rg 0 0 400 300 re f Q Q"
    ));
    let mut e = editor(&[page([0.0, 0.0, 400.0, 300.0], 0, content)]);
    let scan = e.scan_page(0).unwrap();
    let clips = scan.clip_outlines();
    assert_eq!(clips.len(), 1, "{clips:?}");
    let die = NewDie {
        name: "Taglio".into(),
        cmyk: [0.0, 1.0, 0.0, 0.0],
        width: 0.1,
        overprint: true,
    };
    assert_eq!(e.add_die_outline(0, &clips, &die).unwrap(), 1);
    let after = e.scan_page(0).unwrap();
    let line = after.paths.iter().find(|p| p.line.is_some()).unwrap();
    // Il cerchio ha raggio 100 punti: 70,6 mm di diametro.
    let w = line.bounds[2] - line.bounds[0];
    assert!((w - 70.56).abs() < 0.3, "{w}");
}

#[test]
fn un_rotolo_di_50_metri_usa_la_user_unit() {
    // Un quadrato rosso in cima al rotolo e uno in fondo, a 50 m: la pagina dichiara una
    // UserUnit e il disegno resta a misura vera.
    let content = leak("1 0 0 rg 0 0 100 100 re f".to_string());
    let file = PdfFile::from_bytes(pdf(&[page([0.0, 0.0, 100.0, 100.0], 0, content)])).unwrap();
    let side = pt_to_mm(100.0);
    let (w, h) = (1000.0, 50_000.0);
    let piece = |y: f64| SheetPiece {
        source: 0,
        page: 0,
        matrix: [1.0, 0.0, 0.0, 1.0, 0.0, y],
        clip: Vec::new(),
        hide: Vec::new(),
    };
    let sheet = NestSheet {
        width: w,
        height: h,
        pieces: vec![piece(0.0), piece(h - side)],
        lines: Vec::new(),
    };
    let out = nest_document(&[&file], &[sheet], None).unwrap();
    let pdf = Pdf::new(out.to_bytes().unwrap()).unwrap();
    let p = &pdf.pages()[0];
    let unit = p
        .raw()
        .get::<f64>(b"UserUnit")
        .expect("la pagina lunga ha la UserUnit");
    assert_eq!(unit, 10.0);
    let mb = p.media_box();
    assert!((mb.y1 - mb.y0) <= 14_400.0);
    // MediaBox per UserUnit = 50 m, al decimo di millimetro.
    let long = pt_to_mm((mb.y1 - mb.y0) * unit);
    assert!((long - h).abs() < 0.1, "{long}");
    assert!((pt_to_mm((mb.x1 - mb.x0) * unit) - w).abs() < 0.1);
    // Disegnata un punto per unità: i quadrati sono di 10 pixel, in cima e in fondo.
    let img = render(&pdf, 0);
    let last = img.2 - 1;
    assert!(is_red(pixel(&img, 5, 5)), "{:?}", pixel(&img, 5, 5));
    assert!(is_white(pixel(&img, 5, 15)));
    assert!(is_red(pixel(&img, 5, last - 5)), "{:?}", pixel(&img, 5, last - 5));
    assert!(is_white(pixel(&img, 5, last - 15)));
    assert!(is_white(pixel(&img, 15, last - 5)));
    // Sotto i 508 cm niente UserUnit.
    let short = NestSheet {
        width: w,
        height: 5000.0,
        pieces: vec![piece(0.0)],
        lines: Vec::new(),
    };
    let out = nest_document(&[&file], &[short], None).unwrap();
    let pdf = Pdf::new(out.to_bytes().unwrap()).unwrap();
    assert!(pdf.pages()[0].raw().get::<f64>(b"UserUnit").is_none());
}

#[test]
fn ogni_copia_porta_solo_i_suoi_tracciati() {
    // Tre quadrati rossi, ognuno con la sua fustella nera, sulla stessa pagina: tre sagome. Ogni
    // copia ritagliata deve contenere il suo quadrato e la sua fustella, non quelli delle altre
    // (il RIP vede anche quello che il ritaglio nasconde). In più un quadrato verde che il suo
    // ritaglio, vicino al terzo quadrato, nasconde del tutto: non deve arrivare in nessuna copia.
    let content = leak(
        "1 0 0 rg 10 10 80 80 re f 110 10 80 80 re f 210 10 80 80 re f \
         0 0 0 1 K 1 w 10 10 80 80 re S 110 10 80 80 re S 210 10 80 80 re S \
         q 291 91 4 4 re W n 0 1 0 rg 0 0 50 50 re f Q"
            .to_string(),
    );
    let file = PdfFile::from_bytes(pdf(&[page([0.0, 0.0, 300.0, 100.0], 0, content)])).unwrap();
    let scan = file.scan_page(0).unwrap();
    assert_eq!(scan.paths.len(), 6);
    assert_eq!(scan.unseen.len(), 1);
    let die: Vec<PathId> = scan
        .paths
        .iter()
        .filter(|p| p.line.is_some())
        .map(|p| p.id)
        .collect();
    let shape = die_shape(&scan, &die).unwrap();
    let pieces = split_shape(&shape);
    assert_eq!(pieces.len(), 3);
    // Ogni sagoma due volte, una sotto l'altra, nella stessa colonna della pagina.
    let (w, h) = (pt_to_mm(300.0), pt_to_mm(100.0));
    let mut list = Vec::new();
    for shape in &pieces {
        for row in 0..2 {
            list.push(SheetPiece {
                source: 0,
                page: 0,
                matrix: [1.0, 0.0, 0.0, 1.0, 0.0, row as f64 * h],
                clip: grow_shape(shape, 2.0),
                hide: Vec::new(),
            });
        }
    }
    let sheet = NestSheet {
        width: w,
        height: 2.0 * h,
        pieces: list,
        lines: Vec::new(),
    };
    let out = nest_document(&[&file], &[sheet], None).unwrap();
    let bytes = out.to_bytes().unwrap();
    // Sei copie, sei quadrati pieni e sei fustelle in tutto: non 36.
    let scan = out.scan_page(0).unwrap();
    assert_eq!(scan.paths.iter().filter(|p| p.fill.is_some()).count(), 6);
    assert_eq!(scan.paths.iter().filter(|p| p.line.is_some()).count(), 6);
    // Le copie della stessa sagoma usano lo stesso modulo: tre in tutto, e la pagina intera,
    // che nessuno usa, non resta nel file.
    let reread = PdfFile::from_bytes(bytes.clone()).unwrap();
    let forms = reread
        .0
        .scan_objects()
        .filter(|(_, o)| {
            matches!(&**o, pdfcraft_cos::Object::Stream(st)
                if st.dict.get(b"Subtype").and_then(pdfcraft_cos::Object::as_name) == Some(&b"Form"[..]))
        })
        .count();
    assert_eq!(forms, 3);
    // Il quadrato verde nascosto non c'è; il suo ritaglio resta solo nella copia del terzo
    // quadrato, nelle altre è vuoto.
    let mut kept = 0;
    for (_, o) in reread.0.scan_objects() {
        if let pdfcraft_cos::Object::Stream(st) = &*o {
            let text = String::from_utf8_lossy(&st.decoded().unwrap()).to_string();
            assert!(!text.contains("50 50 re"), "{text}");
            kept += usize::from(text.contains("291 91 4 4 re"));
        }
    }
    assert_eq!(kept, 1);
    let pdf = Pdf::new(bytes).unwrap();
    // A vista non cambia nulla: il centro di ogni quadrato è rosso, fra un quadrato e l'altro
    // bianco.
    let img = render(&pdf, 0);
    for cx in [50, 150, 250] {
        assert!(is_red(pixel(&img, cx, 50)));
        assert!(is_red(pixel(&img, cx, 150)));
    }
    assert!(is_white(pixel(&img, 100, 50)));
}

/// Una pagina 200 × 100 punti vuota con tre annotazioni: un timbro blu (aspetto 10 × 10 messo in
/// un riquadro 20 × 20), un commento nascosto verde e un campo a stati ("On" blu).
fn annotated_page() -> PdfFile {
    let blue = "0 0 1 rg 0 0 10 10 re f";
    let green = "0 1 0 rg 0 0 10 10 re f";
    let form = |s: &str| {
        format!(
            "<< /Type /XObject /Subtype /Form /BBox [0 0 10 10] /Length {} >>\nstream\n{s}\nendstream",
            s.len() + 1
        )
    };
    let bytes = pdf_extra(
        &[TestPage {
            media: [0.0, 0.0, 200.0, 100.0],
            trim: None,
            rotate: 0,
            content: "",
            resources: "<< >> /Annots [5 0 R 7 0 R 8 0 R]",
        }],
        &[
            "<< /Type /Annot /Subtype /Stamp /Rect [100 40 120 60] /F 4 /AP << /N 6 0 R >> >>",
            &form(blue),
            "<< /Type /Annot /Subtype /Square /Rect [20 20 40 40] /F 2 /AP << /N 9 0 R >> >>",
            "<< /Type /Annot /Subtype /Widget /Rect [150 20 170 40] /AS /On /AP << /N << /On 6 0 R /Off 9 0 R >> >> >>",
            &form(green),
        ],
    );
    PdfFile::from_bytes(bytes).unwrap()
}

/// La pagina intera su un foglio della sua misura, come fa la Stampa di Visualizza.
fn printed(file: &PdfFile) -> (Vec<u8>, u32, u32) {
    let sheet = NestSheet {
        width: pt_to_mm(200.0),
        height: pt_to_mm(100.0),
        pieces: vec![SheetPiece {
            source: 0,
            page: 0,
            matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            clip: Vec::new(),
            hide: Vec::new(),
        }],
        lines: Vec::new(),
    };
    let out = nest_document(&[file], &[sheet], None).unwrap();
    render(&Pdf::new(out.to_bytes().unwrap()).unwrap(), 0)
}

#[test]
fn timbri_e_campi_si_perdevano_in_stampa() {
    // Il difetto della segnalazione #26: la pagina copiata nel foglio porta solo il contenuto.
    let img = printed(&annotated_page());
    assert!(is_white(pixel(&img, 110, 50)));
}

#[test]
fn timbri_e_campi_vanno_in_stampa_come_in_anteprima() {
    let file = annotated_page().with_annotations_drawn().unwrap();
    let img = printed(&file);
    // Il timbro, ingrandito al suo riquadro, e il campo nello stato scelto.
    assert!(is_blue(pixel(&img, 110, 50)), "{:?}", pixel(&img, 110, 50));
    assert!(is_blue(pixel(&img, 101, 41)));
    assert!(is_white(pixel(&img, 98, 50)));
    assert!(is_blue(pixel(&img, 160, 70)));
    // Il commento nascosto resta nascosto.
    assert!(is_white(pixel(&img, 30, 70)));
    // E la pagina stessa, riletta, mostra il timbro una volta sola (niente più annotazioni).
    let again = render(&Pdf::new(file.to_bytes().unwrap()).unwrap(), 0);
    assert!(is_blue(pixel(&again, 110, 50)));
    let page = organize::pages(&file.0).unwrap()[0].obj;
    assert!(file.0.get(page).as_dict().unwrap().get(b"Annots").is_none());
}

#[test]
fn senza_annotazioni_la_pagina_resta_uguale() {
    let file = PdfFile::from_bytes(pdf(&[page([0.0, 0.0, 200.0, 100.0], 0, RED_TOP_LEFT)])).unwrap();
    let drawn = file.with_annotations_drawn().unwrap();
    assert_eq!(drawn.to_bytes().unwrap(), file.to_bytes().unwrap());
}

/// Pagina 200 × 150 punti: grafica rossa da 20 a 180 × da 20 a 130 (abbondanza di 10 punti) e
/// crocini neri sul formato finito da 30 a 170 × da 30 a 120.
const WITH_CROP_MARKS: &str = "1 0 0 rg 20 20 160 110 re f 0 0 0 1 K 0.25 w \
     30 5 m 30 15 l S 170 5 m 170 15 l S 30 135 m 30 145 l S 170 135 m 170 145 l S \
     5 30 m 15 30 l S 185 30 m 195 30 l S 5 120 m 15 120 l S 185 120 m 195 120 l S";

fn die_taglio() -> NewDie {
    NewDie {
        name: "Taglio".into(),
        cmyk: [0.0, 1.0, 0.0, 0.0],
        width: 0.5,
        overprint: true,
    }
}

#[test]
fn i_crocini_danno_il_formato_finito() {
    let e = editor(&[page([0.0, 0.0, 200.0, 150.0], 0, WITH_CROP_MARKS)]);
    let scan = e.scan_page(0).unwrap();
    let f = scan.crop_marks().expect("crocini trovati");
    let want = [30.0, 30.0, 170.0, 120.0].map(pt_to_mm);
    for (a, b) in f.iter().zip(want) {
        assert!(near(*a, b), "{f:?} invece di {want:?}");
    }
}

#[test]
fn i_crocini_in_un_unico_tracciato_e_su_pagina_ruotata() {
    // Gli stessi crocini in un tracciato solo, su una pagina girata di un quarto: il formato
    // finito si legge sulla pagina come si vede (150 × 200 punti).
    let content = "1 0 0 rg 20 20 160 110 re f 0 0 0 1 K 0.25 w \
         30 5 m 30 15 l 170 5 m 170 15 l 30 135 m 30 145 l 170 135 m 170 145 l \
         5 30 m 15 30 l 185 30 m 195 30 l 5 120 m 15 120 l 185 120 m 195 120 l S";
    let e = editor(&[page([0.0, 0.0, 200.0, 150.0], 90, content)]);
    let f = e.scan_page(0).unwrap().crop_marks().expect("crocini trovati");
    assert!(near(f[2] - f[0], pt_to_mm(90.0)), "{f:?}");
    assert!(near(f[3] - f[1], pt_to_mm(140.0)), "{f:?}");
}

#[test]
fn linee_corte_dentro_il_lavoro_non_sono_crocini() {
    // Righe corte di una tabella, dentro la grafica: nessun formato finito.
    let content = "1 0 0 rg 20 20 160 110 re f 0 0 0 1 K 0.25 w \
         40 40 m 40 50 l S 160 40 m 160 50 l S 40 100 m 50 100 l S 150 60 m 160 60 l S";
    let e = editor(&[page([0.0, 0.0, 200.0, 150.0], 0, content)]);
    assert_eq!(e.scan_page(0).unwrap().crop_marks(), None);
    // E una pagina senza linee.
    let e = editor(&[page([0.0, 0.0, 200.0, 100.0], 0, RED_TOP_LEFT)]);
    assert_eq!(e.scan_page(0).unwrap().crop_marks(), None);
}

#[test]
fn fustella_a_misura_dai_crocini_tiene_l_abbondanza() {
    let mut e = editor(&[page([0.0, 0.0, 200.0, 150.0], 0, WITH_CROP_MARKS)]);
    let before = e.pages()[0].size;
    let f = e.scan_page(0).unwrap().crop_marks().unwrap();
    e.add_die_rect(0, f, 0.0, &die_taglio(), false).unwrap();
    // La pagina non cambia: stessa misura, niente TrimBox.
    let after = e.pages()[0].size;
    assert!(near(before.w, after.w) && near(before.h, after.h));
    let scan = e.scan_page(0).unwrap();
    assert_eq!(scan.trim, None);
    let die: Vec<_> = scan
        .paths
        .iter()
        .filter(
            |p| matches!(&p.line, Some(l) if matches!(&l.ink, Ink::Spot { name, .. } if name == "Taglio")),
        )
        .collect();
    assert_eq!(die.len(), 1);
    assert!(die[0].closed());
    for (a, b) in die[0].bounds.iter().zip(f) {
        assert!(near(*a, b), "{:?} invece di {f:?}", die[0].bounds);
    }
    // L'abbondanza rossa c'è ancora fuori dalla fustella.
    let img = render(&reread(&e), 0);
    assert!(is_red(pixel(&img, 24, 75)), "{:?}", pixel(&img, 24, 75));
    assert!(is_red(pixel(&img, 100, 125)));
    // Si annulla in un passo.
    assert!(e.undo());
    assert!(
        e.scan_page(0)
            .unwrap()
            .paths
            .iter()
            .all(|p| p.line.as_ref().is_none_or(|l| !matches!(l.ink, Ink::Spot { .. })))
    );
}

#[test]
fn fustella_a_misura_scrive_il_trimbox_se_chiesto() {
    let mut e = editor(&[page([0.0, 0.0, 200.0, 150.0], 0, WITH_CROP_MARKS)]);
    let f = e.scan_page(0).unwrap().crop_marks().unwrap();
    e.add_die_rect(0, f, 3.0, &die_taglio(), true).unwrap();
    let scan = e.scan_page(0).unwrap();
    let trim = scan.trim.expect("TrimBox scritto");
    for (a, b) in trim.iter().zip(f) {
        assert!(near(*a, b), "{trim:?}");
    }
    // Un solo passo da annullare per fustella e TrimBox.
    assert!(e.undo());
    assert_eq!(e.scan_page(0).unwrap().trim, None);
}

#[test]
fn fustella_a_misura_non_valida() {
    let mut e = editor(&[page([0.0, 0.0, 200.0, 150.0], 0, WITH_CROP_MARKS)]);
    assert!(
        e.add_die_rect(0, [10.0, 10.0, 10.5, 50.0], 0.0, &die_taglio(), false)
            .is_err()
    );
    assert!(
        e.add_die_rect(0, [f64::NAN, 10.0, 50.0, 50.0], 0.0, &die_taglio(), false)
            .is_err()
    );
    assert!(!e.undo());
}

#[test]
fn rettangolo_con_angoli_arrotondati() {
    let r = [10.0, 20.0, 110.0, 70.0];
    assert_eq!(rounded_rect(r, 0.0).len(), 4);
    let round = rounded_rect(r, 5.0);
    assert!(round.len() > 32);
    // Tutti i punti dentro il rettangolo e sui suoi lati; nessun punto nell'angolo vivo.
    for p in &round {
        assert!(p[0] >= r[0] - 1e-9 && p[0] <= r[2] + 1e-9 && p[1] >= r[1] - 1e-9 && p[1] <= r[3] + 1e-9);
        assert!((p[0] - r[0]).hypot(p[1] - r[1]) > 1.0);
    }
    // Il raggio non supera metà del lato corto: diventa una pillola.
    let pill = rounded_rect(r, 1000.0);
    let top = pill.iter().map(|p| p[1]).fold(f64::MAX, f64::min);
    assert!((top - r[1]).abs() < 1e-6);
    assert!(rounded_rect([0.0, 0.0, -1.0, 5.0], 2.0).is_empty());
}

#[test]
fn fustella_a_misura_su_piu_pagine_in_un_passo() {
    let mut e = editor(&[
        page([0.0, 0.0, 200.0, 150.0], 0, WITH_CROP_MARKS),
        page([0.0, 0.0, 200.0, 150.0], 0, WITH_CROP_MARKS),
        page([0.0, 0.0, 200.0, 100.0], 0, RED_TOP_LEFT),
    ]);
    let f = e.scan_page(0).unwrap().crop_marks().unwrap();
    e.add_die_rects(&[(0, f), (1, f)], 2.0, &die_taglio(), false)
        .unwrap();
    let spot = |p: &PathInfo| matches!(&p.line, Some(l) if matches!(l.ink, Ink::Spot { .. }));
    for page in [0, 1] {
        assert_eq!(
            e.scan_page(page)
                .unwrap()
                .paths
                .iter()
                .filter(|p| spot(p))
                .count(),
            1
        );
    }
    assert!(!e.scan_page(2).unwrap().paths.iter().any(spot));
    assert!(e.undo());
    assert!(!e.scan_page(1).unwrap().paths.iter().any(spot));
    assert!(e.add_die_rects(&[], 0.0, &die_taglio(), false).is_err());
}

#[test]
fn fustella_a_misura_senza_sovrastampa() {
    let mut e = editor(&[page([0.0, 0.0, 200.0, 150.0], 0, WITH_CROP_MARKS)]);
    let f = e.scan_page(0).unwrap().crop_marks().unwrap();
    let die = NewDie {
        overprint: false,
        ..die_taglio()
    };
    e.add_die_rect(0, f, 0.0, &die, false).unwrap();
    let scan = e.scan_page(0).unwrap();
    let line = scan
        .paths
        .iter()
        .find_map(|p| p.line.as_ref().filter(|l| matches!(l.ink, Ink::Spot { .. })))
        .unwrap();
    assert!(!line.overprint);
}
