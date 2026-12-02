import DOMPurify from "dompurify";

/** Markdown from language servers (doc comments of any dependency) becomes HTML in this privileged webview:
 * no forms, frames, styles or links (a link would navigate the app's own window). Code highlighting keeps its
 * `<span class>` markup. */
export const sanitizeHTML = (html: string): string =>
  DOMPurify.sanitize(html, {
    FORBID_TAGS: ["style", "iframe", "frame", "form", "input", "button", "textarea", "select", "object", "embed", "link", "meta", "base", "svg", "math"],
    FORBID_ATTR: ["style", "href", "xlink:href", "action", "formaction", "srcset"],
  });
