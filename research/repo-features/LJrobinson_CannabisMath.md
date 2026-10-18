# LJrobinson/CannabisMath

https://github.com/LJrobinson/CannabisMath · C#, TypeScript, Python, Rust, Kotlin · MIT · last commit 2026-05-12

One cannabis retail math library implemented the same way in five languages. All versions are tested against one shared set of JSON test cases so they give identical answers.

## Features in the README
- **Calculations.** Potency, total THC/CBD, weight conversion, dosing, pricing, tax, rounding, rounding to the nickel, package breakdown, and combined value math.
- **Packages.** Published for NuGet (`CannabisMath.Core`), npm (`@ljrobinson/cannabismath`) and PyPI (`cannabismath`), plus Rust and Kotlin builds.
- **Example.** Price per mg of THC from price, weight and potency. $35 for 3.5 g at 20% comes to $0.05/mg.

## Features found only in the code
- **Total THC/CBD.** THC + THCa × 0.877 (and the same for CBD). This is the decarboxylation factor, so a label showing only THCa can be compared with one showing THC.
- **Two kinds of ounce.** The retail ounce is 28 g (eighth 3.5, quarter 7, half 14). The exact ounce is 28.3495 g and the pound 453.59 g. There are converters both ways.
- **Pricing.** Price per gram, price per mg, discounted price from a percent off, savings amount, and result objects that carry their inputs.
- **Value combinations.** Total mg from weight and potency, price per mg from weight and potency, and price per gram or per mg after a discount.
- **Dosing.** mg per serving, total mg from weight and percent, mg per gram, and mg in a dab of a given size.
- **Tax.** Tax amount, total with tax, and stacking several tax rates (e.g. state + county + city). Works with both percent and decimal rates.
- **Rounding.** Separate rules for currency, weight, mg and percent. It also supports rounding to any increment, cash rounding to the nearest nickel (or up or down), and reporting how much rounding changed the value.
- **Package breakdown.** How many full units fit in a total weight and how many grams are left over.
- **Input checks.** Non-negative, positive and valid-percent checks everywhere, with tests for bad inputs.
