//! La fustella a misura: un rettangolo in tinta piatta esattamente sul formato finito (TrimBox,
//! crocini…), su una o più pagine, senza toccare l'abbondanza (ADR 0043). La stessa scheda sta in
//! Modifica PDF › Tracciati e in Visualizza.

use egui::{Pos2, Rect, Stroke, vec2};
use winfiles_geom::{Unit, format_number};
use winfiles_pdf_edit::{NewDie, PageScan};

use super::tracciati::{Finish, InkName, Role, card_frame, check, cmyk_rgb, colour_wheel, remember, rgb32};
use crate::theme::{Tokens, semibold};

/// Il nome di partenza della tinta (Michel, 2026-11-30).
pub const DEFAULT_NAME: &str = "Fustella";

/// Le scelte della scheda.
#[derive(Clone, Debug)]
pub struct RectDie {
    /// Il formato finito scelto a mano (altrimenti il primo che si trova).
    pub choice: Option<Finish>,
    /// Il nome della tinta piatta.
    pub name: String,
    /// Il colore con cui la tinta si vede (C, M, Y, K da 0 a 1), e tinta e saturazione della ruota.
    pub cmyk: [f64; 4],
    hue: f64,
    sat: f64,
    /// Spessore della linea in mm.
    pub width: f64,
    /// Raggio degli angoli in mm (0: angoli vivi).
    pub radius: f64,
    /// La linea in sovrastampa (spenta di partenza, scelta di Michel).
    pub overprint: bool,
    /// Scrive anche il formato finito come TrimBox.
    pub write_trim: bool,
    /// Il rettangolo da mostrare sulla pagina mentre il puntatore è sul pulsante.
    pub hover: Option<[f64; 4]>,
}

impl Default for RectDie {
    fn default() -> Self {
        Self {
            choice: None,
            name: DEFAULT_NAME.into(),
            cmyk: [0.0, 1.0, 0.0, 0.0],
            hue: 0.0,
            sat: 0.0,
            width: 0.5,
            radius: 0.0,
            overprint: false,
            write_trim: false,
            hover: None,
        }
    }
}

/// Dove sta la scheda: su quante pagine si crea (per il pulsante), se la pagina ha già una
/// fustella, il testo del pulsante.
#[derive(Clone, Copy, Debug)]
pub struct Place<'a> {
    pub pages: usize,
    pub has_die: bool,
    pub button: &'a str,
}

/// Cosa chiede la scheda: il formato finito della pagina che si vede e da dove viene.
#[derive(Clone, Copy, Debug)]
pub struct Go {
    pub finished: [f64; 4],
    pub from: Finish,
}

impl RectDie {
    /// La tinta da disegnare.
    pub fn new_die(&self) -> NewDie {
        NewDie {
            name: self.name.trim().to_string(),
            cmyk: self.cmyk,
            width: self.width,
            overprint: self.overprint,
        }
    }

    /// Ricorda il nome fra le tinte di taglio, perché il controllo la riconosca come fustella.
    pub fn remember(&self, inks: &mut Vec<InkName>) {
        let name = self.name.trim();
        let role = match super::tracciati::role_of(inks, name) {
            Role::Other => Role::Cut,
            r => r,
        };
        remember(inks, name, role, self.cmyk);
    }

    /// Il formato finito proposto fra `sources`: quello scelto, o il primo.
    pub fn pick(&self, sources: &[([f64; 4], Finish)]) -> Option<([f64; 4], Finish)> {
        let auto = sources.first().copied()?;
        Some(
            self.choice
                .and_then(|f| sources.iter().find(|(_, s)| *s == f).copied())
                .unwrap_or(auto),
        )
    }

