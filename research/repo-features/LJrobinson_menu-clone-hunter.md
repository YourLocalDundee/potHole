# LJrobinson/menu-clone-hunter

https://github.com/LJrobinson/menu-clone-hunter · Python (pandas, rapidfuzz) · last commit 2026-05-05

Flags probable duplicate product names in a menu CSV, e.g. "GLP Miss X Eighth" vs "G.L.P. Miss X 1/8".

## Features in the README
- **Input.** A CSV with the product-name column of your choice (`--column`).
- **Fuzzy matching.** Duplicates are scored with an adjustable threshold (`--threshold`, default 88).
- **Cannabis-specific cleanup.** Brand aliases (G.L.P. → GLP, NC → Nature's Chemistry) and size aliases (Eighth and 1/8 → 3.5g, oz → 28g, pre roll → preroll).
- **Confidence labels.** High (96–100), Medium (90–95), Low.
- **Category conflict warning.** It flags look-alike names that are probably different product types, like a flower eighth vs a preroll of the same strain.
- **Output.** Optional CSV export (`--out`).
- **Known limits.** It doesn't use batch, package or SKU IDs, THC differences or store-specific naming. Planned: grouping into clusters, SKU matching, and canonical-name suggestions.

## Features found only in the code
- **Matching method.** Scores pairs with rapidfuzz `token_set_ratio`, so word order doesn't matter.
- **Category detection.** Keyword sets for Flower, Preroll, Edible and Vape. A name hitting more than one set is "Mixed/Unclear", which also raises the warning.
- **Punctuation cleanup.** Punctuation becomes spaces, but apostrophes are kept so brand names stay intact.
- **Cost.** Compares every pair, so it slows down a lot on large menus.
- **Input check.** The threshold is validated, and the input file comes with a sample CSV.
