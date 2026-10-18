# dedupeio/dedupe

https://github.com/dedupeio/dedupe · Python library (Cython parts) · MIT · last commit 2025-07-28

A machine-learning library for fuzzy matching, removing duplicates and linking records between datasets, trained from a few examples a person labels.

## Features in the README
- **Remove duplicates** from a list of names and addresses.
- **Link two lists** without a shared id.
- **Group records that are the same person or thing** even when spelled differently.
- **Learns rules from human-labeled examples** and scales to large databases.
- **Related tools.** Dedupe.io (a paid cloud service with a wizard and API) and csvdedupe (a command line for CSV files).
- **Benchmarks** on a standard research dataset.

## Features found only in the code
- **Three modes.**
  - `Dedupe`: find duplicates in one list.
  - `RecordLink`: match two lists, with one-to-one or many-to-one linking.
  - `Gazetteer`: match new records against a fixed master list, which can be indexed and searched again and again.
- **Static versions** of each mode that load saved settings, so a trained model can be reused without retraining.
- **Active learning.**
  - `uncertain_pairs()` shows the pairs the model is least sure about.
  - `mark_pairs()` records your yes/no answers.
  - `train()` learns from them.
  - Training data and settings can be saved and loaded.
- **Field types for comparing records.**
  - String, ShortString, Text (TF-IDF), Exact, Exists, Categorical, Set.
  - LatLong: haversine distance, blocked by a grid.
  - Price: compares on a log scale, blocked by order of magnitude.
  - Interaction (combine two fields), Derived and Custom.
- **Blocking.** Learns cheap rules (predicates) to avoid comparing every pair, using canopy and TF-IDF indexes and a branch-and-bound search for the best rule set.
- **Clustering** of matched pairs at a chosen threshold, with a confidence score per record.

## What matters for potHole
- **A trained matcher for stores across Weedmaps, Leafly and later sources,** using name + address + phone + lat/long. potHole's current rule-based match (phone, or street number + street name + city) works for the test area. This would be the upgrade if the rules start missing.
- **Gazetteer mode** fits "match each new scraped store against potHole's master store list".
