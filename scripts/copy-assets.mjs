// Copies the pinned xterm.js files and the app's own web files into web/dist.
// Run with: npm run build   (the Rust host serves web/dist via a virtual host name).
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const dist = join(root, 'web', 'dist');
rmSync(dist, { recursive: true, force: true });
mkdirSync(dist, { recursive: true });

const files = [
  ['node_modules/@xterm/xterm/lib/xterm.js', 'xterm.js'],
  ['node_modules/@xterm/xterm/css/xterm.css', 'xterm.css'],
  ['node_modules/@xterm/addon-fit/lib/addon-fit.js', 'addon-fit.js'],
  ['node_modules/@xterm/addon-serialize/lib/addon-serialize.js', 'addon-serialize.js'],
  ['node_modules/@xterm/addon-unicode11/lib/addon-unicode11.js', 'addon-unicode11.js'],
  ['node_modules/@xterm/addon-unicode-graphemes/lib/addon-unicode-graphemes.js', 'addon-unicode-graphemes.js'],
  ['web/index.html', 'index.html'],
  ['web/app.js', 'app.js'],
];
for (const [from, to] of files) {
  cpSync(join(root, from), join(dist, to));
  console.log('copied', to);
}

// Licence notices of the code that is embedded in the executable, taken from the installed packages themselves (MIT asks for the
// notice in every copy). Served as /notices.txt and available from the tray menu.
const pkgs = ['@xterm/xterm', '@xterm/addon-fit', '@xterm/addon-serialize', '@xterm/addon-unicode11', '@xterm/addon-unicode-graphemes'];
let notices = 'HUDshell embeds the following third-party code. Their licence notices follow.\n';
for (const name of pkgs) {
  const dir = join(root, 'node_modules', name);
  const pkg = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'));
  const lic = ['LICENSE', 'LICENSE.md', 'LICENSE.txt'].map((f) => join(dir, f)).find((f) => existsSync(f));
  let text;
  if (lic) text = readFileSync(lic, 'utf8').trim();
  else if (pkg.license === 'MIT' && name !== '@xterm/xterm') {
    // some addons ship no licence file of their own: they are part of the xterm.js repository, under its MIT licence (above)
    text = `License: ${pkg.license}. This package ships no licence file of its own; it is part of the xterm.js repository and is covered by the @xterm/xterm licence above.`;
  } else throw new Error(`no licence file in ${name} (license field: ${pkg.license})`);
  notices += `\n==== ${name} ${pkg.version} ====\n\n` + text + '\n';
}
// The Rust crates linked into the executable (normal dependencies, no build-time or proc-macro crates), from Cargo.lock via
// `cargo metadata`, with the MIT licence text each crate ships (all of them offer MIT).
const meta = JSON.parse(
  execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', 'x86_64-pc-windows-msvc'], {
    cwd: root,
    encoding: 'utf8',
    maxBuffer: 64 << 20,
  }),
);
const byId = new Map(meta.packages.map((p) => [p.id, p]));
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
const linked = new Set();
const walk = (id) => {
  for (const d of nodes.get(id).deps) {
    if (!d.dep_kinds.some((k) => k.kind === null)) continue; // normal dependencies only
    const p = byId.get(d.pkg);
    if (p.targets.some((t) => t.kind.includes('proc-macro'))) continue; // runs at build time, not in the exe
    if (!linked.has(d.pkg)) { linked.add(d.pkg); walk(d.pkg); }
  }
};
walk(meta.resolve.root);
const crates = [...linked].map((id) => byId.get(id)).sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));
notices += '\n\n######## Rust crates linked into hudshell.exe ########\n';
for (const p of crates) {
  const dir = dirname(p.manifest_path);
  const mit = ['LICENSE-MIT', 'license-mit', 'LICENSE-MIT.md', 'LICENSE'].map((f) => join(dir, f)).find((f) => existsSync(f));
  notices += `\n==== ${p.name} ${p.version} (${p.license}) ====\n\n`;
  if (mit) notices += readFileSync(mit, 'utf8').trim() + '\n';
  else if (/\bMIT\b/.test(p.license || '')) notices += `License: ${p.license}. The crate ships no licence file; see ${p.repository || 'its repository'}.\n`;
  else throw new Error(`crate ${p.name} has no MIT licence file (license: ${p.license})`);
}
notices += '\nThe WebView2 loader is linked from the Microsoft.Web.WebView2 SDK (through webview2-com-sys); its licence is the one published with that SDK package. The Rust standard library is MIT OR Apache-2.0.\n';
writeFileSync(join(dist, 'notices.txt'), notices);
console.log(`wrote notices.txt (${crates.length} Rust crates)`);
