<script lang="ts">
  import { faq } from '#lib/faq.ts';
  import { faqPageJsonLd, jsonLdScript } from '#lib/jsonld.ts';

  // The visible answers and the FAQPage JSON-LD come from the same array, so
  // they cannot drift; scripts/check-jsonld.js checks it, and the built page.
  const structuredData = jsonLdScript(faqPageJsonLd(faq));
</script>

<svelte:head>
  {@html structuredData}
</svelte:head>

<section class="section prose centered">
  <h1>Frequently asked questions</h1>
  <p>
    Short answers, each drawn from the page it links to. The
    <a href="https://vixide.github.io/vix/faq.html">FAQ and troubleshooting</a>
    page in the documentation has more.
  </p>

  <div class="site-faq">
    {#each faq as item (item.id)}
      <h2 id={item.id} class="site-faq-question">{item.question}</h2>
      <p class="site-faq-answer">{item.answer}</p>
      <p class="site-faq-source small-print">Source: <a href={item.source.href}>{item.source.label}</a></p>
    {/each}
  </div>
</section>
