# CPU-RAM 1.1.0

Widget desktop per Windows che mostra la percentuale di utilizzo di CPU e RAM. Le misure si aggiornano ogni tre secondi.

## Compilazione

Occorrono Windows a 64 bit, Rust e Cargo con la toolchain MSVC `stable-x86_64-pc-windows-msvc`, e i Visual Studio Build Tools con il carico di lavoro **Sviluppo di applicazioni desktop con C++** e il **Windows SDK**. Lo script di build usa `rc.exe` del Windows SDK per incorporare icona e versione. La build è stata verificata con Rust 1.99.1.

Aprire PowerShell nella cartella che contiene `Cargo.toml` ed eseguire:

```powershell
cargo build --release --locked
```

`--locked` usa le versioni delle dipendenze in `Cargo.lock`. Alla prima build Cargo scarica le dipendenze mancanti. L'eseguibile è `target\release\CPU-RAM.exe` e si può copiare e avviare da solo.

Per eseguire i test:

```powershell
cargo test --locked
```

## Uso

- Trascina un quadrante per spostare il widget. Fai doppio clic per cambiare dimensione.
- Il widget ricorda l'ultima posizione sul desktop e la ripristina anche quando si avvia tramite un'attività pianificata.
- Il tasto destro apre il menu con dimensione, tema, **Sempre in primo piano** e **Chiudi**. Il tema iniziale è **Glass Rings**. **Classic** mostra i quadranti con lancette.
- Passa il puntatore sui quadranti per vedere i dettagli. `--%` indica una misura in attesa.
- I pulsanti `×` e `_` compaiono al passaggio del mouse. `×` ed Esc chiudono il programma. `_` nasconde il widget nell'area di notifica, da cui puoi ripristinarlo con un clic sull'icona.

## Aggiornamenti

- `src/main.rs` contiene la finestra, i temi e la lettura delle metriche. `src/tray.rs` gestisce l'icona nell'area di notifica.
- `assets/icon.png` è l'icona incorporata del widget e dell'area di notifica. Per sostituirla al volo, inserisci un PNG con lo stesso nome in una cartella `assets` accanto all'eseguibile e riavvia il programma. `assets/icon.ico` è l'icona dell'eseguibile. `tools/make_icon.py` rigenera e sovrascrive le due icone predefinite e richiede Python 3.
- Per una nuova versione, aggiorna `version` in `Cargo.toml` e il titolo di questo README. Esegui `cargo build --release` per aggiornare anche `Cargo.lock`. I metadati di versione dell'eseguibile vengono generati da Cargo.

## Versione

- **v1.0.0** - Prima versione (1 dicembre 2026)
- **v1.1.0** - Memorizzazione dell'ultima posizione del widget (3 dicembre 2026)

## Autore

**AleX**