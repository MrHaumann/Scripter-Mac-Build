# Scripter — første udkast

> **Word-test på Windows.** Et syntetisk A4-manuskript på 36 scener blev gemt, genåbnet og eksporteret til PDF. DOCX og Scripters RTF-udklip blev også åbnet i Word og overført til et nyt dokument med formateret tekst. Fed skrift, indryk, linjeafstand og eksplicitte linjeskift fulgte med. I Word ændrede det tomme dokuments standardmargener den automatiske linjeombrydning fra DOCX. Med kildens papirstørrelse og margener havde begge dokumenter 408 ombrudte linjer. De samme arbejdsveje mangler at blive prøvet i Word på Mac.


## Talernavne og kopiering til Word

**30. november 2026.** Åbn **Format** og vælg **Fed skrift på talernavne**. Valget gælder linjerne med talernavne over dialogen i hele manuskriptet, også når du tilføjer nye talere. Valget gemmes med manuskriptet og kan fortrydes.

Markér manuskriptet eller det relevante udsnit, og kopiér med Ctrl+C på Windows eller ⌘C på Mac. Vælg **Bevar kildeformatering** ved indsættelse i Word. Udklipsholderen indeholder redigerbar tekst med skrifttype, indryk og linjeafstand. Gem et ældre manuskript igen i Scripter for at få de nye formateringsoplysninger med i DOCX-filen, før du kopierer fra den i Word.

Modtagerdokumentets papirstørrelse og margener påvirker linjeombrydning og sidetal. Åbn den gemte DOCX direkte for at bruge manuskriptets sideopsætning.

Windows ARM64-pakken ligger i `dist/Scripter-ARM64-Format`. Begge kopieringsveje er afprøvet i Word på Windows med et syntetisk manuskript. De 16 manuskripttests, 752 formattests og WASM-kompileringen bestod. Den nye Mac-udklipsholder kompilerede separat til Intel og Apple Silicon. En fuld Mac-bygning og prøven i Word på Mac kræver en Mac med Apples SDK.


> **22. november 2026 · S7.** Manuskripter er startside. 228 fornavne er indbygget, og nye talere registreret med Tab gemmes lokalt. Om Scripter ligger under Indstillinger. Afprøvet på Windows ARM64 efter genstart.

> **20. november 2026 · S5.** Direkte værktøjer med ikoner og genveje, søgbar skrivehjælp, forside i dokumentvisningen og genbrug af sceneoverskrifter. Afprøvet i Windows ARM64-programfilen med tastatur, DOCX-genåbning og PDF-eksport.

> **20. november 2026 · S4.** Startskærm med seneste dokumenter, markør og zoom. Skrivevinduet samler værktøjerne i fire menuer. Forsidens titelstørrelse og placering er dokumentformatering, mens egne appfarver gemmes i brugerprofilen.


## S5 · Windows ARM64

Programfilen ligger i `dist/Scripter-ARM64-S5/Scripter.exe`. Prøv at skrive `EXT. SKOV - AFTEN` og derefter `EXT. SK` på en ny sceneoverskrift. Tab udfylder linjen. Pil ned og Enter bruger forslaget og går videre til handling. Uden valgt forslag bruger Enter den skrevne linje. Esc skjuler listen.

Alt+1 åbner forsiden. Alt+5 åbner søgbar skrivehjælp. Topbjælken giver også adgang til Format, Talere og Scener. En gemt forside er første side i dokumentvisningen og i PDF'en.

Den pakkede app blev afprøvet med en isoleret profil. Prøven omfattede forslag med både Tab og Enter, egen overskrift efter Esc, dialog med teksten `EXT. SK`, paneler, DOCX og en visuelt kontrolleret PDF. Enkelttegn gennem testkanalen i et manuskript på 25 sider gav en median på 16,5 ms, mens sceneforslag var aktive. Fuld CI og webbygget blev ikke kørt.

## S3 · Windows ARM64 · 19. november 2026

Åbn `dist/Scripter-ARM64/Scripter.exe`. Den medfølgende `LAES-MIG.txt` indeholder tastaturprøven. Skriv `scene 4`, Enter, `ext. skov - aften`, Enter og handlingen. Skriv `Anna (bange)` og Enter for at åbne dialog. Tab gør et nyt eller flertydigt navn til taler. Repliktekst tilhører altid den aktuelle taler.

Alt+1 åbner forsiden, Alt+2 sideformat og presets, Alt+3 talerlisten og Alt+4 sceneoversigten. Titelside og manuskript gemmes samlet som DOCX og PDF. Dansk navneordsgenkendelse bruger COR₁ 1.5.1.0 lokalt. Stavepakken er valgfri.

Ni motor- og tre UI-tests bestod. Den pakkede app blev prøvet med tastatur, to steder i samme scene, DOCX-genåbning, gemt preset og PDF. En femsiders A4-PDF blev renderet. Forside og første manuskriptside havde skjult sidetal, og anden manuskriptside viste 2.

## Tidligere testversioner S1–S2


Status: Windows ARM64-testbuild kompileret og afprøvet. Opdateret 2026-11-11, S2.

Scripter er nu produktretningen i denne fork: en Rust-native app til film- og seriemanuskripter.
Den eksisterende WordCraft-motor og dens interne crate-navne bevares for at genbruge editor,
layout, fortryd/gentag, filhåndtering og eksport. De ældre Word-paritetsdokumenter beskriver
fundamentet, ikke Scripters produktmål.

## Start

