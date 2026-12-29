import type { TFunction } from 'i18next';
import { parseNotes } from '@/components/WhatsNew/ReleaseNotes';
import type { BitbucketExplanation, ExplanationPlace } from '@/shared';
import { questionsAt, shuffledOptions, type Chapter } from './chapters';

/**
 * An explanation as one HTML file for somebody who does not have the app: every chapter under
 * another, what folds folds with `<details>`, and it holds no script and asks no server for
 * anything. Every text in it came from a model or a repository, so every one of them is escaped.
 */

/** What an explanation is of. */
export type ExplainedKind = 'pullRequest' | 'change';

export function escapeHtml(text: string): string {
  return text.replace(/[&<>"']/g, sign => `&#${sign.charCodeAt(0)};`);
}

/** One line of prose with its bold, italic and code. */
function line(text: string): string {
  return escapeHtml(text)
    .replace(/`([^`]+)`/g, '<code>$1</code>')
    // Not inside code: what stands between two tags of it is left as it is.
    .split(/(<code>.*?<\/code>)/)
    .map(part => (part.startsWith('<code>') ? part : part.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>').replace(/\*([^*\s][^*]*)\*/g, '<em>$1</em>')))
    .join('');
}

function prose(text: string | undefined): string {
  if (!text) return '';
  return parseNotes(text).map(block => {
    if (block.kind === 'heading') return `<h4>${line(block.text)}</h4>`;
    if (block.kind === 'paragraph') return `<p>${line(block.text)}</p>`;
    const items = block.items.map(item => `<li>${line(item)}</li>`).join('');
    return block.from === undefined ? `<ul>${items}</ul>` : `<ol start="${block.from}">${items}</ol>`;
  }).join('');
}

function code(places: ExplanationPlace[] | undefined, t: TFunction): string {
  return (places ?? []).map(place => {
    const range = place.from === place.to ? `${place.from}` : `${place.from}–${place.to}`;
    const rows = place.lines.map(each => {
      const notes = (place.notes ?? []).filter(note => note.line === each.n).map(note => `<p class="note">${line(note.text)}</p>`).join('');
      return `<div class="line${each.change ? ` ${each.change}` : ''}"><i>${each.n}</i><span>${escapeHtml(each.text) || ' '}</span></div>${notes}`;
    }).join('');
    return `<figure><figcaption><b>${escapeHtml(place.path)}</b>:${range}<span>${escapeHtml(t(place.side === 'old' ? 'code.old' : place.lines.some(each => each.change) ? 'code.new' : 'code.same'))}</span></figcaption><div class="code">${rows}</div></figure>`;
  }).join('');
}

const STYLE = `
:root{color-scheme:light dark;--bg:#fbfbf9;--ink:#1b2430;--soft:#465060;--dim:#5c6675;--line:#dfe3e8;--sunk:#f1f3f5;--mark:#1f6b57;--add:#e2f2e7;--del:#f9e2df;--note:#eef1fb}
@media (prefers-color-scheme:dark){:root{--bg:#16191d;--ink:#e8eaed;--soft:#b9c0c9;--dim:#949ca8;--line:#2d333b;--sunk:#1e2329;--mark:#7cc7ae;--add:#1c3327;--del:#3b2323;--note:#22283a}}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--ink);font:16px/1.65 system-ui,-apple-system,"Segoe UI",sans-serif}
main{max-width:880px;margin:0 auto;padding:48px 24px 96px}header{color:var(--dim);font-size:14px}header a{color:inherit}
h1{font-size:32px;line-height:1.2;letter-spacing:-.02em;margin:12px 0 20px;text-wrap:balance}h2{font-size:24px;line-height:1.3;margin:56px 0 12px;padding-top:24px;border-top:1px solid var(--line)}
h3{font-size:18px;margin:28px 0 6px}h4{font-size:15px;margin:16px 0 4px}p,ul,ol{margin:8px 0}ul,ol{padding-inline-start:22px}
nav ol{columns:2;font-size:15px}nav a{color:var(--mark)}.tag{margin-inline-start:8px;padding:1px 8px;border:1px solid var(--line);border-radius:99px;color:var(--dim);font-size:12px;font-weight:400}
.pair{display:grid;grid-template-columns:1fr 1fr;gap:16px}.pair>div{border-inline-start:2px solid var(--line);padding-inline-start:12px}.pair>.now{border-color:var(--mark)}.pair small,dt{color:var(--dim);font-size:13px}
code{padding:1px 5px;border-radius:4px;background:var(--sunk);font:.88em ui-monospace,Consolas,monospace}
figure{margin:12px 0;border:1px solid var(--line);border-radius:8px;overflow:hidden}figcaption{padding:6px 12px;border-bottom:1px solid var(--line);background:var(--sunk);font:12px ui-monospace,Consolas,monospace;overflow-wrap:anywhere}figcaption span{float:inline-end;color:var(--dim)}
.code{padding:6px 0;font:13px/1.55 ui-monospace,Consolas,monospace}.line{display:grid;grid-template-columns:52px 1fr}.line i{padding-inline-end:12px;color:var(--dim);font-style:normal;text-align:end;user-select:none}.line span{white-space:pre-wrap;overflow-wrap:anywhere}
.added{background:var(--add)}.removed{background:var(--del)}.note{margin:4px 12px 8px 52px;padding:6px 12px;border-inline-start:2px solid var(--mark);background:var(--note);font:14px/1.5 system-ui,sans-serif}
details{margin:10px 0}summary{cursor:pointer;color:var(--mark)}.flow{list-style:none;padding:0}.flow>li{border-inline-start:2px solid var(--line);padding:0 0 20px 20px}.flow h3{margin-top:0}
dl{display:grid;grid-template-columns:120px 1fr;gap:4px 16px}dd{margin:0}dd p:first-child{margin-top:0}.right{color:var(--mark);font-weight:600}.warn{padding:12px 16px;border-radius:8px;background:var(--sunk)}footer{margin-top:64px;color:var(--dim);font-size:13px}
@media (max-width:640px){.pair,dl{grid-template-columns:1fr}nav ol{columns:1}}@media print{main{max-width:none;padding:0}details{break-inside:avoid}}
`;

export function explanationHtml({ t, language, explanation, chapters, title, kind, name, url }: {
  t: TFunction;
  language: string;
  explanation: BitbucketExplanation;
  chapters: Chapter[];
  title: string;
  kind: ExplainedKind;
  /** Which one it is. Never a path of this computer: the file is for others. */
  name: string;
  /** The pull request's page on Bitbucket; a change has none. */
  url: string | null;
}): string {
  const { overview, concepts, decisions, quiz } = explanation.parts;
  const say = (key: string, options?: Record<string, unknown>) => escapeHtml(t(key, options));
  const fold = (summary: string, content: string) => (content ? `<details><summary>${summary}</summary>${content}</details>` : '');
  const shown = chapters.filter(chapter => chapter.state === 'ready');
  const nameOf = (chapter: Chapter) => (chapter.part === 'flows' ? line(chapter.name ?? '') : say(`chapter.${chapter.part}`));
  const show = (places: ExplanationPlace[] | undefined) => fold(say('code.show'), code(places, t));
  const tag = (text: string) => `<span class="tag">${text}</span>`;

  const asked = (chapter: Chapter) => {
    const questions = questionsAt(explanation, chapter, chapters);
    return questions.length ? `<h3>${say('export.asked')}</h3>${questions.map(each => fold(line(each.question), prose(each.answer))).join('')}` : '';
  };

  const bodyOf = (chapter: Chapter): string => {
    if (chapter.part === 'overview' && overview) {
      const changes = (overview.changes ?? []).map(change => `<h3>${line(change.topic)}</h3><div class="pair">${change.before ? `<div><small>${say('overview.before')}</small>${prose(change.before)}</div>` : ''}<div class="now"><small>${say(change.before ? 'overview.now' : 'overview.new')}</small>${prose(change.after)}</div></div>${show(change.code)}`).join('');
      const files = (overview.files ?? []).map(file => `<li><code>${escapeHtml(file.path)}</code> +${file.added} −${file.removed}${file.role ? `<br>${line(file.role)}` : ''}</li>`).join('');
      const unsure = [...(overview.unsure ?? []).map(line), ...(explanation.leftOut ? [say('leftOut', { count: explanation.leftOut })] : [])];
      return [
        prose(overview.summary),
        overview.why ? `<h3>${say('overview.why')}${overview.whySource ? tag(say(`source.${overview.whySource}`)) : ''}</h3>${prose(overview.why)}` : '',
        changes,
        files ? fold(say('overview.files', { count: overview.files?.length }), `<ul>${files}</ul>`) : '',
        unsure.length ? `<div class="warn"><b>${say('overview.unsure')}</b><ul>${unsure.map(each => `<li>${each}</li>`).join('')}</ul></div>` : '',
      ].join('');
    }
    if (chapter.part === 'concepts' && concepts) {
      return concepts.concepts.map(each => `<h3>${line(each.term)}${tag(say(`concepts.kind.${each.kind}`))}</h3>${prose(each.simple)}${each.here ? `<p><b>${say('concepts.here')}</b></p>${prose(each.here)}` : ''}${each.detail ? fold(say('concepts.detail'), prose(each.detail)) : ''}${show(each.code)}`).join('');
    }
    if (chapter.flow) {
      const { flow } = chapter;
      const facts = (['starts', 'input', 'output'] as const).map(name => (flow[name] ? `<dt>${say(`flow.${name}`)}</dt><dd>${line(flow[name])}</dd>` : '')).join('');
      const steps = flow.steps.map((step, index) => `<li><h3>${index + 1}. ${line(step.title)}${tag(say(`flow.kind.${step.kind}`))}</h3>${prose(step.text)}${code(step.code, t)}${step.before ? fold(say('flow.before'), prose(step.before.text) + code(step.before.code, t)) : ''}</li>`).join('');
      return `${prose(flow.goal)}${facts ? `<dl>${facts}</dl>` : ''}<ol class="flow">${steps}</ol>`;
    }
    if (chapter.part === 'decisions' && decisions) {
      const row = (key: string, text: string | undefined, after = '') => (text ? `<dt>${say(key)}</dt><dd>${prose(text)}${after}</dd>` : '');
      return [
        ...(decisions.decisions ?? []).map(each => `<h3>${line(each.title)}</h3><dl>${row('decisions.choice', each.choice)}${row('decisions.reason', each.reason, tag(say(`source.${each.reasonSource}`)))}${row('decisions.alternative', each.alternative)}${row('decisions.cost', each.cost)}</dl>${show(each.code)}`),
        decisions.risks?.length ? `<h3>${say('decisions.risks')}</h3>` : '',
        ...(decisions.risks ?? []).map(each => `<div class="warn"><b>${line(each.title)}</b>${prose(each.text)}${each.handled ? `<p><b>${say('decisions.handled')}</b></p>${prose(each.handled)}` : `<p><b>${say('decisions.unhandled')}</b></p>`}${show(each.code)}</div>`),
        decisions.questions?.length ? `<h3>${say('decisions.questions')}</h3>` : '',
        ...(decisions.questions ?? []).map(each => fold(line(each.question), prose(each.answer) + code(each.code, t))),
      ].join('');
    }
    if (chapter.part === 'quiz' && quiz) {
      const questions = (quiz.questions ?? []).map((each, index) => {
        const answer = each.type === 'open'
          ? prose(each.expected)
          : `<ul>${shuffledOptions(each).map(option => `<li${option.right ? ' class="right"' : ''}>${line(option.text)}${option.why ? prose(option.why) : ''}</li>`).join('')}</ul>`;
        const options = each.type === 'open' ? '' : `<ul>${shuffledOptions(each).map(option => `<li>${line(option.text)}</li>`).join('')}</ul>`;
        return `<h3>${index + 1}. ${line(each.question)}</h3>${code(each.code, t)}${options}${fold(say('quiz.show'), answer)}`;
      }).join('');
      const tasks = (quiz.tasks ?? []).map(each => `<h3>${line(each.title)}</h3>${prose(each.text)}${code(each.code, t)}${each.answer ? fold(say('quiz.taskAnswer'), prose(each.answer)) : ''}`).join('');
      return questions + (tasks ? `<h3>${say('quiz.tasks')}</h3>${tasks}` : '');
    }
    return '';
  };

  const link = url && /^https?:\/\//i.test(url) ? `<a href="${escapeHtml(url)}" rel="noreferrer noopener">${escapeHtml(name)}</a>` : escapeHtml(name);
  const made = explanation.explainedAt ? new Date(explanation.explainedAt).toLocaleString(language) : '';
  const sections = shown.map((chapter, index) => (index === 0
    ? `<section id="c0">${bodyOf(chapter)}${asked(chapter)}</section>`
    : `<section id="c${index}"><h2>${nameOf(chapter)}</h2>${bodyOf(chapter)}${asked(chapter)}</section>`)).join('');
  return `<!DOCTYPE html>
<html lang="${escapeHtml(language)}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
<title>${escapeHtml(title || name)}</title><style>${STYLE}</style></head>
<body><main><header>${link}${title ? ` · ${escapeHtml(title)}` : ''}${explanation.commit ? ` · <code>${escapeHtml(explanation.commit.slice(0, 7))}</code>` : ''}</header>
<h1>${line(overview?.headline ?? title)}</h1>
<nav><ol>${shown.map((chapter, index) => `<li><a href="#c${index}">${nameOf(chapter)}</a></li>`).join('')}</ol></nav>
${sections}
<footer>${say(kind === 'change' ? 'change.export.foot' : 'export.foot', { date: made })}</footer></main></body></html>
`;
}
