# Fork build inputs

Not part of upstream PdfCraft. The fork's Windows build (`.github/workflows/fork-windows.yml`) adds these rows to
craft-i18n's `locales/<code>/pdfcraft.tsv` before building, so the fork's own interface strings show translated.
Each file is `context<TAB>English<TAB>translation`, one row per line; a row craft-i18n already has is skipped.
