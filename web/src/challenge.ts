// The part of cb 0.6.3 pages/challenge.rs that other pages share. Task 9 (the challenge page)
// extends this file.
import { avatar, concat, Href, text, untrusted, type Html } from "./html.ts";

/** A person: their GitHub avatar (when the login passes `Href.user`'s rule) and their login,
 * crowned (`♛`) when they hold the record. */
export function person(login: string, crowned: boolean): Html {
  const parts: Html[] = [];
  const src = Href.avatar(login, 64);
  if (src !== null) parts.push(avatar(src, "av", 24));
  if (crowned) parts.push(text("♛ "));
  parts.push(untrusted(login));
  return concat(parts);
}
