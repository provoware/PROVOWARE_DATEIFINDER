# Nutzer-Input – Ideen und Erweiterungswünsche

Neue Wünsche des Nutzers unter „Eingaben“ ergänzen. Nach `AGENTS.md` wird diese Datei zu Beginn und vor Abschluss **jeder** Iteration geprüft. Neue Ideen werden analysiert, in überprüfbare TODO-Haupt- und Unteraufgaben übernommen und **vor der letzten Nutzer-Endabnahme** umgesetzt. Alte Eingaben als Historie erhalten; ohne neue Eingaben normal weiterarbeiten.

## Eingaben

### NI-20261208-01 bis -08 – Nutzerauftrag 08.12.2026
Quelle: Nutzerauftrag im Chat (19:30). Alle Anforderungen vor finaler Nutzer-Endabnahme bearbeiten.
- 01: One-Click-Presets: Kamerabilder anhand Dateinamen IMG, DSC, PXL, Foto-/Pictures-/DCIM-Ordner, Bildtypen; PDF-only; weitere konstruktive Vorlagen.
- 02: Grafische Trefferanzeige; eigenes Ergebnisfenster mit allen Funktionen und bestehendem Design.
- 03: Fenster horizontal/vertikal an allen Rändern frei ziehen; Inhalte und Paneele passen sich automatisch an.
- 04: Start.sh vollständige, zustimmungsbasierte automatische Abhängigkeitsauflösung; OS/Architektur/Ressourcen erkennen; Ja/Nein in Konsole bzw. GUI; sichere Fehlerbehandlung. OBSERVED: Node fehlt/zu alt auf Kubuntu Ubuntu 26.04.1; Starter bricht ab.
- 05: Tool-Ressourcen live oben anzeigen (CPU/RAM, ggf. SWAP/I/O).
- 06: Sortierung nach Erstellung, Ordner, Größe, Trefferanzahl, Besitzer und sinnvolle weitere Kriterien.
- 07: Aktionen direkt unter/im Vorschaufenster: Kopieren, Verschieben, Löschen ausschließlich per Papierkorb, Wiederherstellung.
- 08: Vorschau funktioniert im Nutzertest nicht; Ursache untersuchen und echte Vorschau implementieren.
- 09: Intelligente lokale Cache-Datei bis 1 GB für Bildvorschauen und weitere Inhalte; ressourcenschonend, automatisch begrenzen und pflegen (Nutzerergänzung 08.12.2026).

### NI-20261209-10 – Live-Statistiken nur nach Aktivierung
Quelle: Nutzerauftrag im Chat 09.12.2026: „livestatistiken nur bei aktivierung unter einstellungen aktivieren, sonst deaktiv.“
- Standard aus; explizite Aktivierung in Einstellungen, lokal speichern. Keine Statistikaggregation, Ordnergruppen oder Ressourcenabfragen im ausgeschalteten Zustand. Normale Trefferzahl und Suchfortschritt bleiben sichtbar. In beiden Fenstern ausblenden; vorhandene Filter zurücksetzen. Verknüpft NI-20261208-02/-05.

### NI-20261209-11 – Dateivorschau und Aktionsgrenzen
Quelle: Nutzerauftrag im Chat 09.12.2026 15:02. Strg+Mausrad für die rechte Dateivorschau; lokale Audio-/Videowiedergabe passend zum angezeigten Treffer; Vorschauaktionen ausschließlich für die sichtbare Datei, Listenaktionen für Häkchenauswahl. Verknüpft NI-20261208-07/-08. Keine endgültige Löschung.