Åbn `dist/Scripter-ARM64` i Stifinder, og dobbeltklik på `Scripter.exe`.
Den delbare mappe indeholder Windows ARM64-appen på cirka 103 MB, licensfiler og `LAES-MIG.txt`.
Appen kan køre uden et Rust-byggemiljø.

Det downloadede byggemiljø, Cargo-cachen og kompilerede mellemprodukter blev fjernet
ved oprydningen 20. november 2026. For at bygge igen skal værktøjskæden og afhængighederne
hentes igen. Udviklere kan derefter bygge fra projektmappen:

```powershell
cargo run -p wordcraft
```

Udvikling kræver Rust/Cargo 1.95 eller nyere og en passende linker. Testbuilden blev lavet
med portable Rust 1.99.1 og LLVM-MinGW til `aarch64-pc-windows-gnullvm`. Den endelige
programfil er linket med statisk unwind-runtime og har kun Windows-systembiblioteker som DLL-afhængigheder.

## Prøv skriveflowet

1. Appen er sat til at åbne det originale eksempel **Sidste afgang**, med tre scener.
2. Klik på en scene i venstre side for at flytte markøren til dens overskrift.
3. Vælg **Fil → Nyt manuskript** for at begynde med en tom sceneoverskrift.
4. Skriv en sceneoverskrift og tryk Enter: næste afsnit er Handling.
5. Tryk Tab i Handling for at skifte til Karakter. Skriv navnet og tryk Enter for Dialog.
6. Enter efter Dialog giver Handling. Parentes giver Dialog. Shift+Tab skifter element baglæns.
7. Gem som `.docx`, luk og åbn filen igen. Del en læsekopi med **Eksportér PDF**.

Elementerne ligger som seks navngivne afsnitstypografier i den eksisterende dokumentmodel.
Sceneoversigten udledes af `ScriptScene`-afsnit; store bogstaver alene gør ikke tekst til en scene.
Der er ingen separat, usynkroniseret kopi af manuskriptet i UI'et. Sideopsætningen er Letter,
med 1½ tomme venstremargen, 1 tomme på øvrige sider og 12-punkts monospace-typografi.
Courier New vælges fra systemet eller erstattes gennem den eksisterende fontmotor; ingen font er tilføjet.

## Arbejdsfladen

- Kompakt hoved med Fil-menu, Gem og PDF-eksport.
- Elementvælger, fortryd/gentag, tema og den eksisterende fokustilstand.
- Klikbar sceneoversigt og en skrivehjælp på brede vinduer.
- Under 1160 pt skjules skrivehjælpen. Under 900 pt erstatter en scenevælger sidepanelet.
- Varme grå flader og grøn accent fra de fælles tematokens; mørkt tema bevares.
- Eksisterende filvælgere, fejlhåndtering, gendannelse, kontrolkanal og MCP genbruges.
- Automatisk opdatering til upstream WordCraft er slået fra i desktop-opstarten.

## Kontroller og begrænsninger

Der er tilføjet Rust-tests for elementcykling, Enter-overgange, undo/redo, ukendt element,
JSON/DOCX-genåbning samt udledning af sceneoversigten. Kør dem i et Rust-miljø:

```powershell
cargo test -p wordcraft-engine screenplay
cargo test -p wordcraft-ui-egui scripter
cargo xtask ci
```

Headless billeder af lyst og mørkt tema:

```powershell
cargo run -p wordcraft-ui-egui --example ui_shot -- docs/scripter-ui-shot.jsonl
```

Scriptet gemmer `scripter-light.png` og `scripter-dark.png` i den aktuelle projektmappe.
Det kan kræve en fungerende grafikbackend. Afleveringens billeder er taget fra den kørende
programfil via kontrolkanalens `ui.screenshot`.

**Verifikation S2:** Native ARM64-build gennemført. De fem tests matchet af
`cargo test -p wordcraft-engine screenplay` bestod. Ændrede Rust-filer er formateret med rustfmt.
Den pakkede programfil er startet og kontrolleret gennem den lokale kontrolkanal. Testene
dækker eksempel, nyt manuskript, tekst, Tab/Enter, elementkommando, undo/redo, DOCX-gemning,
genåbning efter procesgenstart og PDF-eksport. Sceneoversigten og elementmenuen er også klikket
i den kørende app. PDF'en er renderet og visuelt inspiceret. Lyst og mørkt UI er fotograferet fra appen.
Et screenshot efter flere vinduesskift nåede timeout. Captures ved frisk opstart blev gentaget.
Fuld CI, clippy, WASM og længerevarende brug er ikke afprøvet i denne aflevering.

Fountain/FDX, karakter-autofuldførelse, sceneomrokering, noter, produktionsrevisioner,
scene- og sidenumre specifikt til manuskripter samt dialogfortsættelser er næste trin.
Lange dialoger holdes sammen med den eksisterende `keep_lines`-regel; professionel opdeling
med fortsættelsesmarkører er endnu ikke implementeret. Avancerede dialoger, startskærm,
pakning, appikon, indstillinger og interne navne har stadig WordCraft-arv.

## Revisionshistorik

| Dato | Ændring |
|---|---|
| 2026-11-30 | Fed skrift på talernavne, formateret kopiering, DOCX med direkte manuskriptformatering og afprøvning i Word på Windows ARM64. |
| 2026-11-19 | S3: dansk skriveflow, A4, talerliste, presets, forside og Windows ARM64-afprøvning. |
| 2026-11-11 | S2: native Windows ARM64-testbuild, fem beståede tests, afprøvet skrive/gemme/eksport-flow, screenshots og oprydningsscript. |
| 2026-11-11 | S1: første manuskriptmodel, dansk eksempel, arbejdsflade, startup, tests og startscript. |
