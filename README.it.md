<div align="center">
  <img src="assets/icon.png" width="112" alt="">
  <h1>Copylatch</h1>
  <p>Un gestore di appunti leggero e nativo per la barra dei menu del Mac.</p>
  <p><a href="README.md">English</a> · <a href="https://github.com/Antka5/Copylatch/releases/latest">Scarica</a> · <a href="docs/roadmap.md">Roadmap</a></p>
</div>

<p align="center">
  <img src="docs/images/demo.gif" width="800" alt="Copylatch si apre con una scorciatoia: un'immagine viene scelta e incollata in una nota, poi si cerca un testo e si incolla anche quello">
</p>

Copylatch ricorda quello che copi e te lo ridà con una scorciatoia. È scritto in Rust con l'interfaccia nativa del Mac e segue una regola: **la cronologia sta sul disco, non in memoria**. Con 1.000 elementi salvati occupa circa 15 MB di RAM; [Maccy](https://github.com/p0deje/Maccy), con la stessa cronologia, 61 MB. Qui trovi [come sono stati confrontati e quando conviene Maccy](docs/comparison.md), in inglese.

Fino alla versione 0.3.0 si chiamava ClipStack. Per passare da una di quelle, esci da ClipStack, eliminala da Applicazioni e [installa Copylatch](#installazione): cronologia e impostazioni restano.

## Cosa fa

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/panel-dark.png">
  <img src="docs/images/panel-light.png" width="746" alt="Il pannello di Copylatch con l'anteprima di un'immagine copiata">
</picture>

- **Dice da dove viene una copia:** app, data, numero di copie e, quando il browser lo comunica, il sito.
- **Filtra** per testo, immagini, link e file, oppure con `app:safari` e `tipo:immagini` nella ricerca.
- **Cerca per giorno:** il calendario in fondo alla ricerca ha un menu con oggi, ieri, gli ultimi 7 e gli ultimi 30 giorni. Puoi anche scrivere una data, come `data:24/12`, e aggiungere altre parole.
- **Cerca** ignorando maiuscole e accenti: le parole trovate sono evidenziate.
- **Dà un nome alle cose.** Con ⌘R un elemento diventa «IBAN» o «Indirizzo ufficio», e la lista lo mostra al posto delle prime parole. La ricerca trova sia il nome sia il contenuto, e ciò che incolli non cambia.
- **Immagini** che si ingrandiscono quando ci passi sopra, da trascinare in altre app o salvare come file.
- **Correggi prima di incollare:** ⌘E apre un testo o un link in una piccola finestra. Lo modifichi, poi lo incolli o lo salvi al posto di quello vecchio.
- **Testo nelle immagini.** La ricerca trova una schermata dal testo che contiene, e quel testo si può copiare. Lo legge macOS sul tuo Mac, e si può disattivare.
- **Più elementi insieme.** Sceglili con ⌘-clic, ⇧-clic o ⇧↑ ⇧↓, poi fai clic su uno di loro per incollarli in una volta, nell'ordine in cui li hai scelti. Testi e link vanno uno sotto l'altro, immagini e file come se li avessi copiati insieme nel Finder. I due tipi non si mescolano.
- **Oppure uno alla volta.** Sceglili e premi ⌥↩: ogni ⌘V incolla il successivo, così compili un modulo senza tornare al pannello. Qui testi, immagini e file si possono mescolare. Un numero accanto all'icona nella barra dei menu dice quanti ne mancano.
- **Colori.** Il codice di un colore, come `#FF8800`, mostra il suo colore nell'elenco, e più grande nell'anteprima.
- **Un pannello su misura.** Trascinalo da un punto vuoto per spostarlo o da un bordo per ridimensionarlo: da lì in poi si apre così. Un pulsante lo riporta al suo posto e alle dimensioni di sempre.
- **Condivisione** con AirDrop, Messaggi, Mail e le altre app del menu di condivisione del Mac: fai clic destro su un elemento e scegli **Condividi…**
- **Elementi fissati** sempre in cima, nell'ordine che preferisci: trascinali più su o più giù.
- **Limiti di tempo e spazio.** Scegli per quanti giorni tenere testo, immagini e file, ognuno per conto suo, e uno spazio massimo unico per tutti. Gli elementi fissati non scadono.
- **Pausa** solo per la prossima copia, per 15 minuti, per un'ora, fino a domani mattina o finché non riprendi tu. Tranne nell'ultimo caso, ricomincia a salvare da sola.
- **Nessun permesso.** Scegli un elemento e viene copiato, con o senza formattazione, pronto da incollare. Se lo attivi, può anche incollare da sola.
- **Aggiornamenti.** Una volta al giorno cerca una nuova versione e te la propone: la installi, la salti o decidi più tardi. Puoi anche cercarla a mano o disattivare la ricerca automatica.
- **Non disturba:** l'icona lampeggia a ogni copia, anche quando ne riprendi una vecchia. Se qualcosa non si può salvare diventa un avviso, e il suo menu dice che cosa. Suono e notifiche ci sono, ma partono spenti. Se ti piacciono i suoni, ne scegli uno da un menu di nove, tutti brevi. Quando incolli più elementi uno alla volta, un altro suono ti dice che sei arrivato all'ultimo.
- **VoiceOver.** Le frecce leggono ogni elemento, una ricerca dice quanti ce ne sono e ogni riga offre quello che ci puoi fare.
- **Dieci lingue:** italiano, inglese, tedesco, spagnolo, francese, portoghese brasiliano, olandese, polacco, giapponese e cinese semplificato. Copylatch segue quella del Mac, oppure la scegli nelle impostazioni.
- **Impostazioni da portare con te.** Le esporti in un file e le importi di nuovo, su questo Mac o su un altro.
- **Come piace a te:** chiara, scura o come il Mac, con il colore, le righe per elemento e la dimensione del testo che preferisci. Mentre scegli, le impostazioni mostrano un esempio.

## Installazione

Serve macOS 14 o successivo, con Apple Silicon o Intel.

1. Scarica il `.dmg` dall'[ultima versione](https://github.com/Antka5/Copylatch/releases/latest), aprilo e trascina Copylatch su Applicazioni.
2. Apri Copylatch da Applicazioni. L'app non è ancora autenticata da Apple, quindi la prima volta macOS la blocca: vai in **Impostazioni di Sistema → Privacy e sicurezza** e scegli **Apri comunque**.

Tutto qui. Premi ⇧⌘C, scegli un elemento e incollalo con ⌘V.

La scorciatoia iniziale è **⇧⌘C** e si cambia nelle impostazioni. Funziona anche come ⌘Tab: tieni premuti ⇧⌘, premi ancora C per tornare indietro di una copia alla volta e rilascia per scegliere. ⎋ chiude senza scegliere. Quando la ricerca è vuota, ⌫ elimina gli elementi selezionati, e ⌘Z li riporta indietro finché il pannello è aperto. Le altre sono nel [README inglese](README.md#shortcuts).

Dalla versione 0.6.0 puoi controllare che un download sia stato creato da GitHub a partire da questo codice, con la [CLI di GitHub](https://cli.github.com): `gh attestation verify Copylatch-0.6.0.dmg --repo Antka5/Copylatch`.

### Incollare senza ⌘V

Copylatch può premere ⌘V al posto tuo: attiva **Incolla nell'app attiva** nelle impostazioni e premi **Consenti…**. macOS non ha un permesso piccolo per questo, quindi avvisa che l'app potrebbe controllare tutto il Mac. Copylatch lo usa solo per premere ⌘V.

Il pulsante apre la pagina giusta di Impostazioni di Sistema: **Ignora protezioni di sistema e app** da macOS 27.3, **Accessibilità** nelle versioni precedenti. Se Copylatch non è nell'elenco, premi **+** e sceglilo. macOS può poi farti scegliere quali app può controllare: indica quelle in cui incolli.

### Disinstallazione

Apri le impostazioni, vai su **Informazioni** e premi **Disinstalla Copylatch…**. L'app va nel Cestino, non si apre più all'avvio del Mac e rinuncia al permesso di incollare. Scegli tu se eliminare anche la cronologia e le impostazioni: quello che tieni lo ritrovi se la installi di nuovo.

Se invece trascini tu Copylatch nel Cestino, restano entrambe in `~/Library/Application Support/Copylatch`.

## Privacy

Quello che copi non esce mai dal Mac, a meno che non sia tu a condividerlo, e anche il testo nelle immagini viene letto lì. L'unico collegamento che Copylatch fa è a GitHub, una volta al giorno, per cercare una nuova versione: non invia nulla su di te o su ciò che copi, e si può disattivare nelle impostazioni. I contenuti che i gestori di password segnano come riservati non vengono letti né salvati. Chiavi di accesso, token e numeri di carta appaiono come puntini: restano solo in memoria, mai nella cronologia, e spariscono dopo 10 minuti, a meno che tu non li conservi o li fissi. Copylatch riconosce i tipi più comuni, non tutti: una semplice password sembra una parola qualsiasi. Si può disattivare nelle impostazioni. La cronologia si trova in una cartella accessibile solo al tuo utente, ma **non è cifrata**.

## Contribuire

Le istruzioni per compilare e provare il codice sono in [CONTRIBUTING.md](CONTRIBUTING.md), in inglese. Per segnalare in privato un problema di sicurezza leggi [SECURITY.md](SECURITY.md).
