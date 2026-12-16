// Keeps the Schema.org JSON-LD honest (see "Structured data" in index.md).
// Fails unless:
//   - the site graph and the FAQPage serialize to valid JSON with no "<" left
//     (serializeJsonLd escapes it) and parse back to the same value;
//   - each node has an @id and the properties its type needs, and every
//     {"@id": ...} reference points at a node that exists;
//   - softwareVersion equals the version the home page calls current, and,
//     when the main repo's CHANGELOG.md is beside this site, that version is
//     released there on datePublished;
//   - every URL is absolute https, and no email address appears anywhere;
//   - the FAQ has 8 to 12 entries whose JSON-LD Question/Answer text equals
//     the visible question and answer.
// With --build it also reads the prerendered build/: every page carries the
// site graph exactly as built here, and build/faq/index.html carries the
// FAQPage, whose text equals the visible questions and answers in its HTML.
//
// Loads the TypeScript sources directly, which needs Node's type stripping
// (Node 23.6 or newer; package.json asks for 26).
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join, relative } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { faq } from '../src/lib/faq.ts';
import { faqPageJsonLd, serializeJsonLd, siteGraph } from '../src/lib/jsonld.ts';
import { currentRelease } from '../src/lib/site.ts';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const errors = [];
const fail = (msg) => errors.push(msg);

const required = {
  WebSite: ['url', 'name', 'inLanguage', 'publisher', 'potentialAction'],
  Organization: ['name', 'url', 'logo', 'sameAs'],
  Person: ['name', 'url'],
  SoftwareApplication: [
    'name', 'alternateName', 'description', 'applicationCategory', 'applicationSubCategory',
    'operatingSystem', 'softwareVersion', 'offers', 'license', 'url', 'downloadUrl',
    'installUrl', 'softwareHelp', 'screenshot', 'author', 'inLanguage', 'isAccessibleForFree'
  ],
  SoftwareSourceCode: ['name', 'codeRepository', 'programmingLanguage', 'license'],
  FAQPage: ['url', 'name', 'mainEntity'],
  Question: ['name', 'acceptedAnswer'],
  Answer: ['text'],
  SearchAction: ['target', 'query-input'],
  Offer: ['price', 'priceCurrency']
};

// Walks a JSON-LD value: checks required properties, URLs and emails, and
// collects node @ids and @id references.
function walk(value, path, defined, referenced) {
  if (Array.isArray(value)) return value.forEach((v, i) => walk(v, `${path}[${i}]`, defined, referenced));
  if (value && typeof value === 'object') {
    const type = value['@type'];
    if (type) {
      for (const key of required[type] ?? [])
        if (value[key] === undefined || value[key] === '') fail(`${path}: ${type} lacks "${key}"`);
      if (['WebSite', 'Organization', 'Person', 'SoftwareApplication', 'SoftwareSourceCode', 'FAQPage'].includes(type)) {
        if (!value['@id']) fail(`${path}: ${type} has no @id`);
        else defined.add(value['@id']);
      }
    } else if (value['@id'] && Object.keys(value).length === 1) referenced.add(value['@id']);
    for (const [k, v] of Object.entries(value)) walk(v, `${path}.${k}`, defined, referenced);
    return;
  }
  if (typeof value !== 'string') return;
  if (/[^\s@"]+@[^\s@"]+\.[a-z]{2,}/i.test(value) || /mailto:/i.test(value)) fail(`${path}: looks like an email address`);
  const isUrlKey = /(^|\.)(url|urlTemplate|@id|logo|sameAs|license|downloadUrl|installUrl|codeRepository|releaseNotes)(\[\d+\])?$/.test(path);
  if (isUrlKey || /^[a-z][a-z0-9+.-]*:\/\//i.test(value)) {
    if (!/^https:\/\/[^/\s]+/.test(value)) fail(`${path}: "${value}" is not an absolute https URL`);
  }
}

function checkDoc(name, data) {
  const json = serializeJsonLd(data);
  if (json.includes('<')) fail(`${name}: serialized JSON still contains "<"`);
  let parsed;
  try {
    parsed = JSON.parse(json);
  } catch (e) {
    return fail(`${name}: not valid JSON: ${e.message}`);
  }
  if (!isDeepStrictEqual(parsed, data)) fail(`${name}: does not survive a JSON round trip`);
  if (parsed['@context'] !== 'https://schema.org') fail(`${name}: @context is not https://schema.org`);
  return parsed;
}

const graph = checkDoc('site graph', siteGraph());
const faqPage = checkDoc('FAQPage', faqPageJsonLd(faq));
const defined = new Set();
const referenced = new Set();
walk(graph, 'site', defined, referenced);
walk(faqPage, 'faq', defined, referenced);
for (const id of referenced) if (!defined.has(id)) fail(`reference to ${id}, which no node defines`);

// The software's version and date.
const software = graph['@graph'].find((n) => n['@type'] === 'SoftwareApplication');
const home = readFileSync(join(root, 'src/routes/+page.svelte'), 'utf8');
const stated = home.match(/The current release is (\d+\.\d+\.\d+)\./);
if (!stated) fail('src/routes/+page.svelte no longer says "The current release is X.Y.Z."');
else if (software.softwareVersion !== stated[1])
  fail(`softwareVersion ${software.softwareVersion} differs from the home page's current release ${stated[1]}`);
