'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const net = require('node:net');
const os = require('node:os');
const path = require('node:path');
const { describe, it } = require('node:test');
const { hide, createServer } = require('./sidecar');

describe('sidecar secret masking & Unix socket framing', () => {
  it('hide masks only the given run secret set', () => {
    const runA = new Set(['alpha-secret']);
    const runB = new Set(['beta-secret']);
    const body = 'alpha-secret and beta-secret';
    assert.equal(hide(runA, body), '(hidden) and beta-secret');
    assert.equal(hide(runB, body), 'alpha-secret and (hidden)');
    assert.equal(hide(new Set(['']), body), body);
  });

  it('reassembles split multi-byte UTF-8 chunks without corruption', async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'sidecar-test-'));
    const sock = path.join(dir, 's.sock');
    const srv = createServer(async req => ({ echo: req.text }));
    await new Promise(r => srv.listen(sock, () => { fs.chmodSync(sock, 0o600); r(); }));
    try {
      assert.equal(fs.statSync(sock).mode & 0o777, 0o600);
      const raw = Buffer.from(JSON.stringify({ text: 'café 🎉' }) + '\n', 'utf8');
      // Split right inside multi-byte UTF-8 sequences ('é' and '🎉').
      const reply = await new Promise((resolve, reject) => {
        const c = net.connect(sock, () => {
          let off = 0;
          const step = () => {
            if (off >= raw.length) return;
            c.write(raw.subarray(off, off + 2));
            off += 2;
            setTimeout(step, 2);
          };
          step();
        });
        const chunks = [];
        c.on('data', d => chunks.push(d));
        c.on('end', () => resolve(JSON.parse(Buffer.concat(chunks).toString('utf8'))));
        c.on('error', reject);
      });
      assert.equal(reply.echo, 'café 🎉');
    } finally {
      srv.close();
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  it('rejects requests exceeding maxBytes', async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'sidecar-cap-'));
    const sock = path.join(dir, 's.sock');
    const srv = createServer(async () => ({ ok: true }), 32);
    await new Promise(r => srv.listen(sock, r));
    try {
      const reply = await new Promise((resolve, reject) => {
        const c = net.connect(sock, () => c.write('{"text":"' + 'a'.repeat(64) + '"}\n'));
        const chunks = [];
        c.on('data', d => chunks.push(d));
        c.on('end', () => resolve(JSON.parse(Buffer.concat(chunks).toString('utf8'))));
        c.on('error', reject);
      });
      assert.equal(reply.error, 'request exceeds size limit');
    } finally {
      srv.close();
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });
});
