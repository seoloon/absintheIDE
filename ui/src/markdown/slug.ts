/** GitHub-like heading anchor: lower case, punctuation removed (letters of any script kept), spaces → "-". */
export function slug(text: string): string {
  return text.toLowerCase().trim().replace(/[^\p{L}\p{N}\s-]/gu, "").replace(/\s/g, "-");
}
