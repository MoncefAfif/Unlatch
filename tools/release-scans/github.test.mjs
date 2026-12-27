import assert from 'node:assert/strict'
import test from 'node:test'
import { listReleases, REPO } from './assets.mjs'
import { createGitHub } from './github.mjs'

const api = `https://api.github.com/repos/${REPO}`
const download = `https://github.com/${REPO}/releases/download/v0.4.1/Unlatch.exe`
const sha = 'a'.repeat(40)
const repo = { full_name: REPO, private: false, archived: false, default_branch: 'main' }
const doc = { type: 'file', path: 'README.md', encoding: 'base64', sha, content: 'SGk=' }

test('only authenticates release metadata, never the executable or signed asset URL', async () => {
  const calls = []
  const client = createGitHub('example', async (url, options) => {
    calls.push([url, new Headers(options.headers).get('authorization'), options.redirect])
    return Response.json([])
  })
  const { fetch } = client
  const cdn = 'https://release-assets.githubusercontent.com/asset?sig=public'
  await listReleases('2026-12-01', fetch)
  await fetch(api + '/releases/latest', { redirect: 'follow' })
  await fetch(download, { headers: { Authorization: 'forbidden' } })
  await fetch(cdn, { redirect: 'follow' })
  assert.deepEqual(calls, [
    [api + '/releases?per_page=100&page=1', 'Bearer example', 'error'],
    [api + '/releases/latest', 'Bearer example', 'error'],
    [download, null, 'manual'],
    [cdn, null, 'error'],
  ])
})

test('rejects unrelated URLs, traversal and non-GET methods before any request', async () => {
  let calls = 0
  const { fetch } = createGitHub('example', async () => { calls++ })
  for (const url of [
    api + '/releases-evil', api + '/releases/../contents/README.md',
    api + '/releases/%2e%2e/private', api + '/releases/assets/1',
    api.replace('api.github.com', 'api.github.com.evil.test') + '/releases',
    download.replace('Unlatch.exe', 'private.txt'), download.replace('https:', 'http:'),
    'https://user@objects.githubusercontent.com/file', 'https://objects.githubusercontent.com.evil.test/file',
    'blob:https://objects.githubusercontent.com/file',
  ]) await assert.rejects(fetch(url), /URL/)
  await assert.rejects(fetch(api + '/releases', { method: 'POST' }), /request/)
  assert.equal(calls, 0)
  const client = createGitHub('example', async () => Response.redirect('https://other.invalid/'))
  await assert.rejects(client.fetch(api + '/releases/latest'), /redirect refused/)
})

test('checks the repository identity, publication status and branch', async () => {
  const check = changes => createGitHub('example', async url => {
    assert.equal(url, api)
    return Response.json({ ...repo, ...changes })
  }).assertPublic()
  await check({})
  for (const edit of [
    { full_name: 'another/repo' }, { archived: true }, { private: true }, { disabled: true },
    { default_branch: 'other' }, { visibility: 'internal' }, { private: undefined },
  ]) await assert.rejects(check(edit), /public/)
})

test('preserves wrapped base64, BOM, UTF-8 and line endings with a conditional README write', async () => {
  const original = '\uFEFF# Unlatch 🔓\r\n' + 'é · م · 掃描\r\n'.repeat(3000)
  const content = Buffer.from(original).toString('base64').match(/.{1,60}/g).join('\n')
  const calls = []
  const client = createGitHub('example', async (url, init) => {
    calls.push([url, init])
    return Response.json({ ...doc, content })
  })
  const { text, sha: readSha } = await client.read()
  assert.equal(text, original)
  assert.equal(readSha, sha)
  await client.write(readSha, text + '✓', 'v0.5.0-rc.1')
  assert.equal(calls.length, 2)
  assert.equal(calls[0][0], api + '/contents/README.md?ref=main')
  assert.equal(calls[1][0], api + '/contents/README.md')
  for (const [, init] of calls) {
    assert.equal(init.redirect, 'error')
    assert.equal(init.headers.Authorization, 'Bearer example')
  }
  const put = calls[1][1]
  assert.equal(put.method, 'PUT')
  assert.deepEqual(JSON.parse(put.body), {
    message: 'Update VirusTotal report for Unlatch v0.5.0-rc.1', branch: 'main', sha,
    content: Buffer.from(text + '✓').toString('base64'),
  })
})

test('refuses malformed or unsafe README inputs', async () => {
  for (const edit of [
    { type: 'symlink' }, { encoding: 'none' }, { path: 'other' }, { sha: '' },
    { content: '%%%' }, { content: '/w==' }, { content: '' },
  ]) {
    const client = createGitHub('example', async () => Response.json({ ...doc, ...edit }))
    await assert.rejects(client.read(), /README/)
  }
  const { write } = createGitHub('example', assert.fail)
  await assert.rejects(write('', 'content', 'v1'), /Invalid README/)
  await assert.rejects(write(sha, '', 'v1'), /Invalid README/)
  await assert.rejects(write(sha, 'content', 'v1\nCo-authored-by: stranger'), /Invalid README/)
  assert.throws(() => createGitHub('unsafe\ntoken'), /Invalid GitHub token/)
})

test('never retries a conflict or exposes credentials and response payloads in errors', async () => {
  let count = 0
  const client = createGitHub('example', async () => {
    count++
    return new Response('secret payload', { status: 409 })
  })
  await assert.rejects(client.write(sha, 'content', 'v1'), { message: 'GitHub returned HTTP 409' })
  assert.equal(count, 1)
  const failed = createGitHub('example', async () => { throw new Error('secret transport detail') })
  await assert.rejects(failed.read(), { message: 'GitHub request failed' })
  const malformed = createGitHub('example', async () => new Response('secret response'))
  await assert.rejects(malformed.read(), { message: 'Invalid GitHub JSON' })
})
