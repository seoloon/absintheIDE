/** The answer's text as the message: no code fence around it. */
export const cleanMessage = (text: string): string => text.trim().replace(/^```[a-z]*\n([\s\S]*?)\n```$/, "$1").trim();
