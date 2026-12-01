//! L'elenco delle stampanti, veloce anche con stampanti di rete spente (issue #32).
//!
//! `craft_print::printers()` chiede al driver di ogni stampante, una dopo l'altra, se stampa
//! fronte e retro: con una stampante di rete irraggiungibile ogni domanda può durare secondi, e la
//! finestra Stampa restava su «Cerco le stampanti…» anche 20-30 secondi. Qui i nomi arrivano
//! subito (l'elenco dello spooler non interroga le stampanti) e il fronte e retro si chiede dopo,
//! a tutte insieme, aspettando al massimo [`DUPLEX_WAIT`]: chi non risponde resta «non so», come
//! quando il driver non lo dice, e il fronte e retro si può ancora scegliere.
//!
//! L'ultimo elenco letto resta in memoria per tutta l'app, così ogni finestra Stampa parte già
//! con le stampanti e il loro fronte e retro.

use std::sync::Mutex;
use std::time::Duration;

use craft_print::Printer;

/// Quanto si aspettano le risposte sul fronte e retro, tutte insieme.
#[cfg_attr(not(windows), allow(dead_code))]
pub const DUPLEX_WAIT: Duration = Duration::from_secs(15);

/// Oltre questo numero di stampanti il fronte e retro non si chiede (un thread per stampante).
#[cfg_attr(not(windows), allow(dead_code))]
pub const MAX_ASKED: usize = 64;

/// L'ultimo elenco letto, per tutte le finestre Stampa.
static LAST: Mutex<Option<Vec<Printer>>> = Mutex::new(None);

/// L'ultimo elenco letto in questa sessione, se c'è.
pub fn last() -> Option<Vec<Printer>> {
    LAST.lock().ok().and_then(|l| l.clone())
}

/// Ricorda `list` come ultimo elenco letto.
pub fn remember(list: &[Printer]) {
    if let Ok(mut l) = LAST.lock() {
        *l = Some(list.to_vec());
    }
}

/// L'elenco dei nomi come lo mostra la finestra: senza nomi vuoti, in ordine, ognuno una volta,
/// con la predefinita segnata; il fronte e retro ancora da sapere.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn from_names(names: impl IntoIterator<Item = String>, default: Option<&str>) -> Vec<Printer> {
    let mut names: Vec<String> = names.into_iter().filter(|n| !n.trim().is_empty()).collect();
    names.sort();
    names.dedup();
    names
        .into_iter()
        .map(|name| Printer {
            default: default == Some(name.as_str()),
            name,
            two_sided: None,
        })
        .collect()
}

/// Riprende da `known` (un elenco letto prima) il fronte e retro delle stampanti che ancora non lo
/// dicono: i nomi appena letti non perdono quello che si sapeva già.
pub fn keep_known(mut list: Vec<Printer>, known: &[Printer]) -> Vec<Printer> {
    for p in list.iter_mut().filter(|p| p.two_sided.is_none()) {
        p.two_sided = known.iter().find(|k| k.name == p.name).and_then(|k| k.two_sided);
    }
    list
}

/// Scrive in `list` la risposta di una stampante sul fronte e retro; `None` non cancella quello
/// che si sapeva.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn set_two_sided(list: &mut [Printer], name: &str, two_sided: Option<bool>) {
    if two_sided.is_none() {
        return;
    }
    for p in list.iter_mut().filter(|p| p.name == name) {
        p.two_sided = two_sided;
    }
}

/// Legge le stampanti e le passa a `send` due volte: prima i soli nomi, appena ci sono, poi
/// l'elenco col fronte e retro. Gira in un thread a parte.
pub fn scan(send: impl FnMut(Vec<Printer>)) {
    #[cfg(windows)]
    {
        windows::scan(send);
    }
    #[cfg(not(windows))]
    {
        // CUPS risponde senza chiedere alle stampanti: un elenco solo.
        let mut send = send;
        send(craft_print::printers());
    }
}

#[cfg(windows)]
mod windows {
    use std::sync::mpsc::channel;
    use std::time::Instant;

    use craft_print::Printer;
    use winprint::printer::PrinterDevice;
    use winprint::ticket::PrintCapabilities;
    use winprint::ticket::document::{NS_PSK, OwnedName};

