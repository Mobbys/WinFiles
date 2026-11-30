# 0043. Fustella a misura del formato finito, letto anche dai crocini

**Stato:** accettata, 2026-11-30

## Contesto
Michel (2026-11-30): in Modifica PDF i file che arrivano con l'abbondanza e/o i crocini già fatti
hanno bisogno solo della fustella alla misura esatta del lavoro finito, senza rifilare e senza
perdere l'abbondanza. Finora c'erano la fustella dal contorno dei tracciati scelti (ADR 0025), dal
contorno della grafica e dai tracciati di ritaglio, e il formato finito si leggeva solo dal
TrimBox, dalla fustella, da un filetto o dalla grafica: i crocini erano solo esclusi dalla grafica.

## Alternative
1. **Scegliere a mano i crocini e fare la fustella dalla selezione**: la selezione dà il
   rettangolo *attorno* ai crocini, cioè più grande del formato finito. Sbagliato.
2. **Rifilare al TrimBox e poi ricreare l'abbondanza**: perde l'abbondanza vera del cliente.
3. **Scelta: una scheda "Fustella a misura"** che disegna un rettangolo in tinta piatta
   esattamente sul formato finito (TrimBox, crocini, tracciati scelti, filetto, grafica o
   pagina), con angoli vivi o arrotondati, sopra la pagina, che non cambia misura.

## Decisione
- `PageScan::crop_marks` legge i crocini: segmenti aperti senza riempimento, diritti (scarto
  ≤ 0,05 mm), lunghi da 2 a 25 mm. Le x dei segmenti verticali danno sinistra e destra (la più
  piccola e la più grande), le y degli orizzontali alto e basso. Servono almeno 4 segmenti e tutti
  e quattro i lati, e ogni crocino sui lati deve stare fuori dal rettangolo che indica (entro
  0,3 mm): righe corte dentro il lavoro non sono crocini. I crocini doppi alla giapponese e quelli
  di più pose su un foglio non sono gestiti: vale il rettangolo esterno, e il menu lascia scegliere
  un'altra origine.
- I crocini diventano anche un'origine del formato finito per il controllo e per "Crea
  l'abbondanza" (dopo il TrimBox, e solo se dicono altro).
- `Editor::add_die_rect` disegna la fustella (`paths::draw_die`) e, se chiesto, scrive il formato
  finito come TrimBox (la pagina come BleedBox) in un solo passo da annullare. Il TrimBox è spento
  di partenza: un RIP impostato per tagliare al TrimBox non stamperebbe più l'abbondanza.
- Gli angoli arrotondati sono spezzate fitte (scarto dal cerchio < 0,001 mm), come gli altri
  contorni disegnati da `draw_die`.

## Conseguenze
- La pagina, l'abbondanza e i crocini restano come sono; la fustella è in sovrastampa con la
  tinta e lo spessore della fustella (Taglio, 0,5 mm di partenza).
- Passando sul pulsante la fustella si vede sulla pagina prima di crearla.
