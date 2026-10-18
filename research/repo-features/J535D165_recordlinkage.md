# J535D165/recordlinkage

https://github.com/J535D165/recordlinkage · Python (pandas, numpy, scikit-learn) · BSD-3 · last commit 2023-07-20

A toolkit for linking records within or between datasets: pick candidate pairs, score how alike they are, and classify them as match or not.

## Features in the README
- **Data cleaning and standardizing** tools.
- **Candidate pairs** by blocking (only pairs that agree on a field) and sorted-neighbourhood indexing.
- **Many comparison measures** for strings, numbers and dates.
- **Classifiers.**
  - Supervised: logistic regression, which needs training data.
  - Unsupervised: ECM, which needs none.
- **Evaluation tools** and built-in sample datasets.
- **Example** with Jaro-Winkler and Damerau-Levenshtein name/street matching, plus a Gaussian number comparison.

## Features found only in the code
- **Indexing.** Full, Block, SortedNeighbourhood, Random, plus a contributed "neighbourhood block".
- **String methods.** Jaro, Jaro-Winkler, Levenshtein, Damerau-Levenshtein, q-gram, cosine, Smith-Waterman, longest common substring.
- **Geographic compare.** Haversine distance between two lat/lng pairs, scored with step, linear, exponential, Gaussian or squared falloff.
- **Other compares.** Exact, numeric, date (catches swapped month/day), frequency of a value, and passing a column through as-is.
- **Classifiers.** K-means, logistic regression, naive Bayes, SVM, ECM. Fellegi–Sunter match weights are exposed.
- **Cleaning.** Lowercase, remove brackets and accents, clean phone numbers, count how often a value occurs.
- **Phonetic encoding** (Soundex, NYSIIS, metaphone, match rating).
- **Accuracy measures.** Reduction ratio, true/false positives and negatives, confusion matrix, precision, recall, accuracy, specificity, F-score.
- **Annotation file** export/import for labeling pairs in a browser-based tool.
- **Example scripts** for rule-based and learned deduplication and linking, including a Keras model.

## What matters for potHole
- **Geographic compare with a distance falloff** plus Jaro-Winkler on store names would score Weedmaps-vs-Leafly store pairs better than potHole's current pass/fail rules.
- **Precision and recall** to check potHole's store matching against the hand-checked test list (21 and 70 stores).
