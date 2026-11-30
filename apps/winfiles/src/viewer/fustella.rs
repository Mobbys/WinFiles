//! La fustella a misura in Visualizza: la stessa scheda di Modifica PDF › Tracciati, su tutte le
//! pagine del PDF, salvata in un file nuovo (o sopra, se lo si sceglie) e riaperta (ADR 0043).

use std::path::{Path, PathBuf};

use winfiles_geom::Unit;
use winfiles_pdf_edit::Editor;

use super::print::{PagesMode, parse_pages};
use super::{ViewKind, ViewerModule};
use crate::pdf::misura;
use crate::pdf::tracciati::check;
use crate::theme::Tokens;

/// Il nome proposto per il PDF con la fustella: "biglietto fustella.pdf" accanto all'originale.
pub(super) fn suggested_name(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    format!("{stem} fustella.pdf")
}

/// Crea la fustella su tutte le pagine di `source` e salva in `target`. Restituisce il messaggio.
pub(super) fn make(
    source: &Path,
    target: &Path,
    go: misura::Go,
    current: usize,
    pages: &[usize],
    rect: &misura::RectDie,
    inks: &[crate::pdf::tracciati::InkName],
) -> Result<String, String> {
    let mut e = Editor::open(source).map_err(|e| e.to_string())?;
    let count = e.page_count();
    if pages.iter().any(|p| *p >= count) {
        return Err("pagina fuori dal file".into());
    }
    let (done, skipped) = misura::plan(go, current, pages, inks, |p| e.scan_page(p).ok());
    let trim = rect.write_trim && go.from != crate::pdf::tracciati::Finish::Trim;
    let die = rect.new_die();
    e.add_die_rects(&done, rect.radius, &die, trim)
        .map_err(|e| e.to_string())?;
    e.save(target).map_err(|e| e.to_string())?;
    Ok(misura::done_text(&die.name, done.len(), &skipped, go.from, trim))
}

/// Le pagine scelte (da 0): questa, tutte, o quelle scritte ("2-6, 8").
fn chosen_pages(mode: PagesMode, range: &str, current: usize, count: usize) -> Result<Vec<usize>, String> {
    match mode {
        PagesMode::Current => Ok(vec![current]),
        PagesMode::All => Ok((0..count).collect()),
        PagesMode::Range => parse_pages(range, count),
    }
}

/// La scelta delle pagine, come nella Stampa: restituisce se è valida.
fn pages_choice(
    ui: &mut egui::Ui,
    mode: &mut PagesMode,
    range: &mut String,
    current: usize,
    count: usize,
) -> bool {
    let t = Tokens::get(ui.ctx());
    ui.label(egui::RichText::new("Pagine").color(t.text_dim));
    ui.horizontal_wrapped(|ui| {
        if crate::fluent::radio(ui, *mode == PagesMode::Current, format!("Pagina {}", current + 1)).clicked()
        {
            *mode = PagesMode::Current;
        }
        if crate::fluent::radio(ui, *mode == PagesMode::All, format!("Tutte ({count})")).clicked() {
            *mode = PagesMode::All;
        }
    });
    ui.horizontal(|ui| {
        if crate::fluent::radio(ui, *mode == PagesMode::Range, "Solo").clicked() {
            *mode = PagesMode::Range;
        }
        let field = crate::fluent::text_field(
            ui,
            egui::TextEdit::singleline(range)
                .hint_text("es. 2-6, 8")
                .vertical_align(egui::Align::Center)
                .desired_width(120.0),
        )
        .on_hover_text("Pagine e intervalli separati da virgole: 2-6 oppure 2, 5, 8 oppure 3-");
        if field.gained_focus() || field.changed() {
            *mode = PagesMode::Range;
        }
    });
    match chosen_pages(*mode, range, current, count) {
        Ok(list) => {
            if *mode == PagesMode::Range {
                ui.label(
                    egui::RichText::new(format!(
                        "{} {} su {count}",
                        list.len(),
                        if list.len() == 1 { "pagina" } else { "pagine" }
                    ))
                    .size(12.5)
                    .color(t.text_dim),
                );
            }
            true
        }
        Err(e) => {
            ui.label(egui::RichText::new(e).size(12.5).color(t.warning));
            false
        }
    }
}

