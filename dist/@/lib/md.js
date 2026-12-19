// Small markdown renderer for issue/PR/comment bodies and READMEs.
// Output is built only through html``, so every piece of source text is escaped; raw HTML in the
// source shows up as text. Links are kept only for http(s), mailto and relative URLs.

import { html, join, EMPTY } from "./html.js";
import { href } from "./route.js";

const MAX_DEPTH = 8;

export function safeUrl(u) {
  const s = String(u ?? "");
  if (!s || s.length > 2048) return null;
  if (/[\u0000- \u007f-\u009f\\]/.test(s)) return null;
  if (s.startsWith("//")) return null;
  if (s.startsWith("#")) return s;
  // Any colon before the first "/" or "?" counts as a scheme (also catches "&#106;avascript:").
  const colon = s.indexOf(":");
  const sep = s.search(/[/?]/);
  if (colon !== -1 && (sep === -1 || colon < sep)) {
    return /^(https?|mailto):/i.test(s) ? s : null;
  }
  return s;
}

// ---------- inline ----------

const INLINE = new RegExp(
  [
    String.raw`(?<code>(?<ticks>` + "`+" + String.raw`)(?<codeText>[\s\S]*?[^` + "`" + String.raw`])\k<ticks>(?!` + "`" + String.raw`))`,
    String.raw`(?<auto><(?<autoUrl>https?://[^\s<>]+|mailto:[^\s<>]+)>)`,
    String.raw`(?<link>!?\[(?<linkText>(?:[^\[\]\n]|\[[^\[\]\n]*\])+)\]\(\s*(?<linkUrl>[^\s()]*(?:\([^\s()]*\)[^\s()]*)*)(?:\s+"[^"\n]*")?\s*\))`,
    String.raw`(?<strong>\*\*(?<strongText>[^\s*](?:[\s\S]*?[^\s*])?)\*\*|__(?<strongText2>[^\s_](?:[\s\S]*?[^\s_])?)__)`,
    String.raw`(?<del>~~(?<delText>[^\s~](?:[\s\S]*?[^\s~])?)~~)`,
    String.raw`(?<em>\*(?<emText>[^\s*](?:[^*]*?[^\s*])?)\*|(?<![A-Za-z0-9])_(?<emText2>[^\s_](?:[^_]*?[^\s_])?)_(?![A-Za-z0-9]))`,
    String.raw`(?<url>https?://[^\s<>"'` + "`" + String.raw`]*[^\s<>"'` + "`" + String.raw`.,;:!?)\]])`,
    String.raw`(?<ref>(?<![\w&/#])#(?<refNum>[1-9][0-9]{0,8})\b)`,
    String.raw`(?<sha>(?<![\w/.-])(?=[0-9a-f]*[a-f])(?=[0-9a-f]*[0-9])[0-9a-f]{7,40}(?![\w/-]))`,
    String.raw`(?<escape>\\(?<escaped>[!-/:-@\[-` + "`" + String.raw`{-~]))`,
    String.raw`(?<br>\n)`,
  ].join("|"),
  "g",
);

