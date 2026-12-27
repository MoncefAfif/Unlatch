import test from 'node:test'
import assert from 'node:assert/strict'
import { createVT } from './vt.mjs'

const origin = 'https://www.virustotal.com/api/v3'
const key = 'mock-vt-key'
const hash = 'a'.repeat(64)
const id = 'job-123_x=='
const date = 1798408900
const reply = data => createVT(key, async () => Response.json(data))
const missing = createVT(key, async () => new Response(null, { status: 404 }))
const analysis = status => ({
  data: { id, type: 'analysis', attributes: { status } },
  meta: { file_info: { sha256: hash } },
})

function file() {
  return {
    data: {
      type: 'file', id: hash,
      attributes: {
        sha256: hash, last_analysis_date: date,
        last_analysis_stats: {
          malicious: 1, suspicious: 1, harmless: 1, undetected: 1,
          timeout: 1, 'confirmed-timeout': 1, failure: 1, 'type-unsupported': 1,
        },
        last_analysis_results: {
          Zulu: { category: 'malicious', engine_name: 'different spelling', result: 'demo' },
          Alpha: { category: 'suspicious' },
          Beta: { category: 'undetected' },
          Gamma: { category: 'harmless' },
          Delta: { category: 'timeout' },
          Epsilon: { category: 'confirmed-timeout' },
          Eta: { category: 'failure' },
          Theta: { category: 'type-unsupported' },
        },
      },
    },
  }
}

test('lookup binds the SHA-256, counts reporting engines and sorts flagged engine keys', async () => {
  const vt = createVT(key, async (url, options) => {
    assert.equal(url, origin + '/files/' + hash)
    assert.equal(options.headers['x-apikey'], key)
    assert.equal(options.method, 'GET')
    assert.equal(options.redirect, 'error')
    assert.equal(options.body, undefined)
    return Response.json(file())
  })
  assert.deepEqual(await vt.lookup(hash), {
    hash, date, malicious: 1, suspicious: 1, total: 4, vendors: ['Alpha', 'Zulu'],
  })
})

test('missing or unfinished reports never imply zero detections', async () => {
  assert.equal(await missing.lookup(hash), null)
  const doc = file()
  const attrs = doc.data.attributes
  delete attrs.last_analysis_date
  assert.equal(await reply(doc).lookup(hash), null)
  attrs.last_analysis_date = date
  attrs.last_analysis_results = { One: { category: 'timeout' } }
  attrs.last_analysis_stats = { timeout: 1 }
  assert.equal(await reply(doc).lookup(hash), null)
  attrs.last_analysis_results = { One: { category: 'undetected' } }
  attrs.last_analysis_stats = { undetected: 1 }
  assert.deepEqual(await reply(doc).lookup(hash), {
    hash, date, malicious: 0, suspicious: 0, total: 1, vendors: [],
  })
})

test('rejects mismatched file IDs and malformed or inconsistent reports', async () => {
  for (const mutate of [
    data => { data.id = 'b'.repeat(64) },
    data => { data.type = 'url' },
    (_, attrs) => { attrs.sha256 = 'b'.repeat(64) },
    (_, attrs) => { attrs.last_analysis_date = 1.5 },
    (_, attrs) => { delete attrs.last_analysis_results },
    (_, attrs) => { attrs.last_analysis_results.Zulu.category = 'unexpected' },
    (_, attrs) => { attrs.last_analysis_stats.suspicious = 0 },
    (_, attrs) => { attrs.last_analysis_stats['type-unsupported'] = -1 },
    (_, attrs) => { attrs.last_analysis_stats.timeout = '1' },
    (_, attrs) => { attrs.last_analysis_stats.other = 1 },
    (_, attrs) => { delete attrs.last_analysis_stats.undetected },
  ]) {
    const doc = file()
    mutate(doc.data, doc.data.attributes)
    await assert.rejects(reply(doc).lookup(hash), /VirusTotal/)
  }
})

