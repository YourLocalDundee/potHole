# moj-analytical-services/splink

https://github.com/moj-analytical-services/splink · Python (SQL on DuckDB, Spark, Postgres or SQLite) · MIT · last commit 2026-10-12

Probabilistic record linkage and deduplication from the UK Ministry of Justice. It predicts which rows are the same entity and groups them under an estimated id.

## Features in the README
- **Speed and scale.** About a million records in a minute on a laptop with DuckDB, or 100M+ on Spark.
- **Accuracy.** Adjusts for how common a value is (term frequency) and supports custom fuzzy rules.
- **No training data needed** (unsupervised).
- **Interactive charts** to understand and debug the model.
- **Based on the Fellegi-Sunter model.**
- **Advice on input data.** Works best with several columns that aren't predictable from each other. Not for a single "company name" column alone.
- **Backends.** DuckDB by default, Spark and Postgres as optional installs.
- **Quickstart.** Dedupe a sample with Jaro-Winkler names and a date-of-birth comparison, then cluster.
- **Splink 5 released** in September 2026.

## Features found only in the code
- **Ready-made comparisons.** Exact, Levenshtein, Damerau-Levenshtein, Jaccard, Jaro, Jaro-Winkler, cosine similarity, distance in km between coordinates, time/date difference, array overlap, postcode, email, name, forename+surname, date of birth, and custom.
- **Comparison levels** including "columns reversed", percentage difference and absolute difference.
- **Prediction.**
  - Predict all pairs, within one dataset, or between two.
  - Score a single pair.
  - Find matches for new records against a linked set (`find_matches_to_new_records`).
  - Rule-only deterministic linking.
- **Blocking rule library** and blocking analysis to count how many pairs each rule creates.
- **Clustering** at a match-probability threshold, or using only each record's single best link. Graph metrics for the clusters.
- **Accuracy checks** against labeled data (prediction errors, accuracy analysis) and a labeling tool for one record.
- **Charts and dashboards.** Match weights, m/u parameters, a waterfall explaining one pair's score, a comparison viewer, a cluster studio, and "unlinkables".
- **Completeness and profiling** of input columns.

## What matters for potHole
- **It runs directly on Postgres,** which potHole already uses. `DistanceInKMAtThresholds` + Jaro-Winkler on name + exact phone is the store-matching model potHole needs once more sources are added.
- **The "waterfall" chart explaining why two stores were matched** is a good model for showing the reason behind each store merge flag.