function inline(src, ctx, depth = 0) {
  if (depth > MAX_DEPTH) return html`${src}`;
  const out = [];
  let last = 0;
  const re = new RegExp(INLINE.source, "g");
  let m;
  while ((m = re.exec(src)) !== null) {
    if (m.index > last) out.push(src.slice(last, m.index));
    last = m.index + m[0].length;
    const g = m.groups;
    if (g.code !== undefined) {
      out.push(html`<code>${g.codeText.replace(/^ (.+) $/s, "$1")}</code>`);
    } else if (g.auto !== undefined) {
      const u = safeUrl(g.autoUrl);
      out.push(u ? html`<a href="${u}" rel="noopener noreferrer">${g.autoUrl}</a>` : g.auto);
    } else if (g.link !== undefined) {
      // ctx.rel maps relative links (e.g. README -> sibling file); its output is checked again.
      const raw = safeUrl(g.linkUrl);
      const u = raw && ctx.rel ? safeUrl(ctx.rel(raw)) : raw;
      const text = inline(g.linkText, { ...ctx, noLinks: true }, depth + 1);
      if (!u || ctx.noLinks) out.push(text);
      else out.push(html`<a href="${u}" rel="noopener noreferrer">${text}</a>`);
    } else if (g.strong !== undefined) {
      out.push(html`<strong>${inline(g.strongText ?? g.strongText2, ctx, depth + 1)}</strong>`);
    } else if (g.del !== undefined) {
      out.push(html`<del>${inline(g.delText, ctx, depth + 1)}</del>`);
    } else if (g.em !== undefined) {
      out.push(html`<em>${inline(g.emText ?? g.emText2, ctx, depth + 1)}</em>`);
    } else if (g.url !== undefined) {
      const u = safeUrl(g.url);
      out.push(u && !ctx.noLinks ? html`<a href="${u}" rel="noopener noreferrer">${g.url}</a>` : g.url);
    } else if (g.ref !== undefined) {
      out.push(ctx.repo && !ctx.noLinks ? html`<a href="${href.issue(ctx.repo, Number(g.refNum))}">${g.ref}</a>` : g.ref);
    } else if (g.sha !== undefined) {
      out.push(
        ctx.repo && ctx.commits && !ctx.noLinks
          ? html`<a class="sha" href="${href.commit(ctx.repo, g.sha)}">${g.sha.slice(0, 7)}</a>`
          : html`<span class="sha">${g.sha}</span>`,
      );
    } else if (g.escape !== undefined) {
      out.push(g.escaped);
    } else if (g.br !== undefined) {
      out.push(html`<br>`);
    }
  }
  if (last < src.length) out.push(src.slice(last));
  return join(out);
}

// ---------- blocks ----------