    /// La scheda. `pages` sono le pagine su cui si crea (per il testo del pulsante), `has_die`
    /// se la pagina ha già una fustella, `button` il testo del pulsante.
    pub fn card(
        &mut self,
        ui: &mut egui::Ui,
        sources: &[([f64; 4], Finish)],
        unit: Unit,
        place: Place<'_>,
        mut extra: Option<&mut dyn FnMut(&mut egui::Ui) -> bool>,
    ) -> Option<Go> {
        let t = Tokens::get(ui.ctx());
        let Place {
            pages,
            has_die,
            button,
        } = place;
        let (finished, from) = self.pick(sources)?;
        let mut go = None;
        let mut hovered = false;
        let size = |r: [f64; 4]| {
            winfiles_geom::format_size(winfiles_geom::Size::new(r[2] - r[0], r[3] - r[1]), unit)
        };
        card_frame(ui, |ui| {
            ui.label(
                egui::RichText::new("Fustella a misura")
                    .font(semibold(13.0))
                    .color(t.text_strong),
            );
            ui.add(
                egui::Label::new(
                    egui::RichText::new(
                        "Un rettangolo in tinta piatta esattamente sul formato finito. La pagina, \
                         l'abbondanza e i crocini restano come sono.",
                    )
                    .size(12.0)
                    .color(t.text_dim),
                )
                .wrap(),
            );
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Formato finito").color(t.text_dim));
            egui::ComboBox::from_id_salt("fustella-misura-finito")
                .icon(crate::fluent::combo_icon)
                .selected_text(format!("{} · {}", size(finished), from.origin()))
                .width(ui.available_width() - 8.0)
                .truncate()
                .show_ui(ui, |ui| {
                    for (r, f) in sources {
                        if ui
                            .selectable_label(*f == from, format!("{}: {}", f.label(), size(*r)))
                            .clicked()
                        {
                            self.choice = Some(*f);
                        }
                    }
                })
                .response
                .on_hover_text("Dove passa la fustella: il TrimBox del PDF, i crocini, o un altro riquadro");
            if from == Finish::Page {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(
                            "Niente TrimBox né crocini: la fustella va sul bordo della pagina.",
                        )
                        .size(12.0)
                        .color(t.warning),
                    )
                    .wrap(),
                );
            }
            ui.add_space(6.0);
            let label = |ui: &mut egui::Ui, text: &str| {
                ui.allocate_ui_with_layout(
                    vec2(64.0, 20.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(64.0);
                        ui.label(egui::RichText::new(text).color(t.text_dim));
                    },
                );
            };
            let mm_field = |ui: &mut egui::Ui, v: &mut f64, max: f64, decimals: usize| {
                crate::fluent::number(
                    ui,
                    90.0,
                    egui::DragValue::new(v)
                        .range(0.0..=max)
                        .speed(0.05)
                        .custom_formatter(move |v, _| format!("{} mm", format_number(v, decimals, true)))
                        .custom_parser(|text| {
                            let clean = text.trim().trim_end_matches("mm").trim().replace(',', ".");
                            clean.parse::<f64>().ok()
                        }),
                )
            };
            ui.horizontal(|ui| {
                label(ui, "Nome");
                let edit = egui::TextEdit::singleline(&mut self.name)
                    .hint_text("Nome della tinta")
                    .desired_width((ui.available_width() - 8.0).max(60.0));
                crate::fluent::text_field(ui, edit)
                    .on_hover_text("Il nome della tinta piatta della fustella, come lo vuole il RIP");
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                label(ui, "Spessore");
                mm_field(ui, &mut self.width, 5.0, 2);
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                label(ui, "Angoli");
                mm_field(ui, &mut self.radius, 500.0, 1)
                    .on_hover_text("Il raggio degli angoli arrotondati; 0 per gli angoli vivi");
            });
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Colore").color(t.text_dim))
                .on_hover_text("Il RIP usa la tinta per nome; questo è il colore con cui si vede");
            colour_wheel(
                ui,
                "fustella-misura",
                &mut self.cmyk,
                &mut self.hue,
                &mut self.sat,
            );
            ui.add_space(6.0);
            ui.add(crate::fluent::checkbox(&mut self.overprint, "Sovrastampa"))
                .on_hover_text("La linea della fustella stampa sopra la grafica invece di bucarla");
            if from != Finish::Trim {
                ui.add(crate::fluent::checkbox(
                    &mut self.write_trim,
                    "Scrivi anche il TrimBox",
                ))
                .on_hover_text(
                    "Il formato finito diventa il TrimBox e la pagina il BleedBox. Attenzione: \
                         un RIP impostato per tagliare al TrimBox poi non stampa l'abbondanza",
                );
            }
            if has_die {
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new("La pagina ha già una fustella: se ne aggiunge un'altra.")
                            .size(12.0)
                            .color(t.warning),
                    )
                    .wrap(),
                );
            }
            ui.add_space(8.0);
            // Altre scelte prima del pulsante (in Visualizza: quali pagine); false se non valide.
            let extra_ok = match extra.as_mut() {
                Some(f) => {
                    let ok = f(ui);
                    ui.add_space(8.0);
                    ok
                }
                None => true,
            };
            let ok = !self.name.trim().is_empty() && extra_ok;
            let text = if pages > 1 && from != Finish::Selection {
                format!("{button} su {pages} pagine")
            } else {
                button.to_string()
            };
            let btn = egui::Button::new(egui::RichText::new(text).font(semibold(13.5)).color(if ok {
                t.on_primary
            } else {
                t.text_disabled
            }))
            .fill(if ok { t.primary } else { t.button })
            .min_size(vec2(ui.available_width(), 32.0));
            let mut hover = format!(
                "Disegna sopra la pagina la fustella «{}» di {}, linea da {} mm",
                self.name.trim(),
                size(finished),
                format_number(self.width, 2, true)
            );
            if pages > 1 && from != Finish::Selection {
                hover.push_str(&format!(
                    ". Sulle altre pagine la misura si prende allo stesso modo ({}).",
                    from.origin()
                ));
            }
            let resp = ui
                .add_enabled(ok, btn)
                .on_hover_text(hover)
                .on_disabled_hover_text("Scrivi il nome della tinta e scegli le pagine");
            hovered = resp.hovered();
            if resp.clicked() {
                go = Some(Go { finished, from });
            }
        });
        self.hover = hovered.then_some(finished);
        go
    }

    /// Disegna sulla pagina la fustella che si sta per creare (`to_screen`: mm → schermo).
    pub fn paint(&self, ui: &egui::Ui, clip: Rect, to_screen: impl Fn([f64; 2]) -> Pos2) {
        let Some(r) = self.hover else {
            return;
        };
        let pts: Vec<Pos2> = winfiles_pdf_edit::rounded_rect(r, self.radius)
            .into_iter()
            .map(to_screen)
            .collect();
        let painter = ui.painter().with_clip_rect(clip);
        painter.add(egui::Shape::closed_line(
            pts.clone(),
            Stroke::new(4.0, egui::Color32::WHITE),
        ));
        painter.add(egui::Shape::closed_line(
            pts,
            Stroke::new(2.0, rgb32(cmyk_rgb(self.cmyk))),
        ));
    }
}

