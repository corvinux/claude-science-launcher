# Zahteva za Anthropic: podprt dostop do porabe (usage) v Claude Science

CSL od različice 0.4.0-alpha.40 prikazuje porabo paketa (5-urna in tedenska omejitev, usage
credits) v kartici **Plan usage**. Za to uporablja **nedokumentiran** vmesnik spletnega UI
Claude Science (`POST /api/auth/nonce` → piškotek `operon_auth` → `GET /api/usage`). Ta se lahko
z vsako posodobitvijo Claude Science spremeni. Cilj te zahteve je, da Anthropic ponudi podprto
pot, na katero CSL potem preklopi.

Stanje ob pisanju (29. 11. 2026): Claude Science 0.1.75, Linux x64, zagon prek systemd,
dostop prek SSH tunela (vrata 8100/8101), ki ga vzpostavi CSL.

## Kam poslati (po vrstnem redu)

1. **Uradna podpora Claude (prvi kanal).** Dokumentacija Claude Science za vse, česar ne
   pokrije stran za odpravljanje težav, napoti na podporo:
   <https://support.claude.com/en/articles/9015913-how-to-get-support>.
   Članek opiše, kako odprete pogovor s podporo; prijavite se z računom, s katerim
   uporabljate Claude Science, in prilepite besedilo spodaj.
2. **Če je vaša organizacija na paketu Team ali Enterprise** (vključno s *Claude Team plan for scientists*):
   naj zahtevo pošlje **Owner/admin organizacije** prek svojega kontakta pri Anthropicu
   (account team) ali v podpori kot administrator. Zahteve organizacij imajo praviloma večjo
   težo kot posamezne. Kateri paket imate, preverite v claude.ai → Settings → Organization;
   tega nisem mogel preveriti.
3. **Spremljanje odgovora:** novosti se pojavijo v changelogu Claude Science:
   <https://claude.com/docs/claude-science/changelog>. Iščite `usage` ali nov ukaz CLI.

**Česa ne uporabiti:**
- Javnega sledilnika napak za Claude Science ni. `github.com/anthropics/claude-code` je za
  Claude Code; zahteva tam bi bila na napačnem mestu.
- Gumb *Send feedback* v pogovoru Claude Science je za povratne informacije o posameznem
  odgovoru (safety/model feedback) in pošlje tudi prepis seje; ni namenjen zahtevam za funkcije.

## Koraki

1. **Preverite besedilo** spodaj. Po želji dodajte ime ustanove in število uporabnikov,
   ki uporabljajo CSL. Interna imena strežnikov, IP naslovov in poti ne vključujte.
2. **Odprite podporo** (kanal 1 ali 2) in ustvarite nov pogovor.
3. **Zadeva:** `Feature request: machine-readable plan usage for Claude Science (CLI or local API)`
4. **Prilepite besedilo** zahteve (angleško, spodaj).
5. **Priloge (neobvezno):** posnetek zaslona kartice *Plan usage* v CSL. Ne prilagajte
   piškotkov, enkratnih kod (`nonce`), logov s potmi ali izpisa `claude-science status`
   (vsebuje poti in interne podatke).
6. **Shranite številko zahtevka** (ticket ID) sem, v razdelek *Zgodovina*, z datumom.
7. **Ko pride odgovor** ali nova funkcija v changelogu: odprite issue/opravilo v CSL za
   prehod na podprto pot (modul `src/usage.rs`, en sam vir) in odstranite opozorilo v README.

## Besedilo zahteve (angleško)

> **Feature request: machine-readable plan usage for Claude Science (CLI or local API)**
>
> We run Claude Science on a shared Linux server (x64, started by systemd). Our users reach it
> from macOS, Windows and Linux desktops through a small SSH launcher that forwards the app and
> preview ports and obtains the sign-in link with `claude-science url`, exactly as described in
> "Run on a remote Linux server".
>
> Users want to see their plan usage (the 5-hour and weekly limits, reset times, and usage
> credits) in that launcher, the way **Settings > Usage** shows it, so they can plan long
> analyses before a session pauses at a limit.
>
> Today the only way is the web UI's internal interface: the launcher exchanges a one-time
> nonce from `claude-science url` at `POST /api/auth/nonce` for the session cookie and then reads
> `GET /api/usage`. It works on 0.1.75, but it is undocumented, it relies on the browser sign-in
> flow, and we expect it to break on updates.
>
> Could you provide a supported equivalent? Any of these would work for us:
>
> 1. `claude-science usage [--json]`, printing the data behind **Settings > Usage** (limits with
>    percent and reset time, usage-credit state). This is our preferred option: the launcher
>    already runs `claude-science url` over SSH as the same user, so no new credential is needed.
> 2. A documented, owner-only route on the local control socket that returns the same data.
> 3. A documented, stable `/api/usage` contract with a supported way for a local tool running as
>    the same OS user to authenticate (for example a scoped, read-only token).
>
> A stable JSON shape for the existing `limits[]` array (`kind`, `group`, `percent`, `severity`,
> `resets_at`, `is_active`) plus `spend` would be enough.
>
> Environment: Claude Science 0.1.75 (release, public channel), Linux x64, systemd, accessed
> through SSH port forwarding.
>
> Thank you!

## Zgodovina

| Datum | Kanal | Številka zahtevka | Stanje |
|---|---|---|---|
| | | | |