const changelogPath = join(root, '../CHANGELOG.md');
if (existsSync(changelogPath)) {
  const changelog = readFileSync(changelogPath, 'utf8');
  const heading = changelog.match(new RegExp(`^## \\[${software.softwareVersion.replaceAll('.', '\\.')}\\] - (\\d{4}-\\d{2}-\\d{2})`, 'm'));
  if (!heading) fail(`CHANGELOG.md has no released section for ${software.softwareVersion}`);
  else if (software.datePublished !== heading[1])
    fail(`datePublished ${software.datePublished} differs from CHANGELOG.md's ${heading[1]}`);
} else if (software.datePublished && software.datePublished !== currentRelease.date) {
  fail('datePublished differs from currentRelease.date');
}

// The FAQ data and its JSON-LD.
if (faq.length < 8 || faq.length > 12) fail(`the FAQ has ${faq.length} entries, not 8 to 12`);
const ids = new Set();
faq.forEach((item, i) => {
  if (ids.has(item.id)) fail(`FAQ id "${item.id}" is used twice`);
  ids.add(item.id);
  if (/[<>]/.test(item.question + item.answer)) fail(`FAQ "${item.id}" has markup; answers are plain text`);
  if (!item.source?.href || !item.source?.label) fail(`FAQ "${item.id}" links to no source page`);
  const q = faqPage.mainEntity[i];
  if (q?.name !== item.question || q?.acceptedAnswer?.text !== item.answer)
    fail(`FAQPage entry ${i + 1} differs from the visible FAQ item "${item.id}"`);
});
if (faqPage.mainEntity.length !== faq.length) fail('FAQPage has a different number of questions than the FAQ');

// The prerendered HTML.
const decode = (s) =>
  s
    .replace(/<!--[\s\S]*?-->/g, '')
    .replace(/<[^>]+>/g, '')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&amp;/g, '&')
    .trim();
const scriptsIn = (html) =>
  [...html.matchAll(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/g)].map((m) => m[1]);

if (process.argv.includes('--build')) {
  const build = join(root, 'build');
  if (!existsSync(build)) fail('--build: there is no build/; run pnpm run build first');
  else {
    const pages = [];
    const find = (dir) => {
      for (const f of readdirSync(dir)) {
        const p = join(dir, f);
        if (statSync(p).isDirectory()) find(p);
        else if (f === 'index.html') pages.push(p);
      }
    };
    find(build);
    for (const page of pages) {
      const name = relative(root, page);
      const blocks = scriptsIn(readFileSync(page, 'utf8'));
      const graphs = blocks.map((b) => {
        try {
          return JSON.parse(b);
        } catch (e) {
          fail(`${name}: JSON-LD is not valid JSON: ${e.message}`);
          return null;
        }
      });
      const site = graphs.filter((g) => g && g['@graph']);
      if (site.length !== 1) fail(`${name}: has ${site.length} site graphs, not 1`);
      else if (!isDeepStrictEqual(site[0], graph)) fail(`${name}: its site graph differs from src/lib/jsonld.ts's`);
      if (blocks.some((b) => b.includes('<'))) fail(`${name}: JSON-LD contains an unescaped "<"`);
    }
    const faqHtmlPath = join(build, 'faq/index.html');
    if (!existsSync(faqHtmlPath)) fail('build/faq/index.html is missing');
    else {
      const html = readFileSync(faqHtmlPath, 'utf8');
      const built = scriptsIn(html).map((b) => JSON.parse(b)).find((g) => g['@type'] === 'FAQPage');
      const questions = [...html.matchAll(/<h2[^>]*class="site-faq-question"[^>]*>([\s\S]*?)<\/h2>/g)].map((m) => decode(m[1]));
      const answers = [...html.matchAll(/<p class="site-faq-answer">([\s\S]*?)<\/p>/g)].map((m) => decode(m[1]));
      if (!built) fail('build/faq/index.html has no FAQPage JSON-LD');
      else if (questions.length !== built.mainEntity.length || answers.length !== built.mainEntity.length)
        fail(`build/faq/index.html shows ${questions.length} questions and ${answers.length} answers, its JSON-LD ${built.mainEntity.length}`);
      else
        built.mainEntity.forEach((q, i) => {
          if (q.name !== questions[i]) fail(`build/faq: question ${i + 1} JSON-LD "${q.name}" differs from visible "${questions[i]}"`);
          if (q.acceptedAnswer.text !== answers[i]) fail(`build/faq: answer ${i + 1} in JSON-LD differs from the visible answer`);
        });
      console.log(`built HTML: checked the JSON-LD of ${pages.length} pages and ${answers.length} visible FAQ answers`);
    }
  }
}

if (errors.length) {
  console.error(errors.join('\n'));
  process.exit(1);
}
console.log(
  `JSON-LD OK (${defined.size} nodes, Vix ${software.softwareVersion} of ${software.datePublished}, ${faq.length} FAQ entries)`
);