test('upload sends just the supplied bytes as Unlatch.exe in one multipart part', async () => {
  const bytes = Uint8Array.of(1, 2, 3, 4).subarray(1, 3)
  let calls = 0
  const vt = createVT(key, async (url, options) => {
    calls++
    assert.equal(url, origin + '/files')
    assert.equal(options.method, 'POST')
    assert.equal(options.redirect, 'error')
    assert.equal(options.headers['x-apikey'], key)
    assert.equal(options.headers['Content-Type'], undefined)
    assert.ok(options.body instanceof FormData)
    assert.deepEqual([...options.body.keys()], ['file'])
    const part = options.body.get('file')
    assert.equal(part.name, 'Unlatch.exe')
    assert.deepEqual(new Uint8Array(await part.arrayBuffer()), bytes)
    return Response.json({ data: { type: 'analysis', id } })
  })
  assert.equal(await vt.upload(bytes), id)
  for (const invalid of [null, [], new Uint8Array(), new Uint8Array(32 * 1024 * 1024 + 1)]) {
    await assert.rejects(vt.upload(invalid), /32 MiB/)
  }
  assert.equal(calls, 1)
  await assert.rejects(missing.upload(bytes), /404/)
  await assert.rejects(reply({ data: { type: 'analysis', id: '../other' } }).upload(bytes), /ID/)
})

test('reanalyze requests a fresh scan by SHA-256 without re-uploading the file', async () => {
  let calls = 0
  const vt = createVT(key, async (url, options) => {
    calls++
    assert.equal(url, origin + '/files/' + hash + '/analyse')
    assert.equal(options.method, 'POST')
    assert.equal(options.headers['x-apikey'], key)
    assert.equal(options.redirect, 'error')
    assert.equal(options.body, undefined)
    return Response.json({ data: { type: 'analysis', id } })
  })
  assert.equal(await vt.reanalyze(hash), id)
  await assert.rejects(vt.reanalyze('../other'), /SHA-256/)
  assert.equal(calls, 1)
  await assert.rejects(missing.reanalyze(hash), /404/)
  await assert.rejects(reply({ data: { type: 'analysis', id: '../bad' } }).reanalyze(hash), /ID/)
})

test('poll distinguishes completed, pending and missing analyses and validates identity', async () => {
  assert.equal(await missing.poll(id, hash), 'missing')
  for (const status of ['queued', 'in-progress']) {
    assert.equal(await reply(analysis(status)).poll(id, hash), 'pending')
  }
  const doc = analysis('completed')
  const vt = createVT(key, async (url, options) => {
    assert.equal(url, origin + '/analyses/job-123_x%3D%3D')
    assert.equal(options.method, 'GET')
    assert.equal(options.redirect, 'error')
    assert.equal(options.headers['x-apikey'], key)
    return Response.json(doc)
  })
  assert.equal(await vt.poll(id, hash), 'complete')
  assert.equal(await reply({ data: doc.data }).poll(id, hash), 'complete')
  await assert.rejects(vt.poll(id, 'b'.repeat(64)), /identity/)
  await assert.rejects(reply(doc).poll('another-id', hash), /identity/)
  await assert.rejects(reply(analysis('unknown')).poll(id, hash), /status/)
})

test('rejects invalid routes and keys, and never reflects HTTP errors, JSON or secrets', async () => {
  assert.throws(() => createVT('', assert.fail), /API key/)
  assert.throws(() => createVT('bad\nkey', assert.fail), /API key/)
  const vt = createVT(key, assert.fail)
  await assert.rejects(vt.lookup('../other'), /SHA-256/)
  await assert.rejects(vt.poll('../other', hash), /ID/)
  await assert.rejects(vt.poll(id, ''), /SHA-256/)
  for (const fetcher of [
    async () => { throw new Error(key) },
    async () => new Response(key),
    async () => Response.json({ message: key }),
    async () => new Response(key, { status: 302 }),
    async () => new Response(key, { status: 429 }),
  ]) {
    await assert.rejects(createVT(key, fetcher).lookup(hash), error => {
      assert.match(error.message, /VirusTotal/)
      assert.doesNotMatch(error.message, /mock-vt-key/)
      assert.equal(error.cause, undefined)
      return true
    })
  }
})
