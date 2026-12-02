/** Dirty/conflict state of documents, fed by `docStatus` core events, read by tabs and editors. */
type Status = { dirty: boolean; conflict: boolean };
const statuses = new Map<number, Status>();
const listeners = new Set<() => void>();

export function setDocStatus(doc: number, s: Status) {
  statuses.set(doc, s);
  listeners.forEach((l) => l());
}

// Same object every time: useSyncExternalStore compares snapshots by identity.
const CLEAN: Status = Object.freeze({ dirty: false, conflict: false });

export function docStatus(doc: number): Status {
  return statuses.get(doc) ?? CLEAN;
}

export function subscribeDocStatus(l: () => void): () => void {
  listeners.add(l);
  return () => listeners.delete(l);
}
