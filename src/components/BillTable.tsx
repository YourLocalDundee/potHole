"use client";

// The trip's bill as a table (PLAN-BILLS.md): each store's subtotal, estimated tax and total, what was paid, and the
// trip's totals and savings. The cart edits the paid amounts; the trip history shows them read-only.
import type { StoreBill, TripBill } from "@/lib/bill";
import { money } from "./ui";
import styles from "./App.module.css";

function taxNote(s: StoreBill): string {
  if (s.taxIncluded) return "included";
  if (s.taxUnknown) return "rate unknown";
  return s.taxRate != null ? `${Math.round(s.taxRate * 100) / 100}%` : "";
}

export default function BillTable({ bill, onPaid }: {
  bill: TripBill;
  /** Lets the paid amounts be typed in (the cart); without it they're shown only. */
  onPaid?: (storeId: number, amount: number | null) => void;
}) {
  return (
    <div className={styles.scrollX}>
      <table className={styles.table}>
        <thead>
          <tr><th>Store</th><th>Subtotal</th><th>Tax</th><th>Total</th><th>Paid</th></tr>
        </thead>
        <tbody>
          {bill.stores.map((s) => (
            <tr key={s.storeId}>
              <td>{s.storeName}<div className={styles.sub}>{s.items} item{s.items === 1 ? "" : "s"}</div></td>
              <td>{money(s.subtotal)}</td>
              <td>{s.taxIncluded || s.taxUnknown ? "" : money(s.tax)}<div className={styles.sub}>{taxNote(s)}</div></td>
              <td><b>{money(s.total)}</b></td>
              <td>
                {onPaid ? (
                  <input type="number" min={0} step="0.01" inputMode="decimal" placeholder="receipt"
                    aria-label={`Paid at ${s.storeName}`} defaultValue={s.paid ?? ""} key={`${s.storeId}:${s.paid ?? ""}`}
                    onBlur={(e) => onPaid(s.storeId, e.target.value === "" ? null : Number(e.target.value))} />
                ) : s.paid != null ? money(s.paid) : ""}
                {s.paid != null && <div className={s.paid > s.total ? styles.sale : styles.sub}>
                  {s.paid > s.total ? "+" : ""}{money(Math.round((s.paid - s.total) * 100) / 100)} vs estimate</div>}
              </td>
            </tr>
          ))}
          {bill.stores.length > 1 && (
            <tr>
              <td><b>Trip</b></td><td>{money(bill.subtotal)}</td><td>{money(bill.tax)}</td><td><b>{money(bill.total)}</b></td>
              <td>{bill.paid != null ? <b>{money(bill.paid)}</b> : ""}</td>
            </tr>
          )}
        </tbody>
      </table>
      <p className={styles.sub}>
        {bill.taxUnknown && "Tax is left out where potHole has no rate for the store's state. "}
        {bill.saleSavings > 0 && `Sales take ${money(bill.saleSavings)} off. `}
        {bill.typicalSavings > 0 && `${money(bill.typicalSavings)} under the typical prices nearby. `}
        {bill.difference != null && (bill.difference > 0
          ? `Paid ${money(bill.difference)} more than the estimate.`
          : bill.difference < 0 ? `Paid ${money(-bill.difference)} less than the estimate.` : "Paid exactly the estimate.")}
      </p>
    </div>
  );
}
