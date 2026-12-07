import { tr } from "../lib/i18n.ts";
/** A permission as the user reads it before accepting. */
export function permissionText(permission: string): string {
  const [kind, ...rest] = permission.split(":");
  const what = rest.join(":");
  if (kind === "process") return tr("permissionText.run_the_program_not_isolated", { what });
  if (kind === "network") return tr("permissionText.contact_on_the_internet", { what });
  if (kind === "fs") return what === "project:write" ? tr("permissionText.modify_project_files") : tr("permissionText.read_project_files");
  if (kind === "documents") return tr("permissionText.read_open_documents");
  if (kind === "secrets") return tr("permissionText.keep_its_own_secrets_in");
  return permission;
}