    use super::{DUPLEX_WAIT, MAX_ASKED, from_names, set_two_sided};

    /// La stampante predefinita di Windows; `None` se non c'è.
    fn default_printer() -> Option<String> {
        winsafe::GetDefaultPrinter().ok().filter(|n| !n.is_empty())
    }

    /// Se il driver stampa fronte e retro, come lo chiede craft-print quando stampa: le sue
    /// PrintCapabilities offrono un'opzione «TwoSided…». `None` se non si possono leggere.
    fn two_sided(device: &PrinterDevice) -> Option<bool> {
        let capabilities = PrintCapabilities::fetch(device).ok()?;
        let duplex = OwnedName::qualified("JobDuplexAllDocumentsContiguously", NS_PSK, Some("psk"));
        Some(capabilities.options_for_feature(duplex).any(|o| {
            o.name
                .as_ref()
                .is_some_and(|n| n.local_name.starts_with("TwoSided"))
        }))
    }

    pub(super) fn scan(mut send: impl FnMut(Vec<Printer>)) {
        let devices = PrinterDevice::all().unwrap_or_default();
        let mut list = from_names(
            devices.iter().map(|d| d.name().to_string()),
            default_printer().as_deref(),
        );
        send(list.clone());
        // Una domanda per stampante, tutte insieme: una stampante spenta non ferma le altre.
        let (tx, rx) = channel();
        let mut asked = 0usize;
        for device in devices.into_iter().take(MAX_ASKED) {
            let tx = tx.clone();
            let spawned = std::thread::Builder::new()
                .name("fronte-retro".into())
                .spawn(move || {
                    let answer = two_sided(&device);
                    // Se si è già smesso di aspettare, la risposta non serve più.
                    let _ = tx.send((device.name().to_string(), answer));
                });
            if spawned.is_ok() {
                asked += 1;
            }
        }
        drop(tx);
        let deadline = Instant::now() + DUPLEX_WAIT;
        for _ in 0..asked {
            let left = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left) {
                Ok((name, answer)) => set_two_sided(&mut list, &name, answer),
                Err(_) => break,
            }
        }
        send(list);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn printer(name: &str, two_sided: Option<bool>) -> Printer {
        Printer {
            name: name.into(),
            default: false,
            two_sided,
        }
    }

    #[test]
    fn i_nomi_in_ordine_una_volta_con_la_predefinita() {
        let list = from_names(
            ["Ufficio", "", "Plotter A3", "Ufficio", "  "].map(String::from),
            Some("Ufficio"),
        );
        let names: Vec<_> = list.iter().map(|p| (p.name.as_str(), p.default)).collect();
        assert_eq!(names, [("Plotter A3", false), ("Ufficio", true)]);
        assert!(list.iter().all(|p| p.two_sided.is_none()));
        // Senza predefinita nessuna è segnata.
        assert!(!from_names(["A".to_string()], None)[0].default);
    }

    #[test]
    fn i_nomi_nuovi_tengono_il_fronte_retro_gia_saputo() {
        let known = [printer("Ufficio", Some(true)), printer("Vecchia", Some(false))];
        let list = keep_known(
            vec![
                printer("Ufficio", None),
                printer("Nuova", None),
                printer("Rete", Some(false)),
            ],
            &known,
        );
        assert_eq!(list[0].two_sided, Some(true));
        assert_eq!(list[1].two_sided, None);
        // Una risposta nuova vince su quella vecchia.
        assert_eq!(list[2].two_sided, Some(false));
    }

    #[test]
    fn una_risposta_mancante_non_cancella() {
        let mut list = vec![printer("Ufficio", Some(true)), printer("Plotter", None)];
        set_two_sided(&mut list, "Ufficio", None);
        set_two_sided(&mut list, "Plotter", Some(false));
        set_two_sided(&mut list, "Sconosciuta", Some(true));
        assert_eq!(list[0].two_sided, Some(true));
        assert_eq!(list[1].two_sided, Some(false));
    }

    #[test]
    fn l_ultimo_elenco_resta_per_le_altre_finestre() {
        let list = vec![printer("Ufficio", Some(true))];
        remember(&list);
        assert_eq!(last().map(|l| l.len()), Some(1));
    }
}
