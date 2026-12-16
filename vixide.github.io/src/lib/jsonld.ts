// Schema.org JSON-LD, so search engines can read the official facts about
// Vix (see "Structured data" in index.md). +layout.svelte puts siteGraph() on
// every page; the FAQ page adds faqPageJsonLd(faq). Every node has an @id
// under https://vixide.github.io/ and the nodes link to each other by it.
// scripts/check-jsonld.js validates both, and the prerendered HTML.

import type { FaqItem } from './faq.ts';
import {
  currentRelease,
  docsUrl,
  homeDescription,
  repoUrl,
  siteUrl,
  uiLanguages
} from './site.ts';

type Json = string | number | boolean | null | Json[] | { [key: string]: Json };
export type JsonLd = { [key: string]: Json };

export const ids = {
  website: `${siteUrl}#website`,
  organization: `${siteUrl}#organization`,
  author: `${siteUrl}#author`,
  software: `${siteUrl}#software`,
  source: `${siteUrl}#source-code`,
  faq: `${siteUrl}faq/#faq`
} as const;

/** The SPDX URLs of the seven licenses Vix offers (CITATION.cff, Cargo.toml). */
export const licenses = [
  'Apache-2.0',
  'BSD-3-Clause',
  'MIT',
  'GPL-2.0-only',
  'GPL-3.0-only',
  'OGL-UK-3.0',
  'CC-BY-SA-4.0'
].map((id) => `https://spdx.org/licenses/${id}.html`);

const socialCard = `${siteUrl}assets/social-card.png`;
const orcid = 'https://orcid.org/0009-0000-4681-282X';

/** The site-wide graph: WebSite, Organization, Person, SoftwareApplication, SoftwareSourceCode. */
export function siteGraph(): JsonLd {
  return {
    '@context': 'https://schema.org',
    '@graph': [
      {
        '@type': 'WebSite',
        '@id': ids.website,
        url: siteUrl,
        name: 'Vix',
        inLanguage: 'en',
        publisher: { '@id': ids.organization },
        about: { '@id': ids.software },
        potentialAction: {
          '@type': 'SearchAction',
          target: {
            '@type': 'EntryPoint',
            urlTemplate: `${docsUrl}?search={search_term_string}`
          },
          'query-input': 'required name=search_term_string'
        }
      },
      {
        '@type': 'Organization',
        '@id': ids.organization,
        name: 'vixide',
        url: 'https://github.com/vixide',
        logo: { '@type': 'ImageObject', url: `${siteUrl}assets/favicon.svg` },
        sameAs: ['https://github.com/vixide', repoUrl]
      },
      {
        // CITATION.cff's author, by name and ORCID only.
        '@type': 'Person',
        '@id': ids.author,
        name: 'Joel Parker Henderson',
        url: orcid,
        sameAs: [orcid]
      },
      {
        '@type': 'SoftwareApplication',
        '@id': ids.software,
        name: 'Vix',
        alternateName: 'Vix IDE',
        description: homeDescription,
        applicationCategory: 'DeveloperApplication',
        applicationSubCategory: 'Text editor',
        operatingSystem: 'Linux, macOS, Windows',
        softwareVersion: currentRelease.version,
        datePublished: currentRelease.date,
        offers: { '@type': 'Offer', price: '0', priceCurrency: 'USD' },
        isAccessibleForFree: true,
        license: licenses,
        url: repoUrl,
        sameAs: [repoUrl, 'https://crates.io/crates/vix', 'https://crates.io/crates/vix-tui'],
        downloadUrl: `${siteUrl}install/`,
        installUrl: `${siteUrl}install/`,
        softwareHelp: { '@type': 'CreativeWork', url: docsUrl },
        releaseNotes: `${repoUrl}/blob/main/CHANGELOG.md`,
        screenshot: { '@type': 'ImageObject', url: socialCard, width: '1200', height: '630' },
        inLanguage: [...uiLanguages],
        author: { '@id': ids.author },
        publisher: { '@id': ids.organization }
      },
      {
        '@type': 'SoftwareSourceCode',
        '@id': ids.source,
        name: 'Vix',
        codeRepository: repoUrl,
        programmingLanguage: { '@type': 'ComputerLanguage', name: 'Rust' },
        license: licenses,
        author: { '@id': ids.author },
        targetProduct: { '@id': ids.software }
      }
    ]
  };
}

/** The FAQ page's FAQPage, built from the same items the page shows. */
export function faqPageJsonLd(items: FaqItem[]): JsonLd {
  return {
    '@context': 'https://schema.org',
    '@type': 'FAQPage',
    '@id': ids.faq,
    url: `${siteUrl}faq/`,
    name: 'Vix: frequently asked questions',
    inLanguage: 'en',
    isPartOf: { '@id': ids.website },
    about: { '@id': ids.software },
    mainEntity: items.map((item) => ({
      '@type': 'Question',
      name: item.question,
      acceptedAnswer: {
        '@type': 'Answer',
        text: item.answer,
        url: new URL(item.source.href, siteUrl).href
      }
    }))
  };
}

/**
 * JSON for inside a <script> element: every "<" becomes the JSON escape
 * \u003c, so no "</script>" (or "<!--") in a value can end the element
 * early. The JSON still parses to the same value.
 */
export function serializeJsonLd(data: JsonLd): string {
  return JSON.stringify(data).replace(/</g, '\\u003c');
}

/** The whole <script type="application/ld+json"> element, for {@html}. */
export function jsonLdScript(data: JsonLd): string {
  return '<script type="application/ld+json">' + serializeJsonLd(data) + '</' + 'script>';
}
