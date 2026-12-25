<div align="center">
  <img src="assets/icon.png" width="112" alt="">
  <h1>Copylatch</h1>
  <p><b>La cronologia degli appunti sta sul disco, non in memoria.</b><br>Mille copie restano leggere, e una schermata si trova dalle parole che contiene.</p>
  <p><a href="https://github.com/Antka5/Copylatch/releases/latest"><b>Scarica</b></a> · Gratuita · Da macOS 14 in poi · <a href="README.md">English</a></p>
</div>

<p align="center">
  <a href="https://copylatch.antoniocogo.com/it/#film"><img src="docs/images/trailer-it.webp" width="800" alt="Il trailer: uno screenshot si trova scrivendo «binario» e si incolla in una chat, tre elementi compilano un modulo uno alla volta, le chiavi API restano nascoste, un elemento eliminato torna, e 999 elementi occupano 28 MB di memoria"></a>
  <br><a href="https://copylatch.antoniocogo.com/it/#film">Guardalo con l'audio</a>
</p>

Premi ⇧⌘C, trova quello che hai copiato, incollalo.

- **Leggera.** Con 999 elementi, 100 dei quali immagini, la versione 0.6.0 occupava 28 MB dopo un uso normale, [Maccy](https://github.com/p0deje/Maccy) 2.8.0 ne occupava 76. Una cronologia lunga non cambia quasi nulla: con il pannello di nuovo chiuso, fra 1.000 testi e 100.000 c'è circa 1 MB di differenza. [Come sono state misurate, e quando conviene Maccy](docs/comparison.md), in inglese.
- **Trova le schermate dalle parole che contengono.** Le legge macOS, sul tuo Mac.
- **Incolla uno alla volta.** Scegli più elementi e premi ⌥↩: ogni ⌘V incolla il successivo, così compili un modulo senza tornare all'elenco.
- **Non chiede permessi**, a meno che tu non voglia farle premere ⌘V al posto tuo.
- **Privata.** Nessun account, nessuna statistica. Le password restano fuori quando l'app o il browser permettono a Copylatch di riconoscerle, [e non succede sempre](#privacy). La cronologia non è cifrata.
- **Nativa.** Rust e AppKit, nessuna pagina web al suo interno. Dieci lingue, e VoiceOver.

> [!NOTE]
> **La prima volta che la apri, macOS blocca Copylatch**, perché non è autenticata da Apple. Serve un abbonamento a pagamento, che questo progetto gratuito non ha. [Come aprirla](#installazione).

[Tutte le funzioni](docs/features.it.md) · [Scorciatoie](#scorciatoie) · In inglese: [roadmap](docs/roadmap.md), [com'è fatta](docs/design.md)

## Installazione

Serve macOS 14 o successivo, con Apple Silicon o Intel.

1. Scarica il `.dmg` dall'[ultima versione](https://github.com/Antka5/Copylatch/releases/latest), aprilo e trascina Copylatch su Applicazioni.
2. Apri Copylatch da Applicazioni. macOS dice che non può verificarla: chiudi il messaggio, senza spostare l'app nel Cestino.
3. Vai in **Impostazioni di Sistema → Privacy e sicurezza**, scorri fino a Sicurezza e premi **Apri comunque** accanto a Copylatch. Serve la password di un amministratore, e si fa una volta sola.

L'avviso serve a proteggerti, quindi vai avanti solo se ti fidi di chi ha fatto l'app. Puoi leggere il codice, o [compilarla da te](README.md#build). Dalla versione 0.6.0 puoi anche controllare che il file scaricato sia stato creato da GitHub a partire da questo codice, con la [CLI di GitHub](https://cli.github.com): `gh attestation verify Copylatch-0.6.0.dmg --repo Antka5/Copylatch`.

La prima volta il pannello si apre sotto l'icona nella barra dei menu. Copia qualcosa, premi ⇧⌘C, sceglilo e incollalo con ⌘V.

**Vieni da Maccy?** Importa la sua cronologia, con date, elementi fissati, nomi e immagini: il pulsante è nel pannello vuoto e in **Impostazioni → Cronologia**. macOS può chiederti se Copylatch può leggere i dati di Maccy, che conserva la sua cronologia.

Fino alla versione 0.3.0 si chiamava ClipStack. Per passare da una di quelle, esci da ClipStack, eliminala da Applicazioni e installa Copylatch: cronologia e impostazioni restano.

### Incollare senza ⌘V

Copylatch può premere ⌘V al posto tuo: attiva **Incolla nell'app attiva** nelle impostazioni e premi **Consenti…**. macOS non ha un permesso piccolo per questo, quindi avvisa che l'app potrebbe controllare tutto il Mac. Copylatch lo usa solo per premere ⌘V.

Il pulsante apre la pagina giusta di Impostazioni di Sistema: **Ignora protezioni di sistema e app** da macOS 27.3, **Accessibilità** nelle versioni precedenti. Se Copylatch non è nell'elenco, premi **+** e sceglilo. macOS può poi farti scegliere quali app può controllare: indica quelle in cui incolli.

### Disinstallazione

Apri le impostazioni, vai su **Informazioni** e premi **Disinstalla Copylatch…**. L'app va nel Cestino, non si apre più all'avvio del Mac e rinuncia al permesso di incollare. Scegli tu se eliminare anche la cronologia e le impostazioni: quello che tieni lo ritrovi se la installi di nuovo.

Se invece trascini tu Copylatch nel Cestino, restano entrambe in `~/Library/Application Support/Copylatch`.

## Scorciatoie

| Tasti | Che cosa fanno |
| --- | --- |
| ⇧⌘C | Apre o chiude Copylatch. Si cambia nelle impostazioni |
| ↑ ↓ | Spostarsi |
| ↩ | Copia, o incolla se lo hai attivato |
| ⇧↩ | Lo stesso, come testo semplice |
| ⌘1 … ⌘9 | Sceglie uno dei primi nove elementi |
| ⌘N | Scrive un nuovo testo |
| ⌘P | Fissa o non fissa più |
| ⌘⌫ | Elimina. ⌘Z riporta indietro finché il pannello è aperto |

[Tutte le scorciatoie](docs/features.it.md#scorciatoie)

## Privacy

Copylatch non invia da nessuna parte quello che copi, a meno che non sia tu a condividerlo, e anche il testo nelle immagini viene letto sul tuo Mac. L'unico collegamento che Copylatch fa è a GitHub, una volta al giorno, per cercare una nuova versione: non invia nulla su di te o su ciò che copi, e si può disattivare nelle impostazioni. I contenuti che un'app segna come riservati, come fanno i gestori di password, non vengono letti né salvati.

Le estensioni dei gestori di password non possono segnare quello che copiano. In Chrome e nei browser simili, Copylatch lascia fuori quello che secondo il browser è stato copiato nella finestra dell'estensione di 1Password, Bitwarden, LastPass, Dashlane, Proton Pass, NordPass, KeePassXC o Enpass. **Una password copiata da un'estensione in Safari o Firefox, o da quello che un'estensione mostra dentro una pagina, viene salvata come qualsiasi testo**: copiala dall'app del gestore di password, oppure metti in pausa Copylatch per la prossima copia.

Chiavi di accesso, token e numeri di carta appaiono come puntini: restano solo in memoria, mai nella cronologia, e spariscono dopo 10 minuti, a meno che tu non li conservi o li fissi. Copylatch riconosce i tipi più comuni, non tutti: una semplice password sembra una parola qualsiasi. Puoi disattivare tutto questo nelle impostazioni.

La cronologia si trova in una cartella accessibile solo al tuo utente, ma **non è cifrata**.

## Come nasce

Copylatch è fatta da due persone, con molto aiuto da Claude, l'intelligenza artificiale di Anthropic, che firma quasi ogni modifica come coautore.

I test usano l'app vera. Copiano, aprono il pannello, premono i suoi tasti e guardano che cosa viene incollato, con appunti e cronologia tutti loro. Altri aprono ogni finestra nelle dieci lingue per trovare i testi che non ci stanno, e misurano la memoria con mille elementi. Partono a ogni pull request, e [puoi lanciarli anche tu](CONTRIBUTING.md#checks).

## Contribuire

Le istruzioni per compilare e provare il codice sono in [CONTRIBUTING.md](CONTRIBUTING.md), in inglese. Per segnalare in privato un problema di sicurezza leggi [SECURITY.md](SECURITY.md).
