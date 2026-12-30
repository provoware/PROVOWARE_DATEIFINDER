# PROVOWARE DateiFinder

## P0.2 – Sicherheitscheckpoint 30.12.2026 (Draft #141)
- Zielverzeichnis wird vor Quellentfernung synchronisiert. Fehler-Injektionstest auf `3748501` ergänzt: Quelle und Ziel bleiben erhalten, Stage wird bereinigt. Testausführung und CI-Freigabe noch offen. P0.1/P0.3 und reale Datenträgerabnahme bleiben offen.


## CI-Sicherheitscheckpoint – 29.12.2026
- #138 technisch abgeschlossen: #140 squash `f07c282`, Main-Quality [52572712680](https://github.com/provoware/PROVOWARE_DATEIFINDER/actions/runs/52572712680) PASS. Fehler im isolierten Recovery-Labor, keine Änderung des produktiven GIO-Pfads.
- Isoliertes Transaktionslabor: exklusiver nichtblockierender Flock bleibt erhalten; neuer Scope-Guard gibt die Sperre explizit am Scope-Ende frei, auch wenn ein geerbter Deskriptor kurz offen bleibt. Linux-Fork/Deskriptor-Vererbung reproduziert: close-only → EAGAIN, explizites Unlock → unabhängiger Zugriff möglich. Quality 52569745629 und Hardening 52569745639 auf `e6235ae` PASS (je 84 Unit- und 38 Transaktionstests). Verpflichtendes Gate: zehnmal 38 Transaktionstests mit acht Testthreads, 380/380 auf `a5b68c1` (Hardening 52571871094) sowie auf allen fünf folgenden Abhängigkeits-PRs erfolgreich. Die konkrete historische CI-Interleaving-Reihenfolge ist nicht aufgezeichnet. Kein Eingriff in den produktiven GIO-Pfad.

- Abhängigkeiten einzeln per Squash integriert: #129 serde_json 1.0.157, #128 serde 1.0.230, #132 Tauri CLI 2.13.1, #133 TypeScript 7.1.2, #135 tauri-build 2.8.1. Sämtliche PR-Quality-/Hardening-Gates PASS; letzte Abhängigkeitsbasis `b7c06b5`, [maßgebliche Main-Quality 52580078753](https://github.com/provoware/PROVOWARE_DATEIFINDER/actions/runs/52580078753). Keine Produktiv-/Stable- oder Kubuntu-Abnahme.

## Historischer Entwicklungsstand – 09.12.2026
- Verifizierte Basis: Main `d6b356c`, Push-Quality 48361969062 vollständig PASS. PR #124 integriert; 202 nachgewiesene Tests (84 Rust-Unit, 34 Transaktion, 82 UI, 2 Golden) auf dem geprüften PR-Dateibaum.
- Der produktive Papierkorb bleibt beim bisherigen GIO-Pfad mit Quell-/Mount-Prüfung. Das Transaktionslabor ist nicht in der Oberfläche aktiviert.
- Nächste Iteration: vor Veröffentlichung der Recovery-Kopie persistente Identität mit Session, Gerät, Inode, Mount, Größe und mtime; erneute Byteprüfung anhand separater Freigabe. Read-only Diagnose unterscheidet private Kopie, veröffentlichte Kopie und bestätigten Abschluss. Drei zusätzliche Regressionen einschließlich gezieltem SIGKILL eines isolierten Kindprozesses vor/nach Veröffentlichung; CI offen.
- Das gestagte Original bleibt unangetastet. Unvollständige oder widersprüchliche Zustände, belegte Ziele und erneute Abbrüche erfordern Prüfung; keine automatische Wiederholung und keine endgültige Löschung. Kein Nachweis physischer Stromausfallfestigkeit, keine produktive Recovery oder vollständige Metadatenstrategie.
- Aktuelle Prioritäten und Fertigbedingungen: [todo.txt](todo.txt). Ältere Prüfnotizen weiter unten sind Historie.


<!-- PROVOWARE_DREISTUFIGER_EINSTIEG_20261101 -->
## 🚀 Zuerst starten – 3 kurze Schritte

> [!IMPORTANT]
> **Linux Mint, Kubuntu oder Ubuntu:** Terminal im gewünschten Arbeitsordner öffnen. Jeden Befehl einzeln kopieren. Dies ist ein **Entwicklungsstand**, keine fertig abgenommene Installation.

1. **Projekt holen**
   ```bash
   git clone https://github.com/provoware/PROVOWARE_DATEIFINDER.git
   ```
2. **Ordner öffnen**
   ```bash
   cd PROVOWARE_DATEIFINDER
   ```
3. **Programm starten**
   ```bash
   ./start.sh
   ```

## 🧭 Drei Hilfestufen

