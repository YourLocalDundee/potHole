# zinggAI/zingg

https://github.com/zinggAI/zingg · Java/Scala on Apache Spark, with a Python API · AGPL-3.0 · last commit 2026-09-13

A machine-learning tool for entity resolution and master data at large scale (millions of records) on Spark.

## Features in the README
- **Interactive training.** Shows record pairs and asks yes, no or can't say (active learning). Works from small samples.
- **Learned blocking model.** Typically compares only 0.05–1% of all possible pairs.
- **Learned similarity model** (a classifier) run inside each block.
- **Any kind of entity** (customer, product, supplier and so on), with custom domain functions.
- **Many languages,** including Chinese, Thai, Japanese and Hindi.
- **Connectors.** Snowflake, Cassandra, S3, Azure, Elastic, relational databases and any Spark source. File formats Parquet, Avro, JSON, XLSX, CSV, TSV.
- **Docker image and pretrained example models.**

## Features found only in the code
- **Phases.** findTrainingData, label, findAndLabel, updateLabel, train, match, trainMatch, link, recommend, generateDocs.
- **Field match types.** FUZZY, EXACT, PINCODE (postal code), EMAIL, TEXT, NUMERIC, NUMERIC_WITH_UNITS, NULL_OR_BLANK, ONLY_ALPHABETS_EXACT, ONLY_ALPHABETS_FUZZY, DONT_USE.
- **Generated docs** of the labeled pairs and the data model.

## What matters for potHole
- **Too heavy for potHole's size** (it needs Spark). The one idea worth noting is per-field match types like `NUMERIC_WITH_UNITS` (for "3.5g" vs "1/8 oz" product names) and `ONLY_ALPHABETS_FUZZY` (store names without numbers). Splink or dedupe would be the practical choice on Postgres.
