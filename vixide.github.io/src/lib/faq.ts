// The FAQ page's questions (src/routes/faq/+page.svelte). The page renders
// each answer as plain text and builds its FAQPage JSON-LD from this same
// array (src/lib/jsonld.ts), so what search engines read cannot drift from
// what visitors see; scripts/check-jsonld.js checks both, and the built HTML.
//
// Every answer states only what the main repo states, and links to the page
// it is drawn from. Plain text only: no markup, no email addresses.

import { currentRelease } from './site.ts';

/** One question, its answer, and the page the answer is drawn from. */
export type FaqItem = {
  /** The heading's id, for links to one question. */
  id: string;
  question: string;
  answer: string;
  source: { href: string; label: string };
};

const repo = 'https://github.com/vixide/vix';
const docs = 'https://vixide.github.io/vix/';

export const faq: FaqItem[] = [
  {
    id: 'what-is-vix',
    question: 'What is Vix?',
    answer:
      'Vix is a terminal text editor and IDE written in Rust. Save is Ctrl+S, find is Ctrl+F, and everything else is in a menu bar or the Ctrl+P command palette. Language servers, a debugger, Git, Org mode and a database workbench come built in, in one binary. Plugins, which are sandboxed Rhai scripts, are optional.',
    source: { href: `${repo}/blob/main/index.md`, label: 'the Vix README' }
  },
  {
    id: 'free-and-open-source',
    question: 'Is Vix free and open source?',
    answer:
      'Yes. Its source and documentation are licensed under any of Apache-2.0, BSD-3-Clause, MIT, GPL-2.0-only, GPL-3.0-only, OGL-UK-3.0 or CC-BY-SA-4.0, at your option, and every one of them permits commercial use. Each distributed binary declares the subset of the first five that its linked dependencies allow.',
    source: { href: `${repo}/blob/main/LICENSE.md`, label: 'LICENSE.md' }
  },
  {
    id: 'platforms',
    question: 'Which platforms does Vix run on?',
    answer:
      'The terminal editor runs in any terminal on macOS, Windows and Linux, over SSH and inside tmux. The experimental desktop GUIs run in a native window on macOS, Windows and Linux too.',
    source: { href: `${repo}/blob/main/index.md#tui--gui-capabilities`, label: 'TUI and GUI capabilities' }
  },
  {
    id: 'install',
    question: 'How do I install Vix?',
    answer:
      'With Homebrew or the installer script on macOS and Linux, PowerShell on Windows, npm or cargo on any platform, a .deb, .rpm or Arch package on Linux, or a prebuilt archive from a GitHub Release. The command is vix however you install it, and only building from source needs a Rust toolchain.',
    source: { href: '/install/', label: 'Install Vix' }
  },
  {
    id: 'keymaps',
    question: 'Do I have to learn modal editing? Does Vix have Vim or Emacs keys?',
    answer:
      'No modes by default: the default Apple keymap uses the Ctrl/Cmd shortcuts your other apps use, plus a menu bar. Vix ships fourteen keymaps, among them Vi, Emacs, Spacemacs, Helix, VS Code, IntelliJ, Eclipse, Sublime, Zed, Fresh and ttt, and one is active at a time; pick it from View → Keymap.',
    source: { href: `${docs}keymaps/index.html`, label: 'Keymaps' }
  },
  {
    id: 'lsp-debugger-git',
    question: 'Does Vix have language servers, a debugger and Git?',
    answer:
      'Yes, built in. The Language Server Protocol gives diagnostics, hover, completion, references, call hierarchy, rename and code actions; a DAP debugger has breakpoints, stepping, a call stack, variables, watches and a REPL; and Git has per-hunk staging, blame, branches, stash, an interactive commit graph and a merge-conflict resolver. There is a Jujutsu menu too.',
    source: { href: `${repo}/blob/main/index.md#features`, label: 'the Vix README' }
  },
  {
    id: 'languages',
    question: 'Which languages is the interface in?',
    answer:
      'The whole interface is translated into 15 languages: Arabic, Bengali, Chinese, English, French, German, Hindi, Irish, Japanese, Polish, Portuguese, Russian, Scottish Gaelic, Spanish and Welsh. English is the fallback for any text a language lacks.',
    source: { href: `${docs}internationalization/index.html`, label: 'Internationalization' }
  },
  {
    id: 'desktop-guis',
    question: 'Is there a desktop version?',
    answer:
      'Yes, experimentally. The same editor runs in a native window on macOS, Windows and Linux. Seven front ends, vix-gpui, vix-egui, vix-iced, vix-slint, vix-bui, vix-zgui and vix-gtk4, each have a Homebrew cask and build from source with cargo install; the vix-gtk4 cask is for Macs with Apple silicon only.',
    source: { href: `${repo}/blob/main/index.md#desktop-guis`, label: 'Desktop GUIs' }
  },
  {
    id: 'remote-editing',
    question: 'Can I edit files on another machine over SSH?',
    answer:
      'Yes. Run vix on the remote machine like any terminal program, or keep Vix local and open the remote folder with vix ssh://host/path or File → Open Remote…, and search, Git, language servers, the debugger, tasks and the terminal run on the remote host. Nothing needs to be installed there. Remote editing is experimental.',
    source: { href: `${docs}remote-editing/index.html`, label: 'Remote editing' }
  },
  {
    id: 'current-release',
    question: 'What is the current release, and where are the release notes?',
    answer:
      `The current release is ${currentRelease.version}, released on ${currentRelease.date}. The changelog lists the changes in every release, and those on main that are not released yet.`,
    source: { href: `${repo}/blob/main/CHANGELOG.md`, label: 'CHANGELOG.md' }
  },
  {
    id: 'security',
    question: 'How do I report a security vulnerability?',
    answer:
      'Privately, never in a public issue, discussion or pull request: open a private report from the Security tab of the GitHub repository, or email the maintainer as the security policy describes. Only the latest release gets fixes.',
    source: { href: `${repo}/blob/main/SECURITY.md`, label: 'SECURITY.md' }
  },
  {
    id: 'documentation',
    question: 'Where is the documentation?',
    answer:
      'At vixide.github.io/vix/: getting started, tutorials, guides for people coming from other editors, a page for each feature, and reference pages for every keymap, setting and action.',
    source: { href: docs, label: 'the Vix documentation' }
  }
];