| Stufe | Für wen? | Direkter Einstieg |
|---|---|---|
| 🟢 **1 · Kurz** | Sofort ausprobieren | [Die drei Befehle](#-zuerst-starten--3-kurze-schritte) |
| 🔵 **2 · Ausführlich** | Voraussetzungen, Suchmöglichkeiten und Bedienung | [Schnellstart](#schnellstart) · [Dateisuche](#suche-und-fenstergröße) |
| 🟠 **3 · Ohne Vorwissen** | Probleme erkennen und sicher lösen | [Fehlerhilfe unten](#-hilfe-ohne-vorkenntnisse) |

> [!TIP]
> **Zuerst nur prüfen:** Nach Schritt 2 kannst du `./start.sh --check` ausführen. Damit prüfst du die Umgebung, ohne das Programm zu starten oder etwas zu reparieren.

## 🧩 Hilfe ohne Vorkenntnisse

- **Was ist ein Terminal?** Ein Fenster für Befehle; auf Kubuntu häufig mit **Strg + Alt + T** öffnen. Kopierten Befehl mit **Enter** bestätigen.
- **„git: command not found“:** Git fehlt. Auf Ubuntu/Kubuntu/Mint kann es über die Paketverwaltung installiert werden.
- **„Permission denied“ beim Start:** Im Projektordner `bash ./start.sh` verwenden, wenn die Datei nicht ausführbar markiert ist.
- **Fehlende Werkzeuge:** Zuerst `./start.sh --check` verwenden und die konkrete Fehlermeldung lesen. Der normale Start kann notwendige Installationsschritte vorschlagen.
- **Dateisicherheit:** Suchordner bewusst auswählen. Originaldateien nicht nur zum Testen verschieben oder löschen.
- **TXT-Export:** Nach [PR #74](https://github.com/provoware/PROVOWARE_DATEIFINDER/pull/74) werden unsichtbare Unicode-Richtungszeichen in Namen und Pfaden als sichtbare `\\uXXXX`-Folgen ausgegeben. Die gespeicherten Originaldateien bleiben unverändert.

> [!WARNING]
> **Noch offen:** Mobile-Dateiquellen, reale Plattformabnahme und Lizenzentscheidung sind nicht abgeschlossen. 🟢 = geprüft, 🟠 = offen, 🔴 = gesperrt; die Farben besitzen immer eine Textbeschreibung.

---

Lokale Dateinamen schnell durchsuchen – **Tauri 2 + Vanilla TypeScript + HTML/CSS + Rust**, ohne Cloudpflicht.

## Status

**Entwicklungs-Draft #110 · 09.12.2026.** Live-Statistiken sind standardmäßig aus und lassen sich in den Einstellungen aktivieren. Trefferzahl und Suchfortschritt bleiben sichtbar. Im Trefferfenster setzt das Abschalten auch den Diagrammfilter zurück. Nach einem bestätigten Papierkorbvorgang erscheint die Wiederherstellungskopie nur, wenn der konkrete Eintrag im privaten Journal zugeordnet und gespeichert werden konnte. Andernfalls ist der Systempapierkorb im Dateimanager der verfügbare Wiederherstellungsweg. Die lokalen Node- und Browserprüfungen für den Folgepatch sind erfolgreich. Die native Abnahme der KDE-/Wayland-Fenster und der Dateiaktionen steht aus.

**Browser-Testschutz (02.11.2026, PR #88):** Playwright begrenzt einzelne Browseraktionen auf 15 Sekunden und Navigationen auf 30 Sekunden. Die bisherige 30-Sekunden-Testgrenze, 30-Sekunden-Serverstartgrenze und die bestehenden CI-Jobgrenzen bleiben unverändert. Vier Vertragsprüfungen einschließlich Negativfällen gegen fehlende, falsche und außerhalb des Browserbereichs platzierte Zeitgrenzen sichern die Konfiguration ab. Das betrifft ausschließlich die Testumgebung, nicht die Laufzeit der Dateisuche. Eine erfolgreiche CI-Prüfung ersetzt keine reale Kubuntu-Endabnahme.

**v0.1.1 – Foundation Frozen / Desktop Search MVP**

- ✅ Foundation-Baseline auf `e01ff57` eingefroren
- ✅ Tauri-2-Grundgerüst
- ✅ vier Theme-Tokens: Cyan, Violett, Grün, Orange
- ✅ Referenzmodus 768 × 512 px
- ✅ rekursive Desktop-Dateinamensuche in Rust
- ✅ inkrementelle Ergebnis-Batches
- ✅ Suchabbruch
- ✅ Sortierung, Mehrfachauswahl, Vorschau-Metadaten
- ✅ Datei öffnen / im Dateimanager anzeigen
- ✅ TXT-Export
  - Dateinamen mit Tabulatoren, Zeilenumbrüchen oder Steuerzeichen bleiben beim TXT-Export je Datei in einer Zeile. Sonderzeichen erscheinen als sichtbare Folgen wie `\\t`, `\\n` und `\\\\`.
- ✅ serverseitige Root-Freigabe: Desktop-Suchorte werden im Rust-Kern registriert
- ✅ minimale plattformspezifische Capabilities
- ✅ responsive Mobile-Basis
- ✅ Foundation-CI und Hardening-Gates grün
- 🟡 Mobile-Dateiquellen sind vorbereitet; Android SAF/iOS Document Provider folgen separat
- ✅ Nutzerfreundlichkeit / Barrierefreiheit nach PR #17/#18 geprüft und eingefroren
- ✅ große Trefferlisten virtualisiert; 20.000-Treffer-Grenze wird sichtbar gemeldet
- ✅ Scanner prüft eingereihte Ordner vor Zugriff erneut gegen den freigegebenen Suchort
- ✅ vollständige Hardening-Suite inklusive 5.000-Treffer-, 200-%- und Golden-Prüfung
- ✅ wöchentliche Abhängigkeitsüberwachung für npm, Cargo und GitHub-Actions
- ✅ flexible Fenstergröße (Start 768×512, Mindestgröße 620×420) und intern scrollbar begrenzte Trefferliste
- ✅ vor der Suche kombinierbare Dateitypfilter für Bilder, Dokumente, Audio und Sonstige
- ✅ Mehrwortsuche mit „alle Wörter“ oder „mindestens eines“
- ✅ live sichtbare Prüfzahlen, Treffer, Laufzeit und Suchgeschwindigkeit (Fortschritt ohne erfundene Prozentzahl)
- ✅ kompakte, farbige Fund-Statistik nach Dateityp, Änderungsjahr oder Größenklasse mit exakten Stückzahlen
- ✅ bis zu 20 benannte Suchvorlagen samt Dateitypfiltern und Wortmodus, inklusive JSON-Import/Export
- ✅ Wiederverwendung des letzten Suchorts nach erneuter Prüfung und ausdrücklicher Freigabe beim Start
- ✅ persistenter Zoom (80–150 %) über Einstellungen, Strg + Mausrad oder Strg + 0
- ✅ optionale Textinhaltssuche und Textvorschau für ausgewählte UTF-8-Formate bis 256 KB pro Datei
- ✅ vollständigen Dateipfad aus der Vorschau kopieren
- ✅ Einstellungen im Dashboard-Header für Farbschema und Suchwort-Vorgabe
- ✅ dezente Farbtönung der Ergebniszeilen für Bilder, Dokumente, Audio und sonstige Dateien
- ✅ Startprüfung für belegten Vite-Port 1420 mit sicherer Zuordnung statt blindem Prozessabbruch
- ✅ adaptives Großbildschirm-Layout mit breiterer Navigation, lesbareren Bedienelementen und informativeren Leerzuständen
- ✅ Datei-Details mit großem Dateitypsymbol statt einer irreführenden statischen Vorschaugrafik auf breiten Bildschirmen

Die Rust-Caches in Quality und Autonomous Hardening verwenden denselben festgeschriebenen Stand von `actions/cache`. Bei einem Versionsupdate muss der Quellvertrag in `tests/hardening/source-contracts.mjs` denselben Commit prüfen.

Die Seitenleisten-Schaltflächen werden von Vorleseprogrammen über ihre Textbeschriftung erkannt. Die sichtbaren Symbole sind dekorativ.

Dateinamen in der Trefferliste sind in kompakten und mobilen Ansichten mindestens 12 CSS-Pixel groß. Die Zeilenhöhen für das Scrollen großer Trefferlisten bleiben konstant.

## Schnellstart

Voraussetzungen: Node.js 20.19+ innerhalb 20.x oder ab 22.12 (Vite-/Rolldown-Paketvertrag), Rust >= 1.92 und die Tauri-Systempakete. Der Linux-Starter akzeptiert bewusst nur die passenden geraden Hauptversionen (20.19+, 22.12+, 24+); empfohlen: Node.js 24 LTS.

### Empfohlen: Linux Mint, Kubuntu und Ubuntu

Der Startassistent prüft vor jedem Start den Projektordner, Node.js/npm,
Linux-Bibliotheken, Rust/Cargo und die JavaScript-Abhängigkeiten. Fehlende
Komponenten werden nach verständlicher Rückfrage eingerichtet; nötige
Administratorrechte fordert Linux selbst an. Der Starter führt weder
`apt upgrade` noch `npm audit fix --force` aus.

```bash
./start.sh --check       # Nur prüfen, nichts reparieren oder starten
./start.sh               # Prüfen, bei Bedarf reparieren, Anwendung starten
```

Weitere Optionen: `--no-repair` (niemals installieren), `--audit` (zusätzliche
Sicherheitsprüfung), `--yes` (freigegebene Reparaturen ohne Rückfrage erlauben)
und `--help`. Mit `Strg+C` lässt sich der laufende Start beenden. Das
Diagnoseprotokoll wird jeweils im Terminal angezeigt und unter
`~/.local/state/provoware-dateifinder/` gespeichert (gegebenenfalls unter
`$XDG_STATE_HOME`).

Die automatische Systemreparatur ist bewusst auf Tauri 2 unter Debian-basiertem
Linux begrenzt. Fehlt eine geeignete Node.js-Version, kann der Assistent nach Zustimmung die Node.js-24-LTS-Laufzeit für geprüfte Debian-/Ubuntu-Systeme (x64/arm64) lokal mit offizieller SHA-256-Prüfsumme installieren, ohne das System-Node zu ersetzen; bei nicht unterstützten Systemen bleibt die manuelle Installation.
Er kann keine Projektfehler im Quellcode selbstständig beheben.

**Falls Port 1420 bereits belegt ist:** Der Assistent prüft zuerst den
Prozessbesitzer, den genauen Projektordner und den Vite-Startbefehl. Einen
eindeutig eigenen Entwicklungsserver beendet er erst nach Zustimmung (mit
`--yes` ist diese Zustimmung vorab erteilt). Fremde oder nicht eindeutig
erkannte Prozesse werden **niemals** beendet; stattdessen zeigt der Starter
einen verständlichen Hinweis. `--check` verändert nichts, `--no-repair`
stoppt ohne Reparatur. Ein erst beim Programmstart entstandener Portkonflikt
erhält höchstens einen weiteren Startversuch. Ohne `ss` ist keine sichere
automatische Prozesszuordnung möglich; dann gibt es nur eine Warnung.

### Manueller Entwicklungsstart

```bash
npm install
npm run tauri dev
```

Nur Frontend:

```bash
npm run dev
```

Prüfen:

```bash
npm run typecheck
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

## Architektur in einem Satz

Die UI kennt nur **Fähigkeiten und Ports**, nicht Windows/Android/iOS-Sonderfälle. Desktop durchsucht freigegebene Ordner über Rust; Mobile erhält eigene Quellenadapter hinter derselben Schnittstelle.

## ☑ Trefferauswahl und 💾 Schnellspeicher

> [!TIP]
> **Projektübergreifender Standard:** [PROVOWARE-Schnellspeicher – Bedienung, Datenschutz, sichere Ablage und Prüffälle](docs/PROVOWARE_SCHNELLSPEICHER_STANDARD.md). Bestehende Notizordner anderer Projekte werden nicht ungeprüft geändert.

- **Alle auswählen / Alle abwählen:** Direkt über der Trefferliste schaltet der Knopf zwischen allen aktuell gefundenen Treffern und keiner Auswahl um. Das gilt auch für Treffer, die erst beim Scrollen sichtbar werden (bis zur angezeigten Treffergrenze von 20.000). Während einer laufenden Suche kommen möglicherweise neue, noch nicht ausgewählte Treffer hinzu. Für Kopieren, Verschieben und ZIP gelten unverändert die Sicherheitsgrenzen von maximal **100 Dateien / 8 GiB** je Vorgang.
- **Schnellspeicher:** Im oberen Dashboard die Notiz einzeilig eingeben und mit **Enter** oder **💾 Speichern** bestätigen. Jede Notiz wird mit Zeitstempel **am Ende** der festen Datei `SCHNELLSPEICHER.txt` angehängt. Vorhandene Einträge werden nicht überschrieben. Leere Eingaben, Zeilenumbrüche und zu lange Eingaben werden abgewiesen. Bei Speicherfehlern bleibt der Text im Feld.
- **Ablage:** Beim Entwicklungsstart (`./start.sh` / `npm run tauri dev`) liegt die Datei direkt im **Projekt-Hauptverzeichnis** neben `README.md`. In einer installierten Programmversion ist dieser Quellordner nicht zuverlässig vorhanden oder beschreibbar; dort wird die Datei unter dem **lokalen Anwendungsdatenverzeichnis** des Systems angelegt. Der nach dem Speichern angezeigte vollständige Pfad zeigt den tatsächlichen Ort. Die Datei ist in `.gitignore` eingetragen, damit private Notizen nicht versehentlich auf GitHub landen.

Ein ungültig gespeichertes Farbschema fällt auf Cyan zurück. Die Einstellungen und Schnellauswahl prüfen dieselben vier Farbschemata.

## Suche und Fenstergröße

1. Suchordner wählen und mehrere Wörter eingeben (z. B. `rechnung 2025`).
2. Wahlweise **alle Wörter** oder **mindestens eines** verlangen.
3. Vor dem Start **Dateitypen** anklicken. Mehrere Gruppen lassen sich kombinieren; **Alle** hebt die Eingrenzung auf.
4. Während der Suche zeigt der Ergebnisbereich geprüfte Einträge, Trefferzahl, Laufzeit und Einträge pro Sekunde. Weil die Gesamtzahl vorab unbekannt ist, läuft der Balken ohne Prozentversprechen.

Das Fenster lässt sich verkleinern und vergrößern. Große Trefferlisten erweitern nicht das Fenster, sondern scrollen innerhalb des Ergebnisbereichs. Über das Zahnrad im Header lassen sich Farbschema und Standard-Suchmodus einstellen.

Über **„▥ Grafik“** bei den Ergebnissen lässt sich die kleine Fund-Statistik ein- und ausblenden. Sie zeigt die Mengen grafisch und als lesbare Zahlen. Im Auswahlfeld **„Funde nach“** wechselst du zwischen **Dateityp**, **Jahr** (letztes Änderungsdatum) und **Dateigröße** (0 Byte, unter 1 MB, 1–10 MB, 10–100 MB, 100 MB–1 GB, ab 1 GB). Bei älteren oder fehlenden Zeitangaben gibt es die Gruppen „Ältere“ beziehungsweise „Ohne Datum“. Auf großen Bildschirmen öffnet sich die Statistik mit den ersten Treffern automatisch; in kleinen Fenstern öffnest du sie bei Bedarf, ohne die Liste zu verkleinern. Sie zählt die tatsächlich angezeigten Treffer, nicht alle geprüften Dateien. Während der Suche ist das ein Zwischenstand; bei einer Trefferbegrenzung ist die Statistik ebenfalls unvollständig.

Ab einer Fensterbreite von 1200 CSS-Pixeln wachsen Navigation, Schrift,
Suchbedienelemente und Dateidetails kontrolliert mit. Wenn noch keine Treffer
existieren, erklärt die Mitte den nächsten sinnvollen Schritt: Ordner wählen,
Suchbegriff eingeben oder bei null Treffern die Filter anpassen. Die
Detailkarte zeigt Dateityp, Größe, Datum und Pfad; sie verspricht bewusst
keine Inhaltsvorschau. Ein neu gewählter Suchordner setzt die bisherigen
Treffer zurück, damit alte Ergebnisse nicht als Treffer des neuen Ordners
erscheinen. Die kompakte 768×512-Ausgangsansicht bleibt erhalten.

Die Trefferliste markiert Bilder dezent cyanblau, Dokumente rosarot,
Audio violett und sonstige Dateien grünlich. Die Dateinamen bleiben gut
lesbar; die Farben ergänzen Dateisymbol und Dateityp, statt sie zu ersetzen.

### Markierte Dateien sicher kopieren, verschieben und zippen

Nach der Suche gewünschte Treffer anklicken. Oberhalb der Treffer erscheinen
**„Kopieren“**, **„Verschieben“** und **„Als ZIP“**. Aktion wählen, optional einen
neuen Unterordner bzw. ZIP-Namen eintragen und den Zielordner über den
Linux-Systemdialog auswählen. Währenddessen zeigt DateiFinder die abgeschlossene
Dateianzahl und bietet **„Abbrechen“**.

Es werden höchstens 100 Dateien mit zusammen maximal 8 GiB je Vorgang
angenommen. Bestehende Dateien werden **niemals überschrieben**. Wenn zwei
markierte Dateien denselben Namen tragen, müssen sie getrennt übertragen werden.
Das Programm legt erst eine temporäre Kopie im Zielverzeichnis an, vergleicht
den Inhalt byteweise und gibt sie danach frei. Beim Verschieben wird die
Originaldatei erst nach dem erfolgreichen Zielvergleich gelöscht. Bei Fehlern
werden unvollständige Zwischendateien entfernt; bereits erfolgreich
übertragene Dateien bleiben bestehen und werden als Teilabschluss gemeldet.
Auf einigen USB-Laufwerken ohne Hardlink-Unterstützung wird ein alternativer
exklusiver Kopierweg verwendet.

Für **„Als ZIP“** muss auf Linux das Paket `zip` installiert sein
(`sudo apt install zip`). ZIP-Archive werden vor der Freigabe mit `zip -T`
getestet und nach dem Übertragen erneut verglichen. Die Quelldateien bleiben
beim ZIP-Erstellen immer erhalten. Bei einem Abbruch während des Verschiebens
können bereits fertig verschobene Dateien im Ziel liegen; der Status informiert
über die Anzahl. Eine bestehende Datei wird auch dann nie still überschrieben.

**Vorbereitung auf Version 0.2:** Der Dialog zeigt zusätzlich verarbeitete Byte,
Gesamtgröße, durchschnittliche Übertragungsrate und – soweit sinnvoll – eine
vorsichtige Restzeit-Schätzung. Bei ZIP wird zunächst der Kopierfortschritt der
Quelldaten angezeigt; Komprimierung und Archivprüfung werden danach als eigene
Schritte ausgewiesen. Die Anzeige verspricht nicht, die Komprimierungszeit
exakt zu berechnen. Fortschrittsereignisse werden gedrosselt, damit auch große
Dateien die Oberfläche nicht mit Meldungen überlasten.

Kontrollierte Tests prüfen nun auch Abbruch **mitten im Schreiben**, während
der Übertragung veränderte Quelldateien, plötzlich entstandene Zielkollisionen
und einen sicheren erneuten Versuch nach einer älteren temporären Datei.
Zurückgelassene fremde oder unbekannte temporäre Dateien werden aus
Sicherheitsgründen nicht automatisch gelöscht.

### Gespeicherte Suchvorlagen und Startassistent

Unter **Einstellungen** kannst du die aktuelle Suchanfrage mit einem Namen speichern. Der DateiFinder merkt sich dazu die Wortverknüpfung und ausgewählte Dateitypen. Bereits vorhandene Vorlagen erscheinen als Schnellzugriff in der Suche. Bis zu 20 Vorlagen sind möglich. Import und Export funktionieren über JSON-Dateien; vorhandene Namen werden beim Import nicht ungefragt ersetzt. **Strg + Umschalt + S** öffnet die Vorlageneinstellungen.

Der letzte Suchordner und die letzte Suchanfrage werden für den nächsten Start gespeichert. Dabei gilt: Ein alter Ordnername verleiht noch keine Zugriffsberechtigung. Beim Neustart prüft DateiFinder zuerst, ob der Ordner lesbar ist, und fragt über **„Diesen Ordner verwenden“**, **„Anderen Ordner wählen“** oder **„Jetzt nicht“**, wie es weitergehen soll.

### Textsuche, Vorschau und Anzeigegröße

In **Einstellungen → Inhaltssuche** lässt sich ergänzend zur Dateinamensuche das Durchsuchen lesbarer Textdateien einschalten. Unterstützt werden unter anderem TXT, MD, CSV, JSON, LOG, HTML und gängige Quelltextformate. Pro Datei werden höchstens 256 KB gelesen; größere Dateien, PDFs, Office- und Binärformate werden **nicht inhaltlich durchsucht**. Der vorhandene Suchabbruch bleibt aktiv; auf sehr großen Dateibäumen kann die Inhaltssuche länger dauern.

Beim Auswählen einer passenden Textdatei erscheint anstelle des Typsymbols eine scrollbar begrenzte Textvorschau. Sie liest nur innerhalb des freigegebenen Suchorts, akzeptiert UTF-8 und zeigt höchstens 20.000 Zeichen. Der Pfad lässt sich über den kleinen Knopf daneben kopieren. In **Einstellungen → Anzeigegröße** sind 80–150 % möglich; Strg + Mausrad ändert die Zoomstufe, Strg + 0 stellt 100 % wieder her. Das Farbschema, der Suchmodus, die Inhaltssuche und der Zoom bleiben gespeichert.

Siehe:

- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md)
- [`docs/ROADMAP.md`](docs/ROADMAP.md)
- [`AGENTS.md`](AGENTS.md)

## Sicherheitsprinzip

DateiFinder verarbeitet Dateinamen lokal. Der Desktop-Suchort wird im Rust-Kern per Systemdialog gewählt und dort für die laufende Sitzung registriert. `start_search`, `open_file` und `reveal_file` akzeptieren nur registrierte Roots und kanonische Kindpfade.

## Lizenz

Noch nicht festgelegt. Vor einer öffentlichen Release-Version bewusst entscheiden.

## Verifizierter Kandidat 2026-09-20

Die UI-/Accessibility-Änderungen aus PR #13 wurden in einem isolierten Vollvalidierungslauf geprüft. Der finale PR-Head wird nach diesem Commit erneut durch die normalen Quality- und Hardening-Gates geprüft. Versionsfelder in npm, Cargo und Tauri sind auf 0.1.1 synchronisiert.

## Zeitlimits und sichere Wiederaufnahme

Der [PROVOWARE-Zeitlimitstandard](docs/PROVOWARE_TIMEOUT_STANDARD.md) legt eine abgestufte Überwachung fest. Die bereits vorhandenen CI-Obergrenzen bleiben unverändert. Keine unkontrollierten Wiederholungen oder Dateneingriffe bei Stillstand. Eine beschriebene Regel ist noch kein Nachweis einer vollständig eingebauten technischen Überwachung.

## Wartung des Dateiöffnens – 02.11.2026

Das Rust-Plugin `tauri-plugin-opener` wurde mit [PR #91](https://github.com/provoware/PROVOWARE_DATEIFINDER/pull/91) von **2.5.5 auf 2.7.2** aktualisiert (Merge-Commit `32e7e015ecdd`). Die beiden PR-Prüfabläufe **Quality** (Rust, Frontend, 768×512-Referenz) und **Autonomous Hardening** waren auf dem geprüften Quell-Commit `3fd5fb2bfc97` erfolgreich. Die Aktualisierung enthält laut vorgelagertem Projekt eine Linux-Korrektur für einen möglichen Laufzeitfehler beim Öffnen; eine eigene Reproduktion dieses Fehlers oder eine reale Kubuntu-Endabnahme ist damit **nicht** nachgewiesen. Ein entsprechendes JavaScript-Öffnen-Plugin ist in `package.json` nicht installiert; das Rust-Plugin wird im Rust-Kern verwendet.

**Historischer Stand vom 02.11.2026:** Die damaligen PRs #89 und #90 waren noch offen. Beide wurden am 10.11.2026 nach Versionsabgleich und aktualisierter CI integriert; siehe den folgenden aktuellen Integrationsstand. **Keine Release- oder Nutzer-Endfreigabe.**

<!-- PROVOWARE_PR_INTEGRATION_2026_11_10 -->
## 🔄 Integrationsstand 10.11.2026 – Entwicklungszweig `main`

| PR | Änderung | Merge-Commit | Nachweis |
|---|---|---|---|
| #96 | Vite 8.3.5 → 8.3.6 | `d8d18b04591c7061c1497bca82fb17c558dcda11` | 4/4 PR-Checks, anschließend main-Qualität grün |
| #97 | Playwright 1.64.1 → 1.65.0 | `57fb9af8d11825d1362b245210e1aa62b69377c8` | Nach automatischer Neubasierung 4/4 PR-Checks; main-Qualität grün |
| #90 | Tauri Rust 2.12.4 → 2.12.5 | `87fd80e99852c6ff5e44fd3bada9dab094c21679` | 4/4 PR-Checks; Frontend/Rust/Golden auf main grün |
| #89 | Store Rust **und** JavaScript 2.4.5 → 2.5.0 | `4e250418bd1a0943e87ea216a9013807c68f87e6` | korrigierter PR-HEAD `ab7ebf7`, 4/4 PR-Checks; Frontend/Rust/Golden auf main grün |

### ✅ Abhängigkeits- und Rechtevertrag

- **Tauri-Kern:** `tauri` (Rust) = 2.12.5; `@tauri-apps/api` und `@tauri-apps/cli` = 2.12.4. Die Minor-Version **2.12** ist abgestimmt; Tauri v2 fordert für den Kern gleiche Minor-Version.
- **Store-Plugin:** `tauri-plugin-store` (Rust) = **2.5.0**, `@tauri-apps/plugin-store` (npm) = **2.5.0**. Exakte Versionen in `Cargo.toml`, `Cargo.lock`, `package.json` und `package-lock.json` synchronisiert.
- Die Freigabebereiche in `src-tauri/capabilities/desktop.json` und `mobile.json` bleiben unverändert; keine pauschalen Dateisystemrechte.
- Die ursprüngliche JavaScript-Plugin-Abweichung von PR #89 wurde **im bestehenden PR** und ohne zusätzlichen PR bereinigt.

### 📋 Offene Arbeit

**Nach den vier Merges verbleiben 11 PRs, sämtlich als Draft:** #79, #80, #81, #82, #83, #84, #85, #88, #93, #94, #95. Diese werden nicht automatisch integriert; Änderungen an gemeinsamen Workflows, Source-Contracts, README/TODO und Such-/Exportmodulen müssen vor neuer Freigabe koordiniert werden.

> 🟠 **Kein Stable-Release:** reale Kubuntu-Endprüfung, Lizenzentscheidung und finale Nutzer-Endabnahme bleiben ausdrücklich offen. Der Nutzer nimmt erst den vollständig geprüften, eingefrorenen Abschlussstand ab. CI-Nachweise gelten nur für den jeweils benannten Commit; Dokumentations-Commit benötigt eigenen Push-Quality-Nachweis.

<!-- QA_BUNDLE_DRAFT_93_20261110 -->
### 🟠 Konsolidierter QA- und Starter-Sicherheitsentwurf #93 · 10.11.2026

**Nur PR-Entwurf; nicht in `main` integriert, keine Releasefreigabe.**
Im bestehenden PR #93 werden die Änderungen aus den bisherigen Entwürfen **#84** und **#85** zusammengeführt, ohne neuen PR:

- **#84 – npm-Reparatur:** Erstinstallation und Fehlerreparatur verwenden ausschließlich `npm ci --ignore-scripts --no-audit --no-fund`; ohne `package-lock.json` sicherer Abbruch. Die Zustimmung des Nutzers bleibt erforderlich; Negativtests sichern Fehlerpfade.
- **#85 – Hardening:** Die vorhandenen Auswahl-Regressionen `tests/result-selection.test.mjs` laufen zusätzlich verbindlich in der GitHub-Hardening-CI. Ein Quellvertrag schützt diesen Aufruf.
- **#93 – lokale Verifikation:** `verify.sh` führt sämtliche Node-Regressionen `tests/*.mjs` und vorhandene Rust-Prüfungen aus. Isolierte Befehls-Doppelgänger testen den kontrollierten Abbruch ohne falschen Erfolg.

Vorbereitung: Ursprungsdateien seit ihren damaligen Basis-Commits unverändert, daher inhaltlich konfliktfrei mit dem aktuellen `main` kombinierbar. **Erneute Quality/Hardening-CI auf exakt diesem konsolidierten Commit ist Pflicht.** Bisherige ältere CI-Ergebnisse gelten nicht als neuer PASS.

Entwürfe #84/#85 werden erst bei nachgewiesener inhaltlicher Gleichwertigkeit und erfolgreicher Gesamt-CI als ersetzt gekennzeichnet. Bis zur gesonderten Freigabe bleiben alle Änderungen in einem Entwicklungszweig. Kubuntu-Endabnahme und Lizenz-/Releaseentscheidung weiterhin offen.


### ✅ Nachprüfung: ersetzt statt unkontrolliert gemergt (10.11.2026)

- Auf konsolidiertem Commit `00c0ef1519c7f02a6c34db4436aa5c1ab0f67e17`: GitHub-Quality (Frontend, Rust, Golden Reference) und Autonomous-Hardening **4/4 SUCCESS**; sämtliche Änderungen aus #84/#85 wurden auf Blob-/Testebene vollständig nachgewiesen.
- Die alten Entwürfe **#84 und #85 sind geschlossen (SUPERSEDED), ungemergt**. Ihr Code und die neuen Schutztests liegen gesammelt in **#93**, der weiterhin ausdrücklich ein **Entwurf** bleibt.
- Aktuell **9 offene PRs**, alle Entwürfe: **#79, #80, #81, #82, #83, #88, #93, #94, #95** (zuvor 11). Keine Funktion aus #93 wurde nach `main` übernommen.
- Dieser Dokumentationsnachtrag besitzt einen eigenen neuen Commit und benötigt **erneut** passende GitHub-CI, bevor er als vollständig geprüft gelten kann. Kein Stable-Release, keine Nutzer-Endabnahme.

**Prüfrobustheit (02.11.2026, Entwurf):** Der Zeitzonen-Regressionstest für die Trefferstatistik begrenzt seine eigenen Node-Unterprozesse auf 30 Sekunden. Ein zusätzlicher Negativtest prüft, dass ein blockierter Unterprozess mit `ETIMEDOUT` endet und nicht als erfolgreicher Test zählt. Die reale Kubuntu-Endabnahme bleibt offen.

### Unicode-Schutz bei Suchbegriffen (Entwurf 03.11.2026)

Bei einer direkten Suche und beim manuellen Speichern einer Suchvorlage werden isolierte, ungültige UTF-16-Surrogatzeichen abgewiesen. Ohne diese Prüfung würde JavaScripts `TextEncoder` solche Zeichen unbemerkt durch das Ersatzzeichen U+FFFD ersetzen, sodass der tatsächliche Suchbegriff vom eingegebenen abweicht. Gültige Emojis, andere Unicode-Schriften und die bisherige 4.096-Byte-Grenze bleiben erhalten. Der neue Regressionstest `tests/search-query.test.mjs` läuft im Frontend-Qualitätsablauf. Importierte Altvorlagen werden beim Laden noch nicht auf diese Zeichen geprüft; die Suchausführung verweigert sie sicher. Diese Änderung ist nur im PR-Entwurf, nicht in `main`; die reale Kubuntu-Endabnahme bleibt offen.

### Konsolidierte PR-Bereinigung (08.12.2026)

Die verbleibenden Entwicklungsentwürfe #93, #94 und #95 werden in #93 gemeinsam geprüft. Die ursprünglichen Änderungen und Regressionstests bleiben erhalten. #94 und #95 bleiben bis zum nachgewiesenen Merge und der Integrationsprüfung offen; historische CI-Ergebnisse sind keine Freigabe des neuen Sammelcommits. Kein Stable-Release; Kubuntu-Endabnahme ausstehend.

### PR-Bereinigung und Tauri-Synchronisierung (08.12.2026)

Alle 17 ursprünglich offenen PR-Inhalte sind über Einzel- und Sammel-Merges integriert. #93 enthält #94/#95 (Inhaltsnachweis und Push-Quality 48075266438); #108 enthält die ursprünglichen Updates #98/#99/#100/#103/#105/#106 (Push-Quality 48077414101). #104 führt CLI 2.13.0 mit expliziten Linux-Bundlezielen DEB, RPM und AppImage ein (Merge b5d8a04, PR-CI erfolgreich, Push-Quality noch ausstehend). Die nachgerückten Updates #99 (Vite 8.4.1) und #103 (API 2.13.0) sind davon getrennt.

#103 / #109: GTK-Konflikt im isolierten Cargo-Lauf 48085203076 reproduziert; Dialog 2.9.0 beseitigt die Auflösungsblockade. Cargo- und npm-Lockdateien aus erfolgreichen Läufen 48085460566 und 48085896105 übernommen und anhand der Git-Blob-Kennungen verifiziert. Rust-Mindestversion 1.92; Tauri/API 2.13.0, Build 2.8.0, Dialog Rust/JS 2.9.0. Neue gemeinsame Quality-/Hardening-Prüfung sowie main-CI und reale Kubuntu-Paketierungs-/Endabnahme stehen aus. Keine Releasefreigabe.

**CI-Infrastruktur-Korrektur:** Hardening-Läufe 48084677043/48086289436 wurden nach rund 30 Minuten beim Ubuntu-Paketdownload abgebrochen, alle eigentlichen Gates übersprungen; Quality beider Einzel-PRs erfolgreich. #103 bündelt nun den feldgenau abgeglichenen Vite-8.4.1-Stand aus #99 und Tauri 2.13. Runnerlokale APT-Spiegelkorrektur, 15-s-Netzwerk-Timeout, zwei APT-Retries, 10-min-Installationsschritt; Gesamtlimit 30 min, Paketliste und Sicherheitsgates unverändert. Gemeinsame CI und Nachweis auf main erforderlich; #99 erst nach Inhaltsnachweis schließen.

CI-Nachtrag: Hardening 48097494958 lief trotz erster Korrektur weiter über us-east-1.ec2.archive.ubuntu.com und erreichte das 10-min-Schrittlimit; Quality 48097495024 PASS. Zweiter gezielter Patch erfasst aktive .list- und .sources-Dateien auf dem temporären Runner, prüft verbliebene EC2-Spiegel und setzt APT-Timeouts auch explizit. Joblimit 30 min, Schrittlimit 10 min, Signaturprüfung und Testumfang unverändert. Neue CI ausstehend.

### Nächste Iteration: Nutzerauftrag 08.12.2026
Die Anforderungen NI-20261208-01 bis -08 sind in `Nutzer-Input-Agents.md` und `todo.txt` mit Abnahmekriterien erfasst. Bestehende Trefferstatistik und Vorlagen werden erweitert; echte Bild-/PDF-Vorschau, responsive Fenster, separates Trefferfenster, Live-Ressourcen, Sortierung und sichere Papierkorbaktionen sind geplant. Erster Draft-Patch ergänzt zustimmungsbasierte lokale Node-24-Installation ohne Ersatz des System-Node; SHA256-Prüfung gegen offizielles HTTPS-Manifest, x64/arm64. Tests/Integration noch offen. Keine Releasefreigabe.

Node-Bootstrap: zusätzlich isolierter Archiv-Erfolgspfad mit Wiederverwendung, falsche SHA256, falsche Laufzeitversion und Offline-Fehler als Tests implementiert; Download nutzt nach Manifestprüfung eine feste Release-URL, Laufzeitversion wird vor Veröffentlichung geprüft. Startprotokoll zeigt Architektur, CPU-Kerne, verfügbaren RAM/SWAP und Projektdatenträger. Tests noch nicht als PASS bestätigt.

NI-20261208-04: Starter-Vertragstests auf bc35490 im Frontend-Job 147710958996 (Quality 48132114630) erfolgreich, einschließlich simulierter Node-Erstinstallation, Wiederverwendung und Fehlerfälle. Neuer Teilpatch liest Rust-Mindestversion aus Cargo.toml, prüft Cargo und Compiler, installiert nach Zustimmung stable per rustup und setzt RUSTUP_TOOLCHAIN nur für diesen Start; kein globaler Default-Wechsel. Vier zusätzliche Rust-Vertragstests; neue CI noch ausstehend.

NI-20261208-08: erster Linux-Rastervorschau-Patch: PNG/JPEG über binäres Tauri-IPC (Response, keine Asset-Scope-Erweiterung), freigegebene Root-/Pfadschlüssel, O_NOFOLLOW/O_NONBLOCK und /proc/self/fd-Abgleich vor dem Lesen; max. 4 MiB/16 MP/8192 je Kante, APNG ausgeschlossen, nur ein Bildabruf gleichzeitig und neueste Auswahl, Objekt-URL-Freigabe. Bereits transitiv gelocktes libc 0.2.189 direkt Linux-spezifisch referenziert, keine neue Crate-Version. Headerstrukturtests und Pfadnegativtests ergänzt. Browserdecodierung/echte Fixtures, PDF/WebP/große Fotos, vollständiger I/O-Watchdog und reale Kubuntu-Abnahme offen. Rust-Starter-Vertragstests auf af52901 im Job 147712138933 erfolgreich; neue CI ausstehend. REQUIRES #99/#103 und kontrollierter Cargo-Lock-Abgleich.

NI-20261208-08: Frontend-Quality auf 6e0a7bd erfolgreich (Job 147714608497); Rust/Golden/Hardening noch nicht bestätigt. Bildfehler werden jetzt bei Rerender dauerhaft angezeigt und bei Auswahlwechsel zurückgesetzt. Drei Playwright-Tests für echte per Canvas erzeugte PNG/JPEG-Bilddaten, Objekt-URL-Freigabe, defekte/verweigerte Vorschau und übersprungene Zwischenwahl ergänzt. Browser-Evidence noch offen; keine Behauptung realer Tauri-Decodierung.

NI-20261208-07/08: Quality Frontend/Golden auf eaa614c erfolgreich; Hardening 48133540902 erreichte TIEF nach erfolgreicher APT-Installation, Rustfmt-Diff in image_preview.rs anhand Log exakt übernommen (kein Test-PASS für neuen HEAD). Direkte Vorschau-Buttons Kopieren/Verschieben nutzen vorhandenen geprüften Zielordnerdialog und Rust-Dateiaktionspfad; bestätigter Root und Einzeltreffer werden eingefroren, veränderte Auswahl blockiert, erneuter Start nach Erfolg gesperrt. Zwei Mehrfachauswahl-Playwright-Tests ergänzt, URL-Freigabetest prüft nun Bilddecodierung statt CSP-blockierbarem fetch. Papierkorb/Restore bleiben gesonderte P0-Aufgaben. Neue CI ausstehend; #99/#103 weiterhin REQUIRES.

NI-20261208-07: TypeScript-Gate 48134256641 / Job 147718350332 meldete TS2532 in Vorschau-Dateiname (noUncheckedIndexedAccess). Explizit geprüfte Preview-Referenz statt ungesichertem Arrayzugriff eingesetzt; keine Änderung der Aktionsziel-Auswahl. Neue CI ausstehend.

Integrationscheckpoint 08.12.2026: #103 mit Quality 48134017618 und Hardening 48134017857 PASS, Squash-Merge ab9765d; sieben geänderte Blobs exakt auf main bestätigt. #110 wird ohne Force-Push mit main zusammengeführt. Tauri 2.13/Dialog 2.9/Vite 8.4.1 und Rust-Mindestversion 1.92 bleiben erhalten; nur direkte libc-Referenz der Vorschau im Cargo-Lock ergänzt. Historische TODO-Einträge beider Zweige bleiben vollständig erhalten. Push-Quality auf main und kombinierte neue CI erforderlich.

NI-20261208-09 | Nutzerauftrag: intelligenter 1-GB-Cache für Bildvorschauen und weitere Inhalte. Erster Linux-Draft: private anonyme temporäre Datei unter Tauri-App-Cache, maximal 1.000.000.000 Byte (238 Slots à 4 MiB), keine Vorallokation, LRU-Verdrängung, RAM nur Metadaten plus einzelne Nutzdaten, 256 MiB freie Speicherreserve; Quelle muss vor jedem Hit erneut geöffnet und per Pfad/Geräte-/Inode-/Größe-/mtime-/ctime-Schlüssel geprüft sein; Fehler/kein Platz → Direktvorschau, keine Originaländerung. Cache bleibt sitzungsbezogen, keine persistente Kopie nach Prozessende. Bereits gelocktes tempfile 3.27.0 direkt referenziert. Zwei isolierte Cache-Tests ergänzt, neue CI ausstehend.

NI-20261208-09: Frontend und Golden auf 00d1384 PASS (Jobs 147725631281/147725879881); Quality-Rust 147725630406 und Hardening 147725631645 stoppten bei Rustfmt. Exakten Formatdiff umgesetzt. Cache-Tests verwenden nun gezielt injizierten freien/knappen Speicher statt einer unkontrollierten Mindestreserve auf dem CI-Host. Zusätzliche Tests prüfen leere Cache-Datei ohne Vorallokation, Speicherknappheit ohne Verdrängung, tatsächlichen Rasterzugriff bei Cache-Hit sowie ausgetauschte/entfernte Quelle. Neue CI ausstehend; Papierkorb bleibt P0, noch keine Datenmutation implementiert.

NI-20261208-07/09: CI 48136919960, Rust-Job 147727806026 meldete ausschließlich Rustfmt-Formatierung der PNG-Testdaten/Leerzeile; Logdiff exakt übernommen. Sicherheitsgrundlage für Papierkorb: Unix-Dateiidentität (Gerät, Inode, Größe, mtime/ctime inkl. Nanosekunden) bereits aus Scan-Metadaten verlustfrei als String übertragen. Bestehende Copy/Move/ZIP-IPC prüft Identität und Anzahl vor Zielwahl, danach vor Ordneranlage und im Transfer-Preflight; bestehende Root-/Symlink-Grenzen unverändert. Isolierter Austausch-Negativtest und UI-Transportvertrag ergänzt. Auf Nicht-Unix keine starke Identität (null), noch keine Papierkorb-Mutation oder Restore. Neue CI ausstehend.

NI-20261208-07/09: Clippy 48137780077/147730838425 bemängelte konstante Assertion; in Compilezeitprüfung umgewandelt. Linux-Systempapierkorb erster Draft: nur einzelner Vorschautreffer mit Root/Identität, native zweite Bestätigung (Tauri Dialog), GIO File::trash mit Cancellable (120 s Abbruchanforderung, kein garantierter harter I/O-Abbruch), kein Delete-Fallback/kein Retry, Such-/Aktionssperren, Quellpfad-Nachprüfung. Bereits gelocktes gio 0.22.11 direkt referenziert. Zwei isolierte Rust-Vertragstests mit injizierter nativer Operation und drei UI-Adaptertests. Native GIO-Kollisions-/Datenträger-/Restore-Tests und eigene Wiederherstellung offen; zunächst manuell via System-Dateimanager. Pfadbasierter GIO-Aufruf kann Identität nicht atomar an Rename binden; Rennen zwischen letzter Prüfung und nativer Aktion bleibt offene Sicherheitsprüfung. Kein Release. Docs: https://docs.gtk.org/gio/method.File.trash.html und https://tauri.app/plugin/dialog/ .

NI-20261208-07: Rustfmt-Gate auf 0c545bc (48138999047/147735132508 und 48138999033/147735131973) beanstandet ausschließlich Modulreihenfolge; exakt korrigiert. Frontend und Golden PASS auf altem HEAD, neuer HEAD nicht abgenommen. Wiederherstellung bleibt gesperrt bis nachgewiesene Zuordnung eines konkreten Papierkorbeinsteigs und kollisionssicherer Restore; keine heuristische Rückverschiebung anhand Dateiname. Native GIO-Tests offen.

NI-20261208-07: Checkpoint d1c8987 Quality 48139662025 und Hardening 48139661787 PASS. Neues privates Linux-Recovery-Journal vor bestätigter GIO-Mutation: eindeutige Sitzungs-ID, verlustfreie Pfadbytes, Quellidentität, pending/trashed_unresolved/needs_review; create_new, 0600/0700, fsync, atomarer Statuswechsel. Journalfehler vor Mutation blockiert Aktion; nach Mutation unklarer Zustand ausdrücklich gemeldet, kein Retry. Keine automatische Wiederherstellung ohne eindeutige native Papierkorb-ID. Zwei isolierte Tests. Neuer HEAD noch nicht abgenommen; Aufbewahrungs-/Bereinigungsregeln, sichere Verzeichnis-FD-Verankerung, native Zuordnung und Restore bleiben offen.

NI-20261208-07: Journal-HEAD 80fa7b2 Frontend/Golden PASS; Rustfmt-Fehler belegt durch 48140947903/147742081958 und 48140947906/147742080658. Beide Formatdiffs exakt umgesetzt. Journal-Verzeichnis wird zusätzlich unmittelbar mit Modus 0700 angelegt statt nachträglichem chmod, um ein Zugriffsfenster zu vermeiden. Neuer HEAD noch nicht getestet. Native Zuordnung/Restore weiterhin offen; keine automatische Rückverschiebung.

NI-20261208-07: Read-only home-trash candidate discovery integrated into journal. Held source descriptor (regular file, one link, exact search identity), match device/inode/size/mtime plus exact percent-decoded absolute original path in bounded .trashinfo, reject ambiguous/unsupported entries, no filename-only match; scan max 4096 entries / soft 2s between filesystem calls. Candidate identity and path persisted only on successful trash, no restore authorization yet. External-volume trash, atomic restore, journal directory FD anchoring and native end-to-end tests still open. Two isolated tests. Spec https://specifications.freedesktop.org/trash/latest/. New CI pending.

NI-20261208-07: Erster Rücksicherungs-Draft, Button im noch offenen Papierkorb-Aktionsdialog. Native Bestätigung, freigegebener Suchort und eindeutiger privater Journal-Kandidat, erneute Inode-/Pfad-/Identitätsprüfung, 8-GB-Grenze, sequentielle 64-KiB-Kopie, byteweise Nachprüfung, Zielordner-FD, atomare persist_noclobber-Veröffentlichung, fsync, Abbruchprüfung. Papierkorbeintrag bleibt absichtlich erhalten; wiederhergestellte Kopie erhält normale Dateirechte, nicht alle Metadaten. Journalstatus recovered_copy; keine endgültige Entfernung. Isolierter Test für Abbruch, Kollision, Erfolg und Wiederholung; UI-E2E und echte Systempapierkorbtests offen. Kein Restore aus externem Papierkorb oder nach Dialogschluss; keine pauschalen Scopes. Restliche Pfadrennen, I/O-Timeouts, Journal-Verzeichnisverankerung und Aufbewahrung offen. Neuer HEAD nicht freigegeben.

NI-20261208-01: Erste echte One-Click-Suchvorlagen in Einstellungen: Kamerafotos (Bildtyp plus Kamera-Präfix/Fotoordner, kein EXIF), alle Bilder, PDF exakt per Endung, Audio und Dokumente. Eigenes typisiertes IPC-Feld, explizite leere Suchwörter nur für Built-ins, keine Mischung mit anderen Filtern, keine automatische Root-Freigabe, bestehende Suchwörter/gespeicherte Vorlagen unverändert; Filter vor Metadaten, bisherige Abbruch-/Ergebnisgrenzen bleiben. Zwei Rust-Tests plus UI-Test ergänzt. Direktzugriff auf Hauptansicht, Größen-/Altersprofile, RAW/HEIC-Erweiterung und CI offen. Vorheriger HEAD 252c0e0 Frontend/Golden PASS, Rust/Hardening zum Prüfzeitpunkt noch laufend. Wiederherstellung weiterhin Draft.

NI-20261208-01: Schnellzugriff über vorhandenen Vorlagen-Chip nach bestätigter Ordnerwahl (unverändertes leeres Referenzlayout, Fokus auf erste Schnellvorlage, während Suche/Dateiaktion deaktiviert). Erweitert Bildklassifikation um HEIC/HEIF/AVIF und DNG/CR2/CR3/NEF/NRW/ARW/RAF/ORF/RW2/PEF/SRW; Erkennung nur per Endung und Kamerafoto-Heuristik, keine neue native Bilddekodierung. Rust- und UI-Test erweitert. CI auf 0f7f653: Frontend PASS, übrige Gates bei Prüfung laufend. Neuer HEAD ungetestet; Größen-/Altersprofile und Abschlussprüfung offen.

NI-20261208-01/-07: Rustfmt-Gate auf 0f7f653 (Quality 48143782569, Rust 147752147157) meldet Formatabweichungen in lib.rs und trash_lookup.rs; acht protokollierte Hunks auf d4bc5d5 übertragen, neue RAW-Tests erhalten. Frontend und Golden auf 0f7f653 PASS. Größen-/Altersprofile bis zum Wiedererreichen der Rust-Gates zurückgestellt; keine neuen Funktionsänderungen in diesem Patch. Neuer HEAD noch nicht abgenommen.

NI-20261208-01/-07: zusätzlicher RAW-CR3-Test-Formatdiff auf d4bc5d5 (Quality 48144220020 / Rust 147753690633) belegt und exakt korrigiert; acht frühere Hunks bereits in d91fadc enthalten. Frontend auf d91fadc (48144716039 / 147755672773) PASS, Rust und Golden zum Abfragezeitpunkt laufend. Neue SHA noch nicht geprüft. Keine Funktionserweiterung bis zum Wiedererreichen des Rust-Gates; Größen-/Altersprofile bleiben in der Queue.

NI-20261208-01: Drei Metadaten-Schnellvorlagen ergänzt: ab 100.000.000 Bytes (100 MB), in den letzten 7×24 h geändert, seit mindestens 365×24 h unverändert. Referenzzeit einmal pro Scan; unbekannte/zukünftige Änderungszeiten ausgeschlossen, kein Ersatz durch ctime/Erstellungszeit. Keine zusätzlichen Dateiöffnungen, bestehende Root-Freigabe/Abbruch/Trefferlimit bleiben; zwei Rust-Tests (Grenzwerte, Sparse-Datei im isolierten Testordner) und ein UI-IPC-Test. Quality 48145116957 auf 8c5ea86 PASS. Hardening noch nicht abgeschlossen beim Planstart; neuer Patch ohne Freigabe. Grenzwerte bewusst als einfache Standardprofile gewählt, frei konfigurierbare Werte später.

NI-20261208-06: 16 Sortiermodi (Name, Größe, Änderung, echte Erstellung, Ordner, Dateiendung, numerische UID, direkte Ordnertreffer; je ↑/↓). Rust liefert Erstellungszeit nur bei OS-Unterstützung, Unix-UID ohne NSS/Netzabfragen, verlustfreien Ordnerschlüssel; fehlende Datums-/UID-Werte in beiden Richtungen am Ende. Deterministische Tie-Breaker, Intl.Collator einmalig; normale Modi weiterhin inkrementeller Merge. Ordnertreffer zählen angezeigte Treffer je unmittelbarem Elternordner, nicht Gesamtdateien, und werden bei Batches/Entfernung neu sortiert. Vorschau zeigt Datum/UID nur für ausgewählte Datei. Ein Rust- und ein UI-Test ergänzt. Namensauflösung, Performance-Messung für sehr große Count-Sort-Suchen und volle CI offen. Vorheriger HEAD be6fd18 Rust/Frontend PASS bei Planstart, übrige Gates laufend.

NI-20261208-05: Linux-Basis der Prozessressourcenmessung separat auf Sortier-Checkpoint 9e0809d vorbereitet. Fest definierte /proc/self/status und /proc/self/io, je 64 KiB Leselimit, Prozess-CPU-Uhr, monotone Zeitdifferenzen, 1-s-Cache, unbekannt statt Null bei fehlenden Werten; CPU in Prozent eines logischen Kerns (mehr als 100% möglich), RSS/VmSwap sowie tatsächliche Storage-Read/Write-Raten. Keine Unterprozesse oder zusätzliche Dependencies, keine Dateipfade aus IPC. Drei Unit-Tests; zunächst nur Rust-Hauptprozess, nicht gesamter WebView-Prozessbaum. UI-Polling nur sichtbar, UI-Anzeige, Kindprozesse und echte native Messung/CI noch offen. Keine Freigabe und keine Integration in PR vor Sortier-Gates.

NI-20261208-05: kompakte Linux-Liveanzeige im Fensterkopf (CPU/RAM; Details mit SWAP und I/O), 2-s-Takt, nur eine laufende Anfrage, Pause bei document.hidden, native Minimierungsprüfung vor Messung, Fehler-Backoff bis 30 s, Abbau bei pagehide, keine Messwerte erfunden. Prozent pro logischem Kern; MiB/MiB/s. Kein zusätzlicher Fenster-Capability-Scope. Browser-Test für Werte und unterdrückte Abfrage bei nicht sichtbarem Mock-Fenster. Nur Hauptprozess; native WebView-Minimierung/Layouts und Prozessbaum noch offen. Sortier-Checkpoint 9e0809d: Quality 48147854579 und Hardening 48147854578 vollständig PASS. Ressourcenbasis und UI gemeinsam als Draft zur Prüfung.

NI-20261208-05: Rustfmt-Diagnose auf bb05bc7 (Quality 48162573621 / Rust 147818744754) exakt korrigiert: mehrzeiliger read_bytes-Test. Frontend und Golden PASS auf bb05bc7; Rust/Hardening fehlgeschlagen. Keine Funktionsänderung im PR-Korrekturpatch. Separater Prozessbaum-Draft e5dc865 bleibt erhalten; vor Übernahme muss die Korrektur in dessen Basis übernommen werden. Neuer HEAD ungeprüft.

NI-20261208-05: Prozessbaum-Messung vorbereitet. Rekursive Linux-/proc/task/children-Abfrage eigener Nachkommen, höchstens 64 Prozesse/256 Threads und kooperatives 100-ms-Budget; PID+Startticks und Elternbeziehung geprüft, kein globaler /proc-Scan. Unvollständige Snapshots verwerfen, Hauptprozess als klar gekennzeichneter Rückfall. RSS-Summe kann geteilten Speicher mehrfach zählen. CPU/I/O-Deltas nur bei identischem Prozesssatz und Zeitfenster <=10 s, neue/verschwundene Prozesse führen zu unbekannten Raten; kurzlebige/reparentete Prozesse können fehlen. Zwei Parser-/Delta-Unit-Tests, bestehender UI-Test angepasst. Keine zusätzlichen Dependencies. Native KDE-Abnahme und Messgenauigkeit/Overhead bei Last offen. Vorheriger HEAD bb05bc7 Frontend PASS, übrige Gates laufend; Patch separat bis zur CI-Abnahme.

NI-20261208-05: Prozessbaum-Patch e5dc865 auf korrigierten HEAD 214803c übertragen, belegten rustfmt-Fix erhalten, unnötige Vec-Testallokation entfernt, auch Hauptprozess-Raten nach >10 s Pause auf unbekannt gesetzt. Prozessmessung läuft über spawn_blocking außerhalb UI-Thread. Prozessbaum als best-effort (64 Prozesse/256 Threads/100 ms kooperativ); RSS kann gemeinsamen Speicher mehrfach zählen. Quality auf 214803c vollständig PASS; neue SHA ungetestet. Hardening vor Integration abfragen. Kein Merge in main.

NI-20261208-03: Native Rahmen-Resize-Griffe an vier Seiten und vier Ecken implementiert; primäre Maus-/Stiftgeste delegiert genau einmal an Tauri startResizeDragging, keine Koordinatenberechnung, keine Touch-/Rechtsklick-Auslösung, keine Interaktion bei offenem Modal. Desktop-main erhält ausschließlich core:window:allow-start-resize-dragging (Tauri-Dokumentation https://v2.tauri.app/reference/javascript/api/namespacewindow/#startresizedragging); Mobile unverändert. Transparente CSS-Griffe, unveränderte Mindestgröße 620×420 und Referenzgröße 768×512. Zwei UI-Tests für Richtungen/Sperren/Browser-Fallback. Vorheriger HEAD ca65a71 Quality 48163920720 und Hardening 48163920746 PASS. Neue CI und reale KDE/Wayland-Resize-Abnahme ausstehend; Innen-Splitter folgen.

NI-20261208-03: TypeScript-Gate auf ad7ed13 (Quality 48164743817, Frontend 147826449315; Hardening 48164743596) meldet TS18047/TS2339 in window-resize.ts:13. Ereignisziel lokal gebunden und vor Callback auf HTMLElement eingegrenzt. Rust auf ad7ed13 PASS, Golden übersprungen; neue SHA ungetestet. Kein zusätzlicher Scope.


NI-20261208-03: Checkpoint ece2cea Quality 48168074186 und Hardening 48168074116 PASS. Erster Innen-Splitter für die Vorschau: vorhandener Zwischenraum, Maus/Stift/Touch per Pointer Capture, Tastatur (Pfeile, Home/End, Enter-Reset), Doppelklick-Reset, Breitenbegrenzung für Trefferliste und Vorschau; mobile Einspaltenansicht unverändert. Nur lokaler Layoutzustand, keine neuen Rechte oder Speicherung. Playwright-Test für Tastatur, Ziehen, Grenzen, Reset und Mobile ergänzt. Vertikaler Innen-Splitter, Themes/Zoom/echte Wayland-Prüfung sowie CI des neuen HEAD offen; keine Freigabe.


NI-20261208-03: Vertikaler Innen-Splitter zwischen Bild-/Textvorschau und Metadaten vorbereitet; gemeinsame Pointer-/Tastaturlogik für beide Achsen, 64 px Medienminimum und 96 px Metadatenreserve bei ausreichender Fensterhöhe, Skalierungsfaktor anhand Border-Box, kein zusätzlicher Grid-Track, kein IPC und keine Persistenz. Pfeile, Home/End, Enter und Doppelklick; mobile Stapelansicht unverändert. Playwright-Test für Grenzen, Reset, vier Themes und Maus ergänzt. REQUIRES grüne Quality und Hardening auf 330cfa4 vor Übernahme in PR #110. Neuer Commit noch nicht getestet; native Wayland- und Zoom-Abnahme offen. Keine Releasefreigabe.


CI-Blocker 08.12.2026: Hardening 48169978904 / Job 147845013727 auf 725645d FAIL vor eigentlichen Tests, APT-Pakete über http://azure.archive.ubuntu.com; nach 10 Minuten Schritt-Timeout (letzter großer Download libwebkit2gtk-4.1-0). Quality 48169979336 vollständig PASS. Korrektur: bestehende EC2-Spiegelnormalisierung auf Azure erweitern, aktiven .list/.sources-Bestand prüfen, offizielle HTTPS-Quelle archive.ubuntu.com; Paketliste, Signaturprüfung, Netz- und Schrittlimits sowie vollständiger Testumfang unverändert. Neue CI erforderlich; kein PASS aus dem Timeout. Checkpoints 68b1d08 → 055d3a6 → 9773af5 unverändert gesichert, nach grünem neuen HEAD kontrolliert auf diesen Stand übertragen, kein Fast-forward über abweichende Historie.


NI-20261208-02: Separates Trefferfenster, erster isolierter Baustein: read-only Seitenprojektion (64 Treffer je Anfrage, bestehendes 20.000-Limit), Sitzung/Revisionsabgleich vor Datenzugriff, ungültige Offsets ablehnen, Auswahl/Vorschau/Teilergebnisstatus übernehmen, Anzeigetexte begrenzen und Kürzung markieren. Keine Pfadschlüssel, Dateidentitäten oder Aktionsrechte übertragen; Position ist ausdrücklich keine Aktions-ID. Zwei Tests für 20.000 Treffer, veraltete Anfragen, Seitengrenzen, sensible interne Schlüssel, Unicode und unbekannte Metadaten. Noch nicht mit Hauptzustand oder nativem Fenster verbunden. REQUIRES vollständige grüne CI auf 725645d, dann neuer HEAD; native Capability, Datenkanal, UI und Aktionen folgen. Keine Freigabe.


NI-20261208-02: Zweiter isolierter Baustein: zentrale read-only Seitenautorität in src/result-window-state.ts und main.ts verdrahtet, keine zweite Trefferliste; Sitzung bei Suchort-/Suchwechsel erneuert, Revisionswechsel bei synchroner Ergebnisdarstellung, Tastaturvorschau und unmittelbar bei eingehenden Batches auch ohne RAF/minimiert. Konservativ können auch unveränderte Render-Aufrufe eine Revision erneuern. Test für Auswahl, Vorschau, Sortierung, Suchende und neue Sitzung. Keine Fenster-/IPC-/Aktionsrechte, keine neue Speicherung. REQUIRES grüne Gates auf 725645d und 68b1d08 vor Übernahme; neuer separater Checkpoint ungetestet. Native Fenster-/Datenkanal-Implementierung und tatsächliche Mehrfenster-Races offen.


CI-Blocker 08.12.2026: 83d2fbe Quality 48174312289 PASS; Hardening 48174312294 / Job 147860154221 FAIL vor Tests durch APT-Schrittlimit. Log belegt `Get:1 file:/etc/apt/apt-mirrors.txt Mirrorlist` und weiterhin HTTP-Azure-Downloads (70,2 MB, bis Get:210). Vorherige Normalisierung verfehlte die indirekte Mirrorlist. Korrektur erfasst zusätzlich genau diese Datei auf dem ephemeren Runner; bestehende sed-/grep-Regel, Signaturprüfung, Paketliste und 10-/30-Minuten-Limits unverändert. Eigene CI erforderlich. Gesicherte Folgepatches 67072bb → 0f60f1f → 7570938 → 5d0bfaf müssen nach bestandenem Gate auf den korrigierten Stand übertragen werden; kein Verlust und kein ungeprüfter Merge.


NI-20261208-02: Sicherheitsvoraussetzung vor nativem Zweitfenster umgesetzt (Draft): Tauri-AppManifest listet alle 18 registrierten App-Kommandos explizit, beide bestehenden main-Capabilities erhalten exakt diese bisherigen Rechte, keine zusätzlichen Plattform- oder Pluginrechte, kein neues Fenster. Source-Contract vergleicht Handler/Manifest/Capabilities und exaktes main-Label, keine Remote-/Webview-Ausweitung. Tauri-Dokumentation https://v2.tauri.app/security/capabilities/ bestätigt, dass App-Kommandos ohne Manifest standardmäßig fensterübergreifend verfügbar sind. Noch keine native ACL-Laufzeitprüfung; reale Ablehnung aus Zweitfenster und Hauptfenster-Regression erforderlich. REQUIRES grüne Gates der vorherigen Checkpoints; neuer isolierter Commit ungetestet, keine Freigabe.


CI 08.12.2026: 2cf3f6e Quality 48177595727 und Hardening 48177595567 FAIL ausschließlich am rustfmt-Schritt in build.rs (Jobs 147871656803/147871655500). APT-Installation, Frontend, Golden und SCHNELL-Verträge erfolgreich; nach fmt keine Aussage über Clippy/Rust-Tests. Exakte rustfmt-Diagnose auf unveränderte Datei angewandt, keine Änderung der Befehle/ACL. Neue vollständige CI erforderlich. Gesicherte Folgepatches bleiben erhalten und müssen den Formatfix beim Übertragen übernehmen.


NI-20261208-02: natives Fenstergerüst (isolierter Draft) mit festem results-Label und lokaler results.html, Vite-Multi-Page-Build, nativem Rahmen/Größenverstellung, vorhandenes Fenster fokussieren, Schließen bei zerstörtem Hauptfenster; ausschließlich main/desktop darf den neuen async Rust-Befehl aufrufen. Kein generischer Fenstererstellungszugriff, kein IPC-Recht für results, kein Skript oder Pfad in der URL. Gemeinsame Theme-Tokens und ausdrücklicher Nicht-verbunden-Zustand; noch kein Bedienknopf, keine Treffer und keine Aktionen, bis ein sicherer gezielter Datenkanal steht. Source-Contracts ergänzt. Offizielle Referenzen: https://v2.tauri.app/learn/security/capabilities-for-windows-and-platforms/ und https://v8.vite.dev/guide/build . Keine neuen Dependencies. REQUIRES grüne Gates von 0eb3ca6, 83d2fbe und 67072bb, danach eigener CI-/nativer Mehrfenster-Nachweis. Kein Release.

NI-20261208-02: Fenstergerüst auf korrigierten Format-Stand d55e2b3 übertragen; neue open_results_window-Berechtigung in exakt der von CI geforderten AppManifest-Formatierung ergänzt. Mobile-Entry-Point-Attribut auf run() korrigiert (keine Änderung der Desktop-Rechte). Quality 48178418914 PASS auf d55e2b3; Hardening 48178418911 noch nicht bestätigt. Offizielle Tauri-Capability-Dokumentation und Vite-8-Multi-Page-Dokumentation erneut geprüft. Isolierter Folgecheckpoint; native Kompilierung und Mehrfenster-Nachweis noch offen.


NI-20261208-02: Vorbedingung für begrenzten Datenkanal umgesetzt: sämtliche fünf bestehenden Rust-Such-/Dateiaktionsereignisse explizit mit EventTarget::webview_window("main") adressieren; passende JS-Listener verwenden denselben expliziten Target-Typ, Browser-Testadapter unverändert. Kein globaler Broadcast dieser vollständigen Treffer-/Aktionsdaten mehr. Source-Contract für alle fünf Ereignisse ergänzt. Referenzen https://v2.tauri.app/develop/calling-frontend/ und https://v2.tauri.app/reference/javascript/api/namespaceevent/ geprüft. Wichtig: Event-Targeting allein ist keine allgemeine Sicherheitsgrenze; results erhält später ausschließlich eng begrenzte Kommandos, keine globale Event-Emit-Freigabe; native Negativtests offen. REQUIRES grüne Gates von 83d2fbe, 67072bb, 0f60f1f und danach eigene CI. Kein funktionsfähiger Datenkanal oder Release.


NI-20261208-02: begrenzter nativer Anfrage-/Antwortkanal implementiert (isolierter Draft). Rust-Broker mit einer offenen korrelierten Anfrage, 3-s-Timeout, veraltete Antwort abweisen, 64 Zeilen/512 KiB, erlaubte Feldnamen und keine verschachtelten Zeilenwerte; results darf ausschließlich request_results_page, main antwortet per respond_results_page; native Labelprüfung zusätzlich zur ACL. Hauptfenster liest aktuelle Seiten und Theme, keine zweite Suche. Broker-Unit-Test und Capability-Vertrag ergänzt; mobile_entry_point versehentlich an process_resources befestigt, jetzt am tatsächlichen run. Noch kein UI-Aufruf, keine Benutzerfreischaltung, kein Laufzeitnachweis. REQUIRES grüne Vorgänger und eigene CI, native Mehrfenster-Negativtests offen. Offizielle Tauri-Dokumentation zu Commands, State und gezielten Events geprüft. Keine neuen Dependencies oder Dateiaktionsrechte.

[~] Broker auf formatierten Manifeststand übertragen, unnötiges mut in reply entfernt. Rustfmt/Clippy und native IPC-Prüfung noch ausstehend.


CI 08.12.2026: Broker 5579ad2 Quality 48181866058 FAIL am Rust-Format-Gate, Job 147886655389; Frontend und Golden PASS. Vier exakte rustfmt-Hunks in lib.rs und results_broker.rs angewandt, keine Änderung der Logik. Hardening 48181865935 zum Zeitpunkt der Sicherung noch aktiv: nicht abbrechen. Formatfix separat gesichert, nach Abschluss des laufenden Gates integrieren und vollständig erneut prüfen. Folgepatches erhalten; beim Übertragen Formatierung beibehalten.


NI-20261208-02: Live-Ansicht als separater isolierter Draft: results.html zeigt 64 Treffer pro Seite, Vor/Zurück/Aktualisieren, Gesamtzahl, Auswahlstatus, Dateipfad/Typ/Größe/Datum, Such-/Limitstatus, Theme-Sync. Frontend prüft Seitenstruktur, rendert Dateinamen ausschließlich per textContent, keine Aktionsrechte; automatische Einzelanfragen 1 s bei Suche/2,5 s sonst, pausiert bei document.hidden, bei Fehler sichtbare Daten verwerfen. Testadapter nur im Vite-Testmodus, Playwright-Test für 130 Treffer, Teilseite, Theme, HTML-Injektion und kleines Fenster; Source-Contract angepasst. Noch kein Knopf im Hauptfenster, kein nativer Laufzeitnachweis, keine Dateiaktionen, kein vollständiger Diagramm-/Vorschauanschluss. REQUIRES grüne Gates von 2cf3f6e, c8a6f38, 5f4df90, f626cf0 und eigener CI. Keine Releasefreigabe.


NI-20261208-02: Öffnungsschaltfläche auf nativem Fensterstand fa57cd1 angeschlossen (isolierter Draft). In Trefferauswahl neben Alle auswählen; sichtbar bei Treffern und Desktop-Unterstützung, leere Referenzansicht unverändert; vorhandene file-action-button-Klasse ohne neue CSS-Regeln. Ruft ausschließlich open_results_window auf, Single-flight-Schutz, Warnung/erneuter Versuch bei Fehler, keine Dateiberechtigungen. Browser-E2E ergänzt (vier Themes, Tastatur, Doppelaufruf, Fehler/erneuter Versuch, kleiner Viewport, Nicht-Desktop). WICHTIG: dieser Patch öffnet auf seiner eigenen Basis noch das native Platzhalterfenster; erst zusammen mit den gesicherten Folgepatches Ereignisisolation, Broker und Live-Ansicht als Nutzerfunktion freigeben. Vorgänger d55e2b3 Quality 48178418914 + Hardening 48178418911 PASS; fa57cd1 im PR #110, eigene Gates offen. Kein Release.

[~] Live-Ansicht und Öffnungsknopf zusammengeführt: Nutzerfunktion öffnet nun die angeschlossene Trefferseite statt Platzhalter. Isolierter Checkpoint; CI und native Laufzeitprüfung noch offen. Keine erweiterten Rechte.

NI-20261208-02: bidirektionale Auswahl aus 6117201 auf 72dea77 übertragen, bestehende Rustfmt-Korrekturen in lib.rs und results_broker.rs erhalten. Checkbox, Session/Revision/Index/Zielstatus, zentrale Auswahl/Vorschau, Ablehnung veralteter Positionen und laufender Dateioperationen, eigene minimale ACL und Browser-/Source-Verträge bleiben erhalten. Keine direkte Dateioperation. Eigene CI und native Mehrfenster-Nachweise offen. Originalcheckpoint bleibt erhalten.

CI 09.12.2026 · NI-20261208-02: Quality 48191429739 (Rust 147919958030) und Hardening 48191429737 (147919957666) auf 425dda0 FAIL an Clippy manual_is_multiple_of in lib.rs:1735; Frontend und Golden PASS. Exakt diagnostizierte Modulo-Bedingung durch !offset.is_multiple_of(64) ersetzt; identische Seitengrenze, keine Rechte- oder Logikänderung, kompatibel mit rust-version 1.92. Neue vollständige CI erforderlich. Aktionspatch 666b26a bleibt gesichert und muss nach grünem Gate mit diesem Fix auf den neuen HEAD übertragen werden; kein Main-Merge.

NI-20261208-02/07: Aktionsfreigabe aus 5d0a1a4 übernommen und an native Broker-Anfrage, Live-Aktionsleiste und bestehende showFileAction-Bestätigungsdialoge angeschlossen. Nur begrenzter action-Intent (Session/Revision/allowlist); keine Pfade, keine direkte Ausführung. Main prüft Auswahl/Busy/Dialog/Plattform und erteilt Rückmeldung; nach erfolgreichem Dialogaufruf Main fokussieren (best effort). Kopieren, Verschieben, ZIP, Linux-Papierkorb; Wiederherstellung bleibt im bestehenden Hauptdialog. Auswahl gesperrt bei offenem Dateiaktions-/Einstellungsdialog. Broker-Antwort enthält begrenzte Aktionsverfügbarkeit und Bestätigung; Browser-/Source-Verträge ergänzt. Bei Timeout kann nur der Bestätigungsdialog verspätet erscheinen, niemals eine Dateioperation starten. Eigene CI und native Tests offen; kein Release. Formatfix e2c0eaa im PR, vorgelagerte Folgepatches 72dea77 und 425dda0 gesichert.

09.12.2026 · NI-20261208-02/07: Aktionspatch 666b26a auf Clippy-Korrektur 83fab98 übertragen (isolierter Checkpoint). Auswahl- und Aktionsgrenzen nutzen is_multiple_of(64); beide Dokumentationshistorien erhalten. Keine weiteren Funktions- oder Rechteänderungen gegenüber dem Aktionspatch. REQUIRES vollständigen PASS von Quality 48191847061 und Hardening 48191847103 auf 83fab98 vor Übernahme in PR #110; danach eigene CI und native Mehrfenster-Nachweise. Kein Main-Merge.

09.12.2026 · NI-20261208-02/07: Quality 48192571690 auf 4d6efa1 FAIL am Rustfmt-Gate (147923931187); Frontend und Golden PASS. Exakt einen protokollierten Format-Hunk in lib.rs (actionApplied) übernommen, keine Logik-/ACL-Änderung. Hardening zum Zeitpunkt der Diagnose in_progress. Neue CI erforderlich; Typstatistik a624381 bleibt separat gesichert und muss auf den korrigierten Stand übertragen werden. Kein Main-Merge.

09.12.2026 · NI-20261208-02: Grafische Trefferstatistik im separaten Fenster (isolierter Draft). Klappbarer Typ-Chart über alle angezeigten Treffer, nicht nur die 64er-Seite; vorhandene inkrementelle Statistik wiederverwendet, fünf feste numerische Felder, Summen-/Grenzprüfung in Rust und TypeScript, bei inkonsistentem Snapshot keine Statistik; bekannte Byte-Summe mit Sättigungshinweis, Teil-/Limitstatus. Keine zusätzliche Suche, keine neuen Rechte oder Dependencies. Browser-/Rust-Negativtests und 20.000-Treffer-Test ergänzt. Jahres-/Größenansicht, Filter und native Mehrfenster-Nachweise weiterhin offen. REQUIRES grüne Quality 48192571690 und Hardening 48192571676 auf 4d6efa1 vor PR-Übernahme; eigene CI erforderlich.

09.12.2026 · NI-20261208-02: Typstatistik a624381 auf Formatkorrektur c0229f5 übertragen; lib.rs unverändert vom korrigierten Stand übernommen, README/TODO-Historien erhalten. REQUIRES vollständigen PASS von Quality 48193050506 und Hardening 48193050620 auf c0229f5 vor Übernahme in PR #110. Danach eigene CI; kein Main-Merge.

09.12.2026 · NI-20261208-02: Jahres- und Größenstatistik im separaten Trefferfenster als isolierter Folgepatch auf 81db845. Lokaler Umschalter Dateityp/Änderungsjahr/Dateigröße; bis zu fünf neueste vorhandene Änderungsjahre, ältere und unbekannte zusammengefasst, sieben feste binäre Größenklassen (MiB/GiB). Vorhandene inkrementelle Aggregation wiederverwendet; Jahresgruppen über vorhandene insightGroups, höchstens 20.000 aggregierte Treffer, keine zweite Suche. Begrenzte Zahlenstruktur und Summenprüfung in Rust/TS; keine frei übertragbaren Diagrammtexte, keine Rechte/Dependencies. UI-/Aggregations-/Negativtests erweitert. REQUIRES grüne Vorgänger-Gates und eigene CI; Diagrammfilter, Ordnergruppen und native Mehrfenster-Nachweise offen. Keine Releasefreigabe.

09.12.2026 · NI-20261208-02: Quality 48194828043 (Rust 147931744820) und Hardening 48194828057 (147931744748) auf c9134b4 FAIL am Rustfmt-Gate. Beide identischen Log-Hunks exakt in results_broker.rs übernommen (mehrzeilige Jahresprüfung und Array-Abstände); Frontend/Golden PASS. Keine Logik-/ACL-Änderung. Neue CI erforderlich; Folgepatches 8397b1f, ce2c846, 793b84c bleiben gesichert und sind nach grünem Gate auf diesen Fix zu übertragen. Kein Main-Merge.

09.12.2026 · NI-20261208-02: Isolierter Modellbaustein für interaktive Diagrammfilter und Ordnergruppen auf c9134b4. Gemeinsame Typ-/Jahr-/Größenklassifikation, streng typisierte Filter ohne Pfade, feste Jahresgrenze für Ältere, read-only Projektion mit ursprünglicher Reihenfolge. Ordnergruppen anhand verlustfreier interner folderKey-Werte (nicht Anzeigepfad), maximal zwölf größte Gruppen, deterministische Gleichstände, Rest und unbekannte separat. Bis 20.000 Treffer, keine Dateioperation oder IPC-Freigabe. Zwei Modelltests (Grenzwerte, kollidierende Anzeigenamen, 20k) ergänzt. UI-Klicks, versionsgebundene native Projektion und sichere Abgrenzung von Aktionskoordinaten folgen erst nach den Statistik-Gates. Keine Nutzungsfreigabe.

09.12.2026 · NI-20261208-02: Modellpatch 8397b1f auf b0833b0 übertragen; Rustfmt-Fix unverändert aus Basis, Vorgängergates und eigene CI erforderlich.

09.12.2026 · NI-20261208-02: Diagrammfilter über klickbare Legendenbuttons mit Tastaturbedienung an paginierte Nur-Lese-Projektion aller bis zu 20.000 Treffer angeschlossen (isolierter Draft auf 8397b1f). Sessiongebundener Typ-/Jahr-/Größenfilter, feste Ältere-Grenze; Hauptstatistik bleibt global, Anzeige gefiltert/gesamt; Wechsel der Suchsession verwirft Filter. Keine neue IPC-Berechtigung, bestehender read-only Seitenbefehl erhält streng begrenzten optionalen Filter. Gefilterte Seiten verwenden getrennte filter:-Session (nicht gültig für Auswahl/Aktionsresolver); UI und Broker sperren Dateiaktionen, bis Filter zurückgesetzt wird. Auswahl im Hauptfenster unverändert. Browser-/Rust-Negativtest ergänzt; erneute CI, native Mehrfensterprüfung und Ordnergruppen-UI offen. REQUIRES grüne Vorgängerpatches c9134b4 und 8397b1f; kein Main-Merge.

09.12.2026 · NI-20261208-02: Filteranbindung ce2c846 auf korrigierten Modellstand f8814b4 übertragen. Beide Formatkorrekturen und Dokumentationshistorie erhalten. Vorgänger-Gates und eigene CI erforderlich.

09.12.2026 · NI-20261208-02: Quality 48197094887 PASS; Hardening 48197094909 FAIL in UI-E2E (Job 147939612195: 67 PASS, 1 FAIL). Reproduzierter Testkonflikt: ungenauer Button-Locator 'Zurück' trifft auch 'Filter zurücksetzen'. Locator auf Navigation Trefferseiten und exakten Buttonnamen eingeschränkt; Produktionscode, Assertions und Sicherheitsgates unverändert. Rust-Suite 70/70 PASS. Neue vollständige CI erforderlich. Folgepatches 1b3c90e und 1184632 bleiben gesichert und müssen unter Erhalt der Testkorrektur übertragen werden. Kein Main-Merge.

09.12.2026 · NI-20261208-02: Diagrammsegmente zusätzlich per Maus klickbar, gleiches Filterverhalten wie tastaturbedienbare Legendenbuttons; Tooltip mit Gruppenzahl, kein eigener Tabstopp. Browser-Test um Segmentklick ergänzt. Eigene CI und native Prüfung offen.

09.12.2026 · NI-20261208-02: Segmentklick 793b84c auf korrigierten Filterstand 9a35841 übertragen; Vorgängergates und eigene CI erforderlich.

09.12.2026 · NI-20261208-02: Segmentklick 1b3c90e auf UI-Testfix 2a693a8 übertragen; präziser Navigations-Locator und vollständige Historie erhalten. Eigene CI und grüner Vorgänger erforderlich.

09.12.2026 · NI-20261208-02: Ordnergruppen-Oberfläche und begrenzte Projektion auf korrigiertem Filterstand 1b3c90e angeschlossen (isolierter Draft). Klappbare Übersicht über direkte Elternordner, zwölf größte Gruppen, weitere/unbekannte Treffer separat; globale Trefferbasis, identische Anzeigenamen bleiben getrennt. Nur Labels (max. 256 Unicode-Zeichen) und Zahlen übertragen, interne folderKey-Werte bleiben im Hauptfenster. Cache nach Session/Revision; keine zweite Suche, keine neuen Rechte, keine Ordneraktion. Rust-/TS-Validierung, Summen-/Schlüsselnegativtests und UI-Injektionstest ergänzt. Native Prüfung, CI und gegebenenfalls Ordnerfilter folgen; kein Main-Merge.

09.12.2026 · NI-20261208-02: Ordnergruppen 1184632 auf korrigierten Segmentklick 5b81cea übertragen. Präziser Navigations-Locator, bisherige Assertions und vollständige Historie erhalten; weiterhin read-only, eigene CI erforderlich.

09.12.2026 · NI-20261208-02: Statische Quellprüfung zeigt, dass Statistik-Legenden bei jeder Live-Antwort neu aufgebaut werden; Fokusverlust möglich (noch kein Laufzeitnachweis). Isolierter Folgepatch bewahrt DOM-Knoten bei unveränderter Statistik/Suchsession/Modus, prüft aktuelle Session beim Klick statt Objektidentität, hält Fokus während Anfrage über aria-disabled und bestehende Busy-Sperre. Browser-Regression prüft Knotenidentität, Fokus und Enter nach Refresh. Keine Rechte-/Dateiaktionsänderung. REQUIRES vollständigen PASS auf c557850 und eigene CI; native Prüfung offen.

09.12.2026 · NI-20261208-02: Quality 48199796748 PASS; Hardening 48199796764 FAIL (Job 147948887583, 68/69 UI-Tests PASS). Exakter Locator 'Aktualisieren' findet den tatsächlichen Button '↻ Aktualisieren' nicht. Auf Navigation Trefferseiten und vollständigen zugänglichen Namen präzisiert. Fokus-, Knotenidentitäts- und Enter-Assertions unverändert; Produktionscode und Gates unverändert. Neue vollständige CI erforderlich. Live-Statistik-Opt-in 854c748 bleibt gesichert und muss auf Testfix übertragen werden.

09.12.2026 · NI-20261209-10: isolierter Folgepatch auf Fokuskorrektur 5dcf95e. Gemeinsamer Opt-in Live-Statistiken (Standard aus, ausschließlich gespeicherter boolescher Wert true aktiviert); Einstellungen speichern lokal, deaktiviert Aggregation/Ordnerprojektion/Diagrammfilter und Ressourcen-Polling, leert Statistikdaten, Ergebnisfenster erhält null statt Statistik. Bei Aktivierung aktuelle Treffer einmal aggregieren; kein weiterer Dateiscan. Normale Suchstatus/Trefferzahl bleiben. Laufende Ressourcenmessung wird nicht gewaltsam unterbrochen, Ergebnis verworfen; keine parallelen Polls. UI-Tests für Standard aus, Opt-in, Abschalten, vorhandene Ergebnisse und getrenntes Fenster ergänzt. REQUIRES vollständigen PASS auf c557850 und 5dcf95e, danach eigene CI und native Persistenz-/Mehrfensterprüfung; kein Main-Merge.

09.12.2026 · NI-20261209-10: Live-Statistik-Opt-in 854c748 auf Testkorrektur dc84e37 übertragen; vollständiger zugänglicher Aktualisieren-Buttonname und beide Dokumentationshistorien erhalten. Vorgänger-Gates und eigene CI erforderlich.

Der Rust-Test `native_trash_and_journal_roundtrip` prüft GIO, Journal und Wiederherstellung in einem eigenen Prozess mit temporärem XDG-Papierkorb. Er simuliert zwei gleichnamige Einträge und einen belegten Originalpfad. Die native Wayland-Fensterprüfung und der Papierkorb externer Datenträger sind eigenständige Prüfaufgaben.

NI-20261208-06 · Die Sortierung neuer Treffer verwendet dieselben Vergleichsfunktionen wie die manuelle Sortierung. Bei Ordneranzahl wird die Rangfolge pro Ergebnis-Batch neu berechnet, da sich die Gruppengrößen ändern können.

Fehlermeldungen für Dateiaktionen unterscheiden verschwundene Quellen und verweigerte Leserechte. Ist die Quelle bereits verschwunden, wird keine temporäre Zieldatei angelegt.


## P0 Release-Hardening – RC-01 bis RC-03 (09.12.2026)
- RC-01: Native GIO-Papierkorb bleibt ohne Löschfallback; automatische Zuordnung/Wiederherstellung derzeit nur für den Benutzerpapierkorb, nicht für externe Datenträger. Datenträgertests offen.
- RC-02: Pfadbasierter GIO-Aufruf besitzt ein verbleibendes TOCTOU-Fenster nach Identitätsprüfung. Keine automatische Wiederholung; atomare Lösung und native Negativtests bleiben Release-Blocker.
- RC-03: Journal-Intent synchronisiert zusätzlich den Elternordner des Journalverzeichnisses; Recovery lehnt fremde Eigentümer und mehrfach verlinkte Records ab. Neue isolierte Tests für unterbrochenen Intent und Hardlink. Ein pending-Record autorisiert bewusst keine automatische Wiederherstellung. Physische Crash-/Stromausfalltests und Recovery-UX bleiben offen. CI auf finalem PR-HEAD erforderlich; kein Release-PASS.


## RC-01 – Datenträgerspezifischer Papierkorb (09.12.2026)
- Linux-Mountinfo-Auswertung mit begrenzter Eingabe, tiefstem komponentengenauen Einhängepunkt und Ablehnung mehrdeutiger Mounts; Prüfung von .Trash/$uid (Sticky-Bit) und .Trash-$uid (Eigentümer, Rechte, kanonischer Pfad).
- Relative und absolute .trashinfo-Pfade werden auf Traversal geprüft; vorhandene Identitätsprüfung und Wiederherstellungskopie bleiben bestehen. Native GIO-Aktion unverändert; kein Löschfallback.
- Isolierte Parser-/Verzeichnis-Negativtests ergänzt. Quality und Hardening auf finalem HEAD erforderlich. Echte externe Datenträger, FAT32/exFAT, Datenträgerwechsel, atomare Race-Abwehr (RC-02) und physische Crash-Nachweise weiterhin offen. Keine Stable-Freigabe.


[~] RC-01 Folgeprüfung 09.12.2026: Journal erfasst vor GIO die Boot-ID, Mount-ID aus fdinfo und Geräte-/Inode-Identität des Originalordners. Unbekannte oder veränderte Identität sperrt automatische Recovery (auch alte Journale ohne Anchor; Systempapierkorb bleibt verfügbar). Wiederherstellung prüft Zielordner und Anchor erneut bis unmittelbar vor Veröffentlichung. Isolierte Tests für ausgetauschten/fehlenden Elternordner und verweigerte Journalzuordnung ergänzt. Rustfmt-Diagnose des vorherigen Heads übernommen. Neue CI erforderlich; keine Garantie gegen alle Mount-ID-Recycling-/TOCTOU-Szenarien, reale Remount-/FAT32-/exFAT-Tests und RC-02 bleiben offen.

## Vorschau-Erweiterung – NI-20261209-11 (PR-Stand)
- Maus über der rechten Vorschau: Strg + Mausrad vergrößert Bild, Text oder Video unabhängig vom Programmzoom (50–300 %); beim Dateiwechsel wieder 100 %. Strg+0 bei Fokus in der Vorschau setzt zurück.
- Lokale Audio-/Videodateien bis 16 MiB: integrierter Player mit Wiedergabe/Pause und verfügbaren nativen Bedienelementen; kein automatisches Abspielen. Codec-Unterstützung hängt vom Linux-WebView ab. Größere oder nicht abspielbare Medien im Systemplayer öffnen. Keine globale Dateifreigabe und keine zusätzliche Player-Abhängigkeit.
- Vorschauaktionen verwenden nur die beim Öffnen des Dialogs sichtbare Datei. Listenaktionen bleiben auf die Häkchenauswahl begrenzt; Vorschau-Kopie erhält Häkchen. Papierkorb ohne endgültigen Löschfallback. Klick auf Dateiname/Zeile oder Enter zeigt die Vorschau, ohne Häkchen zu ändern. Klick auf Häkchen oder Leertaste ändert die Sammelauswahl. Der aktive Vorschaureffer hat einen eigenen Rahmen.
- Neue Browser-/Rust-Prüfungen im PR; CI und native Medien-/Layoutprüfung noch nicht bestätigt. Keine Freigabe.

[~] 09.12.2026 · NI-20261209-11 / PR #117: HEAD 41a3466: Frontend und Golden 768×512 PASS, Rust und Hardening FAIL ausschließlich am beobachteten Rustfmt-Gate (Quality 48320421002, Hardening 48320421054). Zwei bereits in Main 50d55bd vorhandene Formatabweichungen in trash_journal.rs exakt gemäß CI-Diagnose behoben, ohne Semantikänderung. Zusätzliche Browserregressionen: echtes VP8/WebM und PCM/WAV mit Wiedergabefortschritt, Videozoom, Blob-Freigabe, verspätete Antwort nach Dateiwahl. Neue vollständige CI erforderlich; native Kubuntu/Wayland-Codecs weiterhin offen.

## RC-02.1 – verpflichtende Quell- und Datenträgeridentität (09.12.2026)
- Ausgangspunkt 115d150: Main Quality 48322700386 PASS. RC-02.1 (P0) schließt den bisherigen Pfad, der trotz fehlendem gehaltenem Quelldeskriptor GIO starten konnte. Vor Bestätigung wird eine reguläre, eindeutig verlinkte Datei geöffnet; derselbe Deskriptor und Boot-/Mount-/Elternordner-Anchor werden nach Journalanlage und unmittelbar vor GIO erneut geprüft. Journal-Anchor muss exakt übereinstimmen. Fehlende/abweichende Daten, Hardlinks, Einzeldatei-Bindmounts und Abbruch führen zur Verweigerung, kein Löschfallback, keine Wiederholung. Unlesbare oder mehrdeutig verlinkte Quellen müssen im Systemdateimanager geprüft werden.
- Negativtests: Hardlink, fehlender Anchor, Elternordnertausch, Ersatzdatei, Symlink, Abbruch, native isolierte GIO-/Journal-Rundreise; Originale und Ersatzdateien bleiben bei abgelehnten Aktionen erhalten. CI erforderlich. RC-02.2 (atomare Pfadoperation nach letzter Prüfung) bleibt P0-Blocker; die Prüfung allein ist keine Race-Freiheitsgarantie. RC-03 und native Datenträgertests bleiben offen.

- RC-02.1 CI-Nachtrag: HEAD a200340, Quality 48323759647 und Hardening 48323759609: Rustfmt FAIL ausschließlich vier assert!-Formatierungen in system_trash.rs; Frontend/Golden PASS. Exakte CI-Formatierung übernommen (keine Semantikänderung). Neue CI erforderlich; RC-02.2 unverändert offen.

- RC-02.1 CI-Nachtrag: HEAD 43d36b1, Quality 48324614979 / Hardening 48324614975: verbliebene assert_eq!-Formatierung laut Rustfmt korrigiert, ohne Semantikänderung. Frontend und Golden PASS; erneute vollständige CI erforderlich.

## RC-02.2a – isolierter Rust-Transaktionskern (09.12.2026)
- Basis d92164c: Main Quality 48332350114 PASS; RC-02.1 integriert (84 Rust-, 82 UI-, 2 Golden-Tests). Neue Linux-Integrationstests in src-tauri/tests/trash_transaction.rs: deskriptorrelative renameat2-Operationen mit RENAME_NOREPLACE, exklusives 0700-Staging, persistenter Intent vor Mutation, fsync auf beide Verzeichnisse, Identitätsnachprüfung, rollback-intent und Konfliktmarker. Fünf isolierte Szenarien: korrekte Datei, Austausch nach letzter Prüfung, Rückgabekollision, injizierter Abbruch vor Ergebnisstatus und Elternordnertausch. CI-Nachweis noch offen.
- Bewusst nicht an Produktiv-GIO angeschlossen: festes Testverzeichnis, keine Produktions-Recovery, kein Ersatz der Freedesktop-.trashinfo-Erstellung. Vor Aktivierung: eindeutige Sitzungskennung, Mount-ID- und Verzeichnisvalidierung auch im Staging, manipulationssicherer Recovery-Parser, originale .trashinfo-Pfade, sichere Veröffentlichung im Systempapierkorb, native Remount-/FAT/exFAT- und physische Crash-Tests. Kein Schutzversprechen gegen gleichberechtigte Prozesse oder Root; kein Release-PASS. RC-02.2b und RC-03 bleiben P0.

- RC-02.2a CI-Nachtrag: HEAD 3517034, Quality 48336124334 / Hardening 48336124602: Rustfmt FAIL (fünf Formatierungshunks im isolierten Testmodul). Alle Hunk-Blöcke vollständig aus der CI-Diagnose übernommen, keine Änderung der Semantik. Frontend/Golden PASS. Vollständige erneute CI erforderlich.

## RC-02.2b.1 – Freedesktop-Veröffentlichungsprotokoll, isoliert (09.12.2026)
- Basis 0d5eebc: Main Quality 48341862278 PASS; #119 mit fünf Transaktionstests integriert. Erweiterung des bestehenden Testlabors: bytegenaue URL-Codierung des Originalpfads (absolut im Home-Trash, relativ zum Mount bei Volume-Trash), Ablehnung von Traversal, private Fixture-Verzeichnisse, Vergleich von Mount-IDs, dauerhafter Publikations-Intent vor exklusiver .trashinfo-Reservierung, RENAME_NOREPLACE und fsync vor Abschlussmarker. Fünf neue Tests für Pfadbytes, vollständige Veröffentlichung, vorhandene Namen, Unterbrechung und späte Kollision. CI ausstehend.
- Bewusst weiterhin nur Testlabor: feste Testzeit, künstlicher Papierkorb, keine produktive Trash-Discovery, keine automatische Recovery. Bei später Kollision nach Info-Reservierung kann eine fremde Datei vorübergehend mit der reservierten Info assoziiert sein; kein produktiver Einsatz bis sichere Konfliktauflösung und Recovery dieser Zwischenzustände nachgewiesen sind. Originalpayload und Fremddatei bleiben im Test erhalten. RC-02.2b.2 / RC-03 bleiben Release-Blocker; kein Produktiv-GIO-Umbau in diesem PR.

- RC-02.2b.1 CI-Nachtrag: HEAD 1ae2848, Quality 48342826915 / Hardening 48342826893: Rustfmt FAIL (drei Formatierungshunks im isolierten Testmodul). Alle Hunk-Blöcke vollständig aus der CI-Diagnose übernommen, keine Änderung der Semantik. Frontend PASS, Golden zuletzt noch laufend. Vollständige erneute CI erforderlich.

## RC-02.2b.2a – Metadaten-Rücknahme bei bestätigter Kollision (09.12.2026)
- Basis ec421c4: #120 integriert, Quality 48343381689 / Hardening 48343381757 PASS (84 Rust-Unit-, 10 Transaktions-, 82 UI-, 2 Golden-Tests). Main Quality 48344488202 nach infrastrukturellem APT-Abbruch und gezieltem Rust-Neustart vollständig PASS.
- Im isolierten Testlabor: gehaltenen .trashinfo-Deskriptor mit Pfadidentität und exakten Bytes vor und nach Veröffentlichung vergleichen. Bei bestätigter EEXIST-Kollision und weiter vorhandenem Originalpayload die eigene Reservierung nach persistentem Intent deskriptorrelativ und ohne Überschreiben ins private Staging verschieben; Verzeichnisse synchronisieren und Ergebnis markieren. Keine Metadaten löschen. Bei Identitätsabweichung konservative Rückgabe ohne Überschreiben oder Erhalt beider Einträge, kein erneuter Publikationsversuch. Drei zusätzliche Negativtests (ersetzte, gleichlang geänderte Reservierung, belegter Rücknahmename), bestehender Kollisionstest erweitert. CI ausstehend.
- Offen: Wiederanlauf nach Prozess-/Stromausfall, eindeutige Sitzungskennung, vertrauenswürdige Verzeichnis-/Mount-Discovery, sichere Behandlung verbleibender fremder oder mehrdeutiger Zuordnungen, native Datenträgertests. Kein Schutzversprechen gegen gleichberechtigte Prozesse; Prüfung und rename sind nicht atomar gekoppelt. Keine Produktivaktivierung, RC-02.2b.2b / RC-03 bleiben P0.

- RC-02.2b.2a CI-Nachtrag: HEAD ce8df52, Quality 48350242930: Rustfmt FAIL (2 Formatierungshunks im isolierten Testmodul). Alle Hunk-Blöcke exakt aus CI übernommen, keine Änderung der Semantik. Frontend/Golden PASS. Hardening zum Prüfzeitpunkt noch laufend; vollständige neue CI erforderlich.

## RC-02.2b.2b.1 – read-only Wiederanlaufdiagnose (09.12.2026)
- Intent v2 bindet Boot, Mount, Eltern- und Staging-Verzeichnis; Parser akzeptiert keine unbekannten Felder, begrenzt Recordgröße, prüft reguläre private Dateien ohne Symlink/Hardlink und prüft Bytes sowie Metadaten erneut. Original und erwartete Session kommen aus dem isolierten Aufrufer, nicht aus ungeprüften Journalpfaden. Zustandsbeobachtung von Original, Staging, abgeschlossener Publikation und Rücknahme; unterbrochene Reservierungen und widersprüchliche Marker bleiben NeedsReview. Sieben neue Regressionen (vor/nach Staging, Abbruch, falsche/zu große Intents, Symlink/Marker, falsche Session, Reservierungsabbruch, Rücknahme); keine Tests lokal behauptet, vollständige CI offen.
- Bewusst keine Schreib-Recovery, kein Bootwechsel-Automatismus, keine Authentizitätsgarantie bei Manipulation durch gleichberechtigte Prozesse. Die Fixture-Journale v1 werden nicht automatisch migriert. Erneute Identitätsprüfung und dauerhafte Vertrauensanker sind vor Produktivanbindung erforderlich. RC-02.2b.2b.2 / RC-03 bleiben P0.

- RC-02.2b.2b.1 CI-Nachtrag: HEAD 5350be0, Quality 48352834945: Rustfmt FAIL (6 Formatierungshunks im isolierten Testmodul). Alle Hunk-Blöcke exakt aus CI übernommen, keine Änderung der Semantik. Frontend/Golden PASS. Hardening zum Prüfzeitpunkt noch laufend; vollständige neue CI erforderlich. Keine Produktivfreigabe.

## RC-02.2b.2b.2a – aktive Kopier-Recovery im Testlabor (09.12.2026)
- #122 auf 8f105ed integriert, vollständiges Main-PASS 48354356256; 188 Tests auf dem geprüften PR-HEAD b3139fb. Neuer Scope: nur bestätigtes Staging ohne Publikations-Intent; getrennt im Aufrufer vor Staging erfasste Intent- und Byte-Freigabe (1 MiB Fixture-Limit). Kooperative nichtblockierende flock-Sperre auf dem Staging-Deskriptor verhindert parallele Recovery mit laufender Fixture-Transaktion. Persistenter Intent vor privater Kopie, fsync, erneute Identitäts-/Byteprüfung, RENAME_NOREPLACE am Originalnamen, Abschlussmarker. Originalpayload bleibt erhalten; Wiederholung bei vorhandenen Recovery-Artefakten blockiert. Sieben Regressionen: Zustimmung, Sperre, Zielkollision, Abbrüche vor/nach Veröffentlichung, verändertes Intent, unbestätigtes Staging. CI noch offen.
- Keine dauerhafte Vertrauensquelle über Prozessneustarts, keine automatische Auflösung unterbrochener Kopier-Recovery, kein Schutz gegen gleichberechtigte nicht kooperierende Prozesse, keine atomare Quellidentitätsprüfung bei rename. Kopie erhält nur Bytes und private Rechte, keine vollständigen Dateimetadaten. Keine Produktivaktivierung, keine physischen Crash-Tests. RC-02.2b.2b.2b und RC-03 bleiben P0.

- RC-02.2b.2b.2a CI-Nachtrag: HEAD c400e3c, Hardening 48355236502: Rustfmt FAIL (5 Formatierungshunks im isolierten Testmodul, TIEF-Gate). Alle Hunk-Blöcke exakt aus CI übernommen, keine Änderung der Semantik. Frontend/Golden PASS auf der Ausgangsrevision; Rust-Quality zuletzt noch laufend. Nachgelagerte Hardening-Gates übersprungen, kein PASS-Nachweis. Vollständige neue CI erforderlich. Keine Produktivfreigabe.

## RC-02.2b.2b.2b.1 – persistente Freigabe im Testlabor (09.12.2026)
- #123 auf 86448b4 integriert, Main Quality 48357010444 vollständig PASS; 195 Tests auf geprüftem PR-HEAD 50aadeb. Separater vom Aufrufer vorgegebener privater Speicher außerhalb des Quell-/Staging-Bereichs. Sessionname strikt begrenzt, exklusive 0600-Datei, fsync, kooperative Sperre, längenbegrenzter binärer Frame mit strikt geparstem Intent und Byteprobe. Laden bindet erwarteten Originalpfad, Boot, Größe; aktive Recovery prüft unverändert Staging und exakte Bytes. Fünf neue Tests für echtes reguläres Prozessende mit neu geladenem Record, doppelte Session, falschen Scope, Symlink/Hardlink/überlange und abgeschnittene Records sowie geänderte Bytes bei wiederhergestellter mtime. Kindprozess maximal zehn Sekunden, nur eigene PID bei Timeout. CI offen.
- Grenzen: Aufrufer muss den vertrauenswürdigen Speicher und die Session unabhängig kennen. Kein Schutz gegen absichtliche Manipulation beider Speicher durch gleichberechtigte Prozesse, keine produktive Session-Discovery oder Schlüsselverwaltung, kein Bootwechsel-Automatismus, keine physische Crash-Evidence. Das 1-MiB-Fixture-Limit und die Beschränkung auf vorpubliziertes bestätigtes Staging bleiben. Keine vollständige Metadaten-Wiederherstellung oder automatische Auflösung unterbrochener Recovery. RC-02.2b.2b.2b.2 und RC-03 bleiben P0.

- CI-/Sicherheitsnachtrag RC-02.2b.2b.2b.1: HEAD 89d0c4a, Quality 48357839827 und Hardening 48357840190 FAIL am Rustfmt-Gate (vier exakte Formatierungshunks übernommen; Frontend/Golden PASS auf der Ausgangsrevision). Zusätzlich im Code nachgewiesene Zuordnungslücke: bisheriger DFAPP1-Frame enthielt keinen Sessionnamen, damit konnte ein unter anderem Dateinamen kopierter Record beim gleichen Original geladen werden. DFAPP2 bindet die erwartete Session bytegenau im Record, führt sie bis zum Recovery-Aufruf und verweigert alte/falsch benannte Records. Sechster Negativtest prüft Kopie unter falschem Sessionnamen und korrekte Recovery mit Originalrecord. Kein kryptografischer Manipulationsschutz gegen gleichberechtigte Prozesse. Insgesamt 33 Transaktionsregressionen vorgesehen, noch nicht abgenommen. Vollständige erneute CI erforderlich.

- RC-02.2b.2b.2b.1 CI-Nachtrag: HEAD 0d11a08, Quality 48358634297: Rustfmt FAIL (ein verbliebener Formatierungshunk in load_approval). Exakt aus CI übernommen, keine Änderung der Semantik. Frontend/Golden PASS auf der Ausgangsrevision, Hardening bei Prüfung noch laufend. Vollständige neue CI erforderlich.

- RC-02.2b.2b.2b.1 CI-Nachtrag: HEAD f380b5c, Hardening 48359234227: Rustfmt/Clippy und 84 Unit-Tests PASS, Transaktionssuite 28/33 PASS; fünf Persistenztests scheitern bei der Ordnerprüfung mit `unsafe fixture trash directory`, Kindprozess-Test PASS. Die fünf Tests verwendeten `tempfile::tempdir()` selbst als Freigabespeicher. Gemeinsamer Fixture-Helfer erzeugt jetzt ein exklusives 0700-Unterverzeichnis wie im erfolgreichen Kindprozess-Test und kontrolliert den Modus. Zusätzlicher Negativtest verweigert einen absichtlich auf 0755 gesetzten isolierten Freigabeordner; keine Lockerung von Eigentümer-, Modus- oder Pfadprüfung. 34 Transaktionsregressionen vorgesehen, neue CI erforderlich. Keine Produktivfreigabe.

- Bestandsabgleich auf Main 86448b4: [#36](https://github.com/provoware/PROVOWARE_DATEIFINDER/issues/36) technische Tauri-Konsolidierung abgeschlossen; [#102](https://github.com/provoware/PROVOWARE_DATEIFINDER/issues/102) Browser-/Code-Nachweise nachgetragen, native Folgenprüfung weiterhin offen. Keine Releasefreigabe.

## RC-02.2b.2b.2b.2 – Recovery-Identität und Unterbrechungsdiagnose (09.12.2026)
- #124 auf d6b356c integriert, Main Quality 48361969062 vollständig PASS; 202 Tests auf geprüftem PR-HEAD 99443f1. Neuer persistenter Record 91-recovery-identity wird nach fsync der privaten Kopie und vor Veröffentlichung exklusiv angelegt. Strikter JSON-Parser, 4096-Byte-Limit, Session, Gerät/Inode, Mount, Größe/mtime, private Rechte und exakte Bytes. Read-only Diagnose prüft die unabhängig erfasste Freigabe, Staging-Payload und Marker; unterscheidet beobachtete private, veröffentlichte und abgeschlossene Kopie. Unklare Zustände bleiben NeedsReview, keine Mutation durch Diagnose. Drei Regressionen: Ersatzkopie mit gleichen Bytes, Kollision/fehlende Identität, SIGKILL des isolierten Kindes vor und nach Veröffentlichung; zehn Sekunden Budget je Kind. 37 Transaktionsregressionen vorgesehen, CI offen.
- Grenzen: Beobachtung ist kein Authentizitätsnachweis gegen gleichberechtigte Prozesse oder Inode-Wiederverwendung. Keine automatisierte Wiederaufnahme, keine Abschlussmarker nach Diagnose, keine produktive Discovery, keine Metadaten-Wiederherstellung, 1-MiB-Fixture-Limit. SIGKILL ist keine Stromausfall-/Remount-Prüfung. RC-02.2b.2b.2b.3 und RC-03 bleiben offen.


## P0.2 – Integrationsnachweis (30.12.2026)
- PR #141, geprüfter Head `4991f3eba18521bafcd4a859aea7a8bb681ae86e`: Quality 52654726306 und autonomous-hardening 52654726230 vollständig PASS. TransferPaths bündelt Ziel- und Staging-Pfad ohne Änderung der Persistenzlogik; Rustfmt-Korrektur gemäß CI-Diagnose. Dokumentationsnachtrag erfordert erneute CI vor Integration. Keine Releasefreigabe.


## CI-Konsolidierung (30.12.2026)
- Korrektur der Merge-Regression: ein gemeinsamer TypeScript-/Produktionsbuild je Quality-Lauf; Hardening benötigt Frontend und Rust und ist auch auf Main verpflichtend. Source-Contracts laufen im Frontend-Gate. Lokales npm check kompiliert einmal. Eigenständiges manuelles Hardening bleibt vollständig. CI-Abnahme offen; keine PASS-Wiederverwendung oder Releasefreigabe.
