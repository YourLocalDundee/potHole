# openthc/api

https://github.com/openthc/api · OpenAPI (YAML) + PHP/JS build scripts · MIT · last commit 2026-06-04

A proposed common data model and REST interface for cannabis software (seed-to-sale, compliance, labs and retail), so different systems can exchange data.

## Features in the README
- **Specification.** OpenAPI with JSON Schemas for every object, plus Asciidoc documentation.
- **Shared base data in YAML.** Company, Company_Type, License, License_Type, Product_Type, Variety and Laboratory Metrics.
- **Units and dates.** SI units for weight and volume, and ISO-8601 for dates.
- **Operational objects.** Crop/plant, inventory lot, lab sample/result, B2B transfers and B2C sales.
- **Build scripts.** YAML can be turned into JSON, CSV or SQL, and docs built with `make.sh`. Can be mocked with Prism.

## Features found only in the repo contents
- **48 product types with fixed IDs.** For example Flower/Bagged, Flower/Pre-Roll, Extract/Oil/BHO, Extract/Oil/CO2, Extract/Wax/Hydrocarbon, Extract/Kief, Extract / Hash / Bubble, Edible/Solid, Package/Edible/Liquid, Retail/Tincture, Retail/Topical, Retail/Capsule, Retail/Transdermal Patch, Seed and Bulk Plant / Clone / Seed. Each has a stable ID, which is useful as a shared category list.
- **368 lab metrics with fixed IDs.** These include cannabinoids (THC, CBD, CBN, CBG, CBC and their acid and variant forms), terpenes (Myrcene, Pinene, Caryophyllene, Bisabolol and many more), pesticides, solvents, heavy metals, microbes and mycotoxins.
- **B2C price-adjustment types.** SubTotal, Discount, Excise Tax, State Sales Tax, County Tax, City Tax, Municipal Tax and Sales Tax Total. This is a model for breaking a shelf price down into tax layers.
- **Product schema.** Package (net weight, net volume, unit count) and serving (qty, portion and unit of measure). That is a structured way to store size instead of parsing it from names.
- **API paths.** Auth (open/ping/shut), company, contact, license, product, product-type, variety, section, vehicle, inventory (list/view/adjust/combine/destroy), plant and plant-collect, lab (metric/report/result/sample), and B2B and B2C (search/single/items).
- **Example JSON objects** and published JSON Schemas.