const FENCE = /^ {0,3}(`{3,}|~{3,})\s*([^`\s]*)[^`]*$/;
const HEADING = /^ {0,3}(#{1,6})(?:[ \t]+(.*?))?(?:[ \t]+#+)?[ \t]*$/;
const HR = /^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/;
const QUOTE = /^ {0,3}> ?/;
const LIST = /^( {0,3})([-*+]|(\d{1,9})[.)])([ \t]+|$)/;
const TABLE_SEP = /^ {0,3}\|?(?:\s*:?-+:?\s*\|)*\s*:?-+:?\s*\|?\s*$/;

const isBlockStart = (line) => FENCE.test(line) || HEADING.test(line) || HR.test(line) || QUOTE.test(line) || LIST.test(line);

function cells(line) {
  let s = line.trim();
  if (s.startsWith("|")) s = s.slice(1);
  if (s.endsWith("|") && !s.endsWith("\\|")) s = s.slice(0, -1);
  return s.split(/(?<!\\)\|/).map((c) => c.trim().replace(/\\\|/g, "|"));
}

function blocks(lines, ctx, depth) {
  if (depth > MAX_DEPTH) return html`<p>${lines.join("\n")}</p>`;
  const out = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (/^\s*$/.test(line)) {
      i++;
      continue;
    }
    let m = FENCE.exec(line);
    if (m) {
      const fence = m[1];
      const body = [];
      i++;
      while (i < lines.length && !new RegExp(`^ {0,3}${fence[0] === "`" ? "`" : "~"}{${fence.length},}\\s*$`).test(lines[i])) {
        body.push(lines[i]);
        i++;
      }
      i++;
      out.push(html`<pre><code data-lang="${m[2]}">${body.join("\n")}</code></pre>`);
      continue;
    }
    m = HEADING.exec(line);
    if (m) {
      const level = m[1].length;
      out.push(html`<h${String(level)}>${inline(m[2] || "", ctx, depth)}</h${String(level)}>`);
      i++;
      continue;
    }
    if (HR.test(line)) {
      out.push(html`<hr>`);
      i++;
      continue;
    }
    if (QUOTE.test(line)) {
      const body = [];
      while (i < lines.length && QUOTE.test(lines[i])) body.push(lines[i++].replace(QUOTE, ""));
      out.push(html`<blockquote>${blocks(body, ctx, depth + 1)}</blockquote>`);
      continue;
    }
    m = LIST.exec(line);
    if (m) {
      const ordered = m[3] !== undefined;
      const start = ordered ? Number(m[3]) : 1;
      const items = [];
      let loose = false;
      while (i < lines.length) {
        const lm = LIST.exec(lines[i]);
        if (!lm || (lm[3] !== undefined) !== ordered) break;
        const indent = lm[0].length;
        const body = [lines[i].slice(indent)];
        i++;
        while (i < lines.length) {
          const l = lines[i];
          if (/^\s*$/.test(l)) {
            const nxt = lines[i + 1];
            if (nxt !== undefined && /^\s{2,}\S/.test(nxt)) {
              body.push("");
              loose = true;
              i++;
              continue;
            }
            break;
          }
          if (/^\s{2,}\S/.test(l)) body.push(l.replace(new RegExp(`^ {0,${Math.max(indent, 2)}}`), ""));
          else if (!isBlockStart(l)) body.push(l);
          else break;
          i++;
        }
        items.push(body);
        const nm = LIST.exec(lines[i + 1] ?? "");
        if (i < lines.length && /^\s*$/.test(lines[i]) && nm && (nm[3] !== undefined) === ordered) {
          loose = true;
          i++;
        }
      }
      const lis = items.map((body) => {
        let task = null;
        const tm = /^\[([ xX])\][ \t]+/.exec(body[0]);
        if (tm) {
          task = tm[1] !== " ";
          body = [body[0].slice(tm[0].length), ...body.slice(1)];
        }
        const simple = !loose && !body.some((l) => isBlockStart(l) || /^\s*$/.test(l));
        const content = simple ? inline(body.join("\n"), ctx, depth + 1) : blocks(body, ctx, depth + 1);
        const box = task === null ? EMPTY : html`<input type="checkbox" disabled${task ? html` checked` : EMPTY}> `;
        return html`<li${task === null ? EMPTY : html` class="task"`}>${box}${content}</li>`;
      });
      out.push(ordered ? html`<ol${start !== 1 ? html` start="${start}"` : EMPTY}>${lis}</ol>` : html`<ul>${lis}</ul>`);
      continue;
    }
    // GFM: the delimiter row needs a pipe and one cell per header cell, so "a | b" then "---"
    // stays a paragraph and a rule.
    const sep = lines[i + 1] ?? "";
    if (line.includes("|") && sep.includes("|") && TABLE_SEP.test(sep) && cells(sep).length === cells(line).length) {
      const head = cells(line);
      i += 2;
      const rows = [];
      while (i < lines.length && lines[i].includes("|") && !/^\s*$/.test(lines[i])) rows.push(cells(lines[i++]));
      out.push(
        html`<div class="tw"><table><thead><tr>${head.map((c) => html`<th>${inline(c, ctx, depth + 1)}</th>`)}</tr></thead><tbody>${rows.map(
          (r) => html`<tr>${head.map((_, k) => html`<td>${inline(r[k] ?? "", ctx, depth + 1)}</td>`)}</tr>`,
        )}</tbody></table></div>`,
      );
      continue;
    }
    const para = [];
    while (i < lines.length && !/^\s*$/.test(lines[i]) && !(para.length && isBlockStart(lines[i]))) {
      para.push(lines[i].replace(/^ {0,3}/, ""));
      i++;
    }
    out.push(html`<p>${inline(para.join("\n"), ctx, depth)}</p>`);
  }
  return join(out);
}

// ctx: { repo?, commits?, rel? }: repo enables #123 links, commits enables sha links, rel(url)
// rewrites relative link targets.
export function md(src, ctx = {}) {
  const text = String(src ?? "").replace(/\r\n?/g, "\n").replace(/\u0000/g, "�");
  return blocks(text.split("\n"), ctx, 0);
}
