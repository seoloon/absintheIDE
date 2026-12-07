/** A permission as the user reads it before accepting. */
export function permissionText(permission: string): string {
  const [kind, ...rest] = permission.split(":");
  const what = rest.join(":");
  if (kind === "process") return `Lancer le programme « ${what} » (non isolé : il peut tout ce que vous pouvez)`;
  if (kind === "network") return `Contacter ${what} sur Internet`;
  if (kind === "fs") return what === "project:write" ? "Modifier les fichiers du projet" : "Lire les fichiers du projet";
  if (kind === "documents") return "Lire les documents ouverts";
  if (kind === "secrets") return "Garder ses propres secrets dans le trousseau du système";
  return permission;
}