/// Dove va la fustella su ogni pagina di `pages`: il formato finito preso come su quella che si
/// vede (`go.from`). Con i tracciati scelti vale solo la pagina `current`. Restituisce i rettangoli
/// e le pagine senza quel formato finito (lasciate senza fustella).
pub fn plan(
    go: Go,
    current: usize,
    pages: &[usize],
    inks: &[InkName],
    mut scan: impl FnMut(usize) -> Option<PageScan>,
) -> (Vec<(usize, [f64; 4])>, Vec<usize>) {
    if go.from == Finish::Selection || pages.is_empty() || pages == [current] {
        return (vec![(current, go.finished)], Vec::new());
    }
    let mut done = Vec::new();
    let mut skipped = Vec::new();
    for &p in pages {
        if p == current {
            done.push((p, go.finished));
            continue;
        }
        let found = scan(p).and_then(|s| {
            check(&s, inks)
                .sources
                .into_iter()
                .find(|(_, f)| *f == go.from)
                .map(|(r, _)| r)
        });
        match found {
            Some(r) => done.push((p, r)),
            None => skipped.push(p),
        }
    }
    (done, skipped)
}

/// Il messaggio dopo la creazione: "Fustella «Fustella» creata su 3 pagine…".
pub fn done_text(name: &str, done: usize, skipped: &[usize], from: Finish, trim: bool) -> String {
    let mut msg = if done == 1 {
        format!("Fustella «{}» creata", name.trim())
    } else {
        format!("Fustella «{}» creata su {done} pagine", name.trim())
    };
    if trim {
        msg.push_str(", formato finito scritto nel PDF");
    }
    if !skipped.is_empty() {
        let list: Vec<String> = skipped.iter().take(8).map(|p| (p + 1).to_string()).collect();
        let more = if skipped.len() > 8 { "…" } else { "" };
        msg.push_str(&format!(
            "; niente formato finito {} a pagina {}{more}: lasciata senza",
            from.origin(),
            list.join(", ")
        ));
    }
    msg
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una pagina 200 × 150 punti con un rettangolo rosso, e `extra` nel dizionario della pagina.
    fn scan_of(extra: &str) -> PageScan {
        let content = "1 0 0 rg 20 20 160 110 re f";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 150]{extra} /Contents 4 0 R /Resources << >> >>"
            ),
            format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len() + 1
            ),
        ];
        let mut out = b"%PDF-1.7\n".to_vec();
        let mut offsets = Vec::new();
        for (i, o) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).bytes());
        }
        let xref = out.len();
        out.extend(b"xref\n0 5\n0000000000 65535 f \n");
        for off in offsets {
            out.extend(format!("{off:010} 00000 n \n").bytes());
        }
        out.extend(format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").bytes());
        winfiles_pdf_edit::PdfFile::from_bytes(out)
            .unwrap()
            .scan_page(0)
            .unwrap()
    }

    #[test]
    fn il_messaggio_dice_pagine_e_pagine_saltate() {
        assert_eq!(
            done_text("Fustella", 1, &[], Finish::Trim, false),
            "Fustella «Fustella» creata"
        );
        assert_eq!(
            done_text(" Taglio ", 3, &[3, 6], Finish::Marks, true),
            "Fustella «Taglio» creata su 3 pagine, formato finito scritto nel PDF; niente formato \
             finito dai crocini a pagina 4, 7: lasciata senza"
        );
    }

    #[test]
    fn di_partenza_fustella_senza_sovrastampa() {
        let d = RectDie::default();
        assert_eq!(d.new_die().name, "Fustella");
        assert!(!d.new_die().overprint);
    }

    #[test]
    fn la_selezione_vale_solo_per_la_pagina_che_si_vede() {
        let go = Go {
            finished: [1.0, 2.0, 30.0, 40.0],
            from: Finish::Selection,
        };
        let (done, skipped) = plan(go, 2, &[0, 1, 2], &[], |_| None);
        assert_eq!(done, vec![(2, [1.0, 2.0, 30.0, 40.0])]);
        assert!(skipped.is_empty());
    }

    #[test]
    fn una_pagina_sola_diversa_da_quella_che_si_vede_si_legge() {
        let go = Go {
            finished: [1.0, 2.0, 30.0, 40.0],
            from: Finish::Trim,
        };
        let trim = scan_of(" /TrimBox [10 10 190 140]");
        let (done, skipped) = plan(go, 0, &[2], &[], |_| Some(trim.clone()));
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].0, 2);
        assert!((done[0].1[0] - winfiles_geom::pt_to_mm(10.0)).abs() < 0.05);
        assert!(skipped.is_empty());
    }

    #[test]
    fn le_pagine_senza_quel_formato_si_saltano() {
        let go = Go {
            finished: [1.0, 2.0, 30.0, 40.0],
            from: Finish::Trim,
        };
        let trim = scan_of(" /TrimBox [10 10 190 140]");
        let plain = scan_of("");
        let (done, skipped) = plan(go, 0, &[0, 1, 2], &[], |p| {
            Some(if p == 1 { trim.clone() } else { plain.clone() })
        });
        assert_eq!(done.len(), 2);
        assert_eq!(done[0], (0, [1.0, 2.0, 30.0, 40.0]));
        assert_eq!(done[1].0, 1);
        assert!(
            (done[1].1[0] - winfiles_geom::pt_to_mm(10.0)).abs() < 0.05,
            "{done:?}"
        );
        assert_eq!(skipped, vec![2]);
    }
}
