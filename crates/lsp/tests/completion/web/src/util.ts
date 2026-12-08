/** Formats a price in euros. */
export function formatPriceInEuros(cents: number): string {
  return `${(cents / 100).toFixed(2)} €`;
}
