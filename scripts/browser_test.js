// Opens the setup website in a real browser: over HTTP, over HTTPS, with a
// certificate made by the program, and through the redirect. Submits the form
// with a wrong code. The expected answer is "Invalid setup code": it proves that the page loads and that the browser's own headers pass the
// Host and Origin checks. No Discord access, no real credentials.
//
// Usage: node scripts/browser_test.js path/to/westmarch
// Needs: playwright-core, openssl, and Chrome (or CHROMIUM_PATH).
const { spawn, execFileSync } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { chromium } = require('playwright-core');

const binary = process.argv[2];
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'westmarch-'));
const cert = path.join(dir, 'cert.pem');
const key = path.join(dir, 'key.pem');

// Start the website and wait until it prints its address and code.
function startServer(name, args) {
  const child = spawn(binary, ['--data-dir', path.join(dir, name), 'setup-web', ...args]);
  return new Promise((resolve, reject) => {
    let output = '';
    child.on('exit', (code) => reject(new Error(`Server stopped (${code}): ${output}`)));
    child.stderr.on('data', (data) => (output += data));
    child.stdout.on('data', (data) => {
      output += data;
      const url = output.match(/Einrichtung: (https?:\S+)\r?\n/);
      if (url) resolve({ child, url: url[1] });
    });
  });
}

async function check(browser, name, args, viaHttp = false) {
  const { child, url } = await startServer(name, args);
  try {
    // The test certificate is self-signed.
    const context = await browser.newContext({ ignoreHTTPSErrors: true });
    const page = await context.newPage();
    const loaded = await page.goto(viaHttp ? url.replace('https:', 'http:') : url);
    if (page.url() !== `${url}/`) throw new Error(`${name}: ended at ${page.url()}`);
    if (loaded.status() !== 200) throw new Error(`${name}: page returned ${loaded.status()}`);
    await page.fill('#code', 'wrong');
    await page.fill('#guild', '42');
    await page.fill('#token', 'synthetic');
    await page.fill('#pass', 'test-passphrase');
    await page.fill('#repeat', 'test-passphrase');
    const [answer] = await Promise.all([page.waitForNavigation(), page.click('button')]);
    if (answer.status() !== 401) throw new Error(`${name}: form returned ${answer.status()}`);
    console.log(`${name}: ok (${url})`);
  } finally {
    child.removeAllListeners('exit');
    child.kill();
  }
}

async function main() {
  execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1',
    '-keyout', key, '-out', cert, '-subj', '/CN=test',
    '-addext', 'subjectAltName=IP:127.0.0.1'], { stdio: 'ignore' });
  const executablePath = process.env.CHROMIUM_PATH;
  const browser = await chromium.launch({
    ...(executablePath ? { executablePath } : { channel: 'chrome' }),
    args: ['--no-proxy-server'],
  });
  try {
    await check(browser, 'http', []);
    await check(browser, 'https', ['--bind', '127.0.0.1', '--tls-cert', cert, '--tls-key', key]);
    await check(browser, 'lan', ['--lan', '--bind', '127.0.0.1']);
    await check(browser, 'redirect', ['--lan', '--bind', '127.0.0.1'], true);
  } finally {
    await browser.close();
  }
}

main()
  .catch((error) => { console.error(error); process.exitCode = 1; })
  .finally(() => fs.rmSync(dir, { recursive: true, force: true }));