impl ViewerModule {
    /// La scheda "Fustella" del pannello a destra (solo i PDF).
    pub(super) fn die_panel(&mut self, ui: &mut egui::Ui, unit: Unit) {
        let t = Tokens::get(ui.ctx());
        let Some(d) = self.docs.get_mut(self.current) else {
            return;
        };
        if d.kind != ViewKind::Pdf {
            ui.label(egui::RichText::new("La fustella a misura si crea sui PDF.").color(t.text_dim));
            return;
        }
        let page = d.page;
        let pages = d.page_count();
        if let Some(r) = &mut d.renderer {
            r.want_scan(page);
        }
        let scan = match d.renderer.as_ref().and_then(|r| r.scans.get(&page)) {
            Some(Ok(s)) => s.clone(),
            Some(Err(e)) => {
                ui.colored_label(t.error, format!("Pagina non leggibile: {e}"));
                return;
            }
            None => {
                ui.label(egui::RichText::new("Lettura della pagina…").color(t.text_dim));
                return;
            }
        };
        let source = d.path.clone();
        let c = check(&scan, &self.inks);
        let chosen = chosen_pages(self.die_pages, &self.die_range, page, pages);
        let mode = &mut self.die_pages;
        let range = &mut self.die_range;
        let mut pick = |ui: &mut egui::Ui| pages_choice(ui, mode, range, page, pages);
        let go = self.die.card(
            ui,
            &c.sources,
            unit,
            misura::Place {
                pages: chosen.as_ref().map_or(0, Vec::len),
                has_die: !c.dies.is_empty(),
                button: "Salva con fustella",
            },
            (pages > 1).then_some(&mut pick as &mut dyn FnMut(&mut egui::Ui) -> bool),
        );
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(
                    "Il PDF con la fustella si salva come file nuovo accanto all'originale (puoi \
                     anche sceglierne un altro o sovrascriverlo), poi si apre qui.",
                )
                .size(12.0)
                .color(t.text_dim),
            )
            .wrap(),
        );
        let Some(go) = go else {
            return;
        };
        let mut dialog = rfd::FileDialog::new()
            .set_title("Salva il PDF con la fustella")
            .add_filter("PDF", &["pdf"])
            .set_file_name(suggested_name(&source));
        if let Some(dir) = source.parent() {
            dialog = dialog.set_directory(dir);
        }
        let Some(target) = dialog.save_file() else {
            return;
        };
        let chosen = chosen.unwrap_or_else(|_| vec![page]);
        self.save_with_die(&source, &target, go, page, &chosen);
    }

    fn save_with_die(
        &mut self,
        source: &Path,
        target: &PathBuf,
        go: misura::Go,
        page: usize,
        chosen: &[usize],
    ) {
        let rect = self.die.clone();
        match make(source, target, go, page, chosen, &rect, &self.inks) {
            Ok(msg) => {
                rect.remember(&mut self.inks);
                self.die.hover = None;
                if target.as_path() == source {
                    self.reload(source);
                } else {
                    self.open(std::slice::from_ref(target));
                }
                self.status = format!("{msg}: salvato in {}", super::file_name(target));
            }
            Err(e) => self.status = format!("Fustella non creata: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn il_nome_proposto_sta_accanto_all_originale() {
        assert_eq!(
            suggested_name(Path::new("/lavori/biglietto.pdf")),
            "biglietto fustella.pdf"
        );
    }

    /// Un PDF di `n` pagine 200 × 150 punti con abbondanza e crocini (formato finito 30–170 ×
    /// 30–120 punti).
    fn pdf_with_marks(n: usize) -> Vec<u8> {
        let content = "1 0 0 rg 20 20 160 110 re f 0 0 0 1 K 0.25 w \
             30 5 m 30 15 l S 170 5 m 170 15 l S 30 135 m 30 145 l S 170 135 m 170 145 l S \
             5 30 m 15 30 l S 185 30 m 195 30 l S 5 120 m 15 120 l S 185 120 m 195 120 l S";
        let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 3 + 2 * i)).collect();
        let mut objects = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")),
        ];
        for i in 0..n {
            objects.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 150] /Contents {} 0 R /Resources << >> >>",
                4 + 2 * i
            ));
            objects.push(format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len() + 1
            ));
        }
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

    #[test]
    fn salva_la_fustella_su_tutte_le_pagine_in_un_file_nuovo() {
        let dir = std::env::temp_dir().join(format!("winfiles-visualizza-fustella-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("biglietto.pdf");
        let target = dir.join(suggested_name(&source));
        std::fs::write(&source, pdf_with_marks(3)).unwrap();
        let first = Editor::open(&source).unwrap().scan_page(0).unwrap();
        let c = check(&first, &[]);
        let (finished, from) = c.sources[0];
        assert_eq!(from, crate::pdf::tracciati::Finish::Marks);
        let rect = misura::RectDie::default();
        let msg = make(
            &source,
            &target,
            misura::Go { finished, from },
            0,
            &[0, 1, 2],
            &rect,
            &[],
        )
        .unwrap();
        assert!(msg.contains("su 3 pagine"), "{msg}");
        let out = Editor::open(&target).unwrap();
        for p in 0..3 {
            let scan = out.scan_page(p).unwrap();
            let die: Vec<_> = scan
                .paths
                .iter()
                .filter_map(|q| q.line.as_ref().filter(|l| matches!(&l.ink, winfiles_pdf_edit::Ink::Spot { name, .. } if name == "Fustella")).map(|l| (q.bounds, l.overprint)))
                .collect();
            assert_eq!(die.len(), 1, "pagina {p}");
            assert!(!die[0].1, "senza sovrastampa");
            assert!((die[0].0[0] - finished[0]).abs() < 0.05);
        }
        // L'originale non cambia.
        assert_eq!(std::fs::read(&source).unwrap(), pdf_with_marks(3));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn solo_le_pagine_scelte_hanno_la_fustella() {
        let dir =
            std::env::temp_dir().join(format!("winfiles-visualizza-fustella-una-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("tre.pdf");
        let target = dir.join("tre fustella.pdf");
        std::fs::write(&source, pdf_with_marks(3)).unwrap();
        let c = check(&Editor::open(&source).unwrap().scan_page(0).unwrap(), &[]);
        let (finished, from) = c.sources[0];
        let rect = misura::RectDie::default();
        // Si guarda la pagina 1 ma si sceglie solo la 2.
        let chosen = chosen_pages(PagesMode::Range, "2", 0, 3).unwrap();
        let msg = make(
            &source,
            &target,
            misura::Go { finished, from },
            0,
            &chosen,
            &rect,
            &[],
        )
        .unwrap();
        assert_eq!(msg, "Fustella «Fustella» creata");
        let out = Editor::open(&target).unwrap();
        let has = |p: usize| {
            out.scan_page(p).unwrap().paths.iter().any(|q| {
                q.line
                    .as_ref()
                    .is_some_and(|l| matches!(l.ink, winfiles_pdf_edit::Ink::Spot { .. }))
            })
        };
        assert!(!has(0));
        assert!(has(1));
        assert!(!has(2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_scelta_delle_pagine() {
        assert_eq!(chosen_pages(PagesMode::Current, "", 4, 9), Ok(vec![4]));
        assert_eq!(chosen_pages(PagesMode::All, "", 0, 3), Ok(vec![0, 1, 2]));
        assert_eq!(chosen_pages(PagesMode::Range, "2-3", 0, 5), Ok(vec![1, 2]));
        assert!(chosen_pages(PagesMode::Range, "9", 0, 5).is_err());
    }
}
