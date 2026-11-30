//! Il formato finito letto dai crocini, e la fustella rettangolare a misura (ADR 0043).
//!
//! Un PDF con abbondanza e crocini (segni di taglio) dice il formato finito con le linee corte
//! fuori dal lavoro: quelle verticali stanno sopra e sotto, sulla x dei lati sinistro e destro;
//! quelle orizzontali a sinistra e a destra, sulla y dei lati alto e basso.

use crate::paths::PageScan;

/// Lunghezza di un crocino, in mm: tra questi due valori.
const MARK_MIN: f64 = 2.0;
const MARK_MAX: f64 = 25.0;
/// Quanto può scostarsi dalla verticale o dall'orizzontale, in mm.
const MARK_SKEW: f64 = 0.05;
/// Crocini dello stesso lato: la stessa x (o y) entro questa distanza, in mm.
const SAME_LINE: f64 = 0.15;
/// Un crocino non entra nel formato finito più di così, in mm.
const INSIDE_TOLERANCE: f64 = 0.3;
/// Raggio più grande di un angolo arrotondato, in mm.
const MAX_RADIUS: f64 = 1000.0;

/// Un segmento corto diritto: la sua posizione (x se verticale, y se orizzontale) e da dove a
/// dove va nell'altro verso.
#[derive(Clone, Copy, Debug)]
struct Mark {
    at: f64,
    from: f64,
    to: f64,
}

/// Le posizioni che si ripetono, con quante volte: gruppi di valori entro `SAME_LINE`.
fn lines(marks: &[Mark]) -> Vec<(f64, usize)> {
    let mut at: Vec<f64> = marks.iter().map(|m| m.at).collect();
    at.sort_by(f64::total_cmp);
    let mut out: Vec<(f64, usize)> = Vec::new();
    for v in at {
        match out.last_mut() {
            Some((first, n)) if v - *first <= SAME_LINE => *n += 1,
            _ => out.push((v, 1)),
        }
    }
    out
}

/// I crocini su una linea stanno tutti fuori dall'intervallo `lo`–`hi` (nell'altro verso).
fn outside(marks: &[Mark], at: f64, lo: f64, hi: f64) -> bool {
    marks
        .iter()
        .filter(|m| (m.at - at).abs() <= SAME_LINE)
        .all(|m| m.to <= lo + INSIDE_TOLERANCE || m.from >= hi - INSIDE_TOLERANCE)
}

impl PageScan {
    /// Il formato finito indicato dai crocini (mm della pagina come si vede: sinistra, alto,
    /// destra, basso), se la pagina ne ha. Servono le linee di tutti e quattro i lati, e ogni
    /// crocino deve stare fuori dal formato che indica.
    pub fn crop_marks(&self) -> Option<[f64; 4]> {
        let mut vertical = Vec::new();
        let mut horizontal = Vec::new();
        for p in &self.paths {
            if p.fill.is_some() || p.line.is_none() || p.clips {
                continue;
            }
            for part in &p.parts {
                let (Some(a), Some(b)) = (part.points.first(), part.points.last()) else {
                    continue;
                };
                if part.closed || part.points.len() > 3 {
                    continue;
                }
                let (dx, dy) = ((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
                if dx <= MARK_SKEW && (MARK_MIN..=MARK_MAX).contains(&dy) {
                    vertical.push(Mark {
                        at: (a[0] + b[0]) / 2.0,
                        from: a[1].min(b[1]),
                        to: a[1].max(b[1]),
                    });
                } else if dy <= MARK_SKEW && (MARK_MIN..=MARK_MAX).contains(&dx) {
                    horizontal.push(Mark {
                        at: (a[1] + b[1]) / 2.0,
                        from: a[0].min(b[0]),
                        to: a[0].max(b[0]),
                    });
                }
            }
        }
        if vertical.len() + horizontal.len() < 4 {
            return None;
        }
        let xs = lines(&vertical);
        let ys = lines(&horizontal);
        let (left, right) = (xs.first()?.0, xs.last()?.0);
        let (top, bottom) = (ys.first()?.0, ys.last()?.0);
        if right - left < 1.0 || bottom - top < 1.0 {
            return None;
        }
        // I crocini verticali stanno sopra o sotto il lavoro, quelli orizzontali ai lati: una
        // linea corta dentro il lavoro (un disegno) non è un crocino.
        let ok = outside(&vertical, left, top, bottom)
            && outside(&vertical, right, top, bottom)
            && outside(&horizontal, top, left, right)
            && outside(&horizontal, bottom, left, right);
        ok.then_some([left, top, right, bottom])
    }
}

/// Il contorno chiuso del rettangolo `r` (mm: sinistra, alto, destra, basso) con gli angoli
/// arrotondati di `radius` mm (0: angoli vivi), in senso orario sulla pagina come si vede. Gli
/// archi sono spezzate fitte: si scostano dal cerchio vero meno di un millesimo di millimetro.
pub fn rounded_rect(r: [f64; 4], radius: f64) -> Vec<[f64; 2]> {
    let (w, h) = (r[2] - r[0], r[3] - r[1]);
    if !(w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 {
        return Vec::new();
    }
    let radius = if radius.is_finite() {
        radius.clamp(0.0, MAX_RADIUS).min(w / 2.0).min(h / 2.0)
    } else {
        0.0
    };
    if radius < 0.01 {
        return vec![[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]];
    }
    // Tratti per un quarto di cerchio: lo scarto dalla curva è r (1 − cos(θ/2)) < 0,001 mm.
    let steps = {
        let mut n = 8_u32;
        while n < 256 {
            let half = std::f64::consts::FRAC_PI_4 / f64::from(n);
            if radius * (1.0 - half.cos()) < 0.001 {
                break;
            }
            n = n.saturating_mul(2);
        }
        n
    };
    // Centri degli angoli e l'angolo da cui parte ogni arco (y verso il basso: in senso orario).
    let corners = [
        ([r[2] - radius, r[1] + radius], -90.0_f64),
        ([r[2] - radius, r[3] - radius], 0.0),
        ([r[0] + radius, r[3] - radius], 90.0),
        ([r[0] + radius, r[1] + radius], 180.0),
    ];
    let mut out = Vec::new();
    for (c, start) in corners {
        for i in 0..=steps {
            let a = (start + 90.0 * f64::from(i) / f64::from(steps)).to_radians();
            out.push([c[0] + radius * a.cos(), c[1] + radius * a.sin()]);
        }
    }
    out
}
