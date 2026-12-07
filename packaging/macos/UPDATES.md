# Mac-opdateringer med Haumann Studios' egen nøgle

Scripter bruger Ed25519 til udgivelsesmanifestet og SHA-256 til Universal ZIP-pakken. Downloaden skrives til en privat midlertidig mappe. Efter normal afslutning kontrollerer installationshjælperen pakken igen, kontrollerer bundle-id, version, arkitektur og macOS-kodesignatur og erstatter appen i dens eksisterende mappe. Opdateringen bruger den normale ad hoc-signering fra Mac-pakningen og kræver en skrivbar appmappe.

## Første byg

Kør på en Mac med Apples udviklerværktøjer, Rust og OpenSSL 3. Generér udgivelsesnøglen én gang i en privat mappe uden for kilden. Hvis OpenSSL 3 ligger et andet sted, sæt `SCRIPTER_OPENSSL` til dets sti.

```bash
if [[ ! -e "$HOME/scripter-mac-ed25519.pem" && ! -L "$HOME/scripter-mac-ed25519.pem" ]]; then
  (umask 077; "${SCRIPTER_OPENSSL:-openssl}" genpkey -algorithm ED25519 -out "$HOME/scripter-mac-ed25519.pem")
fi
export SCRIPTER_MAC_UPDATE_KEY="$("${SCRIPTER_OPENSSL:-openssl}" pkey -in "$HOME/scripter-mac-ed25519.pem" -pubout -outform DER |
  tail -c 32 | xxd -p -c 32)"
bash packaging/macos/package.sh --arch universal --share-zip
```

Gem en sikker kopi af den private nøgle. Appen og GitHub skal kun bruge den offentlige nøgle eller de producerede udgivelsesfiler. Nye builds skal bruge samme offentlige nøgle. Hvis den private nøgle går tabt, skal brugerne installere en ny app med en ny offentlig nøgle manuelt. Ved første installation kan macOS bede brugeren godkende appen via **Åbn alligevel**. [Apples vejledning](https://support.apple.com/en-us/102445)

## Klargør en udgivelse

Byg med et højere versionsnummer i Cargo-workspacet og den samme offentlige nøgle. Brug en tom mappe til de signerede udgivelsesfiler.

```bash
bash packaging/macos/sign-update.sh dist/release/Scripter-mac-universal.zip \
  "$HOME/scripter-mac-ed25519.pem" dist/mac-feed-assets
```

Den offentlige GitHub Release med tagget `mac-feed` leverer alle tre filer. Markér udgivelsen som en prerelease, så GitHubs **Latest** fortsat peger på en versionsmærket udgivelse til Windows. Tilføj først det versionsmærkede ZIP-arkiv og derefter `mac-update.sig` og `mac-update.json`. Behold ældre ZIP-filer under en overgang. Hvis et tjek rammer, mens de to manifestfiler udskiftes, afvises det midlertidige mismatch, og appen kan tjekke igen. Brug **Indstillinger → Om Scripter → Søg efter opdateringer** til et manuelt tjek. [Scripters GitHub Releases](https://github.com/MrHaumann/Scripter_Update/releases)

## Afprøvning på en Mac

Installer en første app med den offentlige nøgle i en skrivbar appmappe, og åbn et prøvemanuskript. Test med en højere testversion og testnøgle, før distributionskanalen aktiveres. Sæt `SCRIPTER_MAC_FEED` ved kompilering til en særskilt HTTPS-mappe med testassets, så testen ikke påvirker brugere på distributionskanalen. Ved brug af dobbeltklikbyggeren kan den offentlige nøgle placeres i `scripter-mac-public-key.txt` ved siden af `Byg Scripter.command`.

1. Bekræft, at en gyldig udgivelse bliver klargjort, og at appen bliver stående, mens manuskriptet redigeres.
2. Afbryd først afslutningen, og se at den installerede version fortsat er den gamle. Gem derefter dokumentet, afslut normalt og genåbn. Kontrollér både versionsnummer og manuskript.
3. Prøv en ændret signatur, en ændret ZIP og et ældre versionsnummer. Den installerede udgave skal blive stående i alle tre tilfælde.
4. Gentag på Intel og Apple Silicon. Kontrollér almindelig opstart med Gatekeeper slået til.
