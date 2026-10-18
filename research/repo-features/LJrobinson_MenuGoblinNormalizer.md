# LJrobinson/MenuGoblinNormalizer

https://github.com/LJrobinson/MenuGoblinNormalizer · Python (standard library only) · last commit 2026-05-05

Splits a messy product name into brand, product, category and weight. For example, "Green Life Productions - Miss X - 3.5g" becomes GLP / Miss X / Flower / 3.5g.

## Features in the README
- **Inputs.** One name on the command line, or a file of names (`--file`).
- **Exports.** CSV (`--csv`) and JSONL (`--jsonl`).
- **Data-quality report (`--report`).** Rows processed, counts per confidence level, and missing brand/product/category/weight.
- **Unknown brands (`--unknown-brands`).** Writes rows where no brand was found, as a to-do list for new aliases.
- **Custom aliases.** Brand aliases can be added from `aliases.json`.
- **Tests.** Built-in `unittest` tests for aliases, product cleanup, category hints, weight normalization and confidence.

## Features found only in the code
- **Brand detection.** Matches a known alias at the start of the name, longest alias first, so "Green Life Productions" wins over "GLP".
- **Category hints.** flower, eighth, 1/8 and 3.5g mean Flower. pre-roll and "pr" mean Pre-Roll. cart and cartridge mean Vape Cartridge. A 3.5 g size alone also implies Flower.
- **Weight aliases.** eighth and 1/8 → 3.5g, and half gram → 0.5g. Otherwise it reads any "N g" number.
- **Product name cleanup.** Brand, category words, weights and separators are removed. Words are title-cased but tokens with numbers are left alone.
- **Confidence.** High when all 4 fields are found, Medium with 2–3, and "Goblin Mode" below that.
- **Separator handling.** " | " is treated as a separator.
