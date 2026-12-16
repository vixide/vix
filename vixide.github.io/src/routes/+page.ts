import type { PageLoad } from './$types';
import { homeDescription } from '#lib/site.ts';

export const load: PageLoad = () => ({
  title: 'Vix — a keyboard-friendly terminal text editor and IDE',
  // Shared with the SoftwareApplication JSON-LD (src/lib/jsonld.ts).
  description: homeDescription
});
