import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import test from 'node:test'
import { REPO, latestRelease, listReleases, verifyAsset } from './assets.mjs'

const base = `https://github.com/${REPO}/releases`
const api = `https://api.github.com/repos/${REPO}/releases`
const since = '2026-12-27T21:43:24Z'
const program = Uint8Array.of(1, 2, 3, 4)
const hash = bytes => createHash('sha256').update(bytes).digest('hex')
const declaration = hash(program) + '  Unlatch.exe\r\n'
const release = {
  id: 1, tag_name: 'v0.4.1', html_url: base + '/tag/v0.4.1',
  draft: false, prerelease: false, published_at: since,
}

function fixture(text = declaration) {
  const files = new Map()
  function asset(name, bytes) {
    const url = `${base}/download/${release.tag_name}/${name}`
    files.set(url, bytes)
    return {
      name, browser_download_url: url, state: 'uploaded', size: bytes.length,
      digest: 'sha256:' + hash(bytes),
    }
  }
  const exe = asset('Unlatch.exe', program)
  const sums = asset('SHA256SUMS.txt', new TextEncoder().encode(text))
  const entry = { ...release, assets: [exe, sums] }
  const fetcher = async url => {
    assert.ok(files.has(url))
    return new Response(files.get(url))
  }
  return { entry, exe, sums, fetcher, files }
}

test('finds public releases across pages, including late-published drafts and previews', async () => {
  const preview = { ...release, id: 2, prerelease: true, tag_name: 'v0.5.0-rc.1',
    html_url: base + '/tag/v0.5.0-rc.1', published_at: '2026-12-28T00:00:00Z' }
  const pages = [
    [{ ...release, draft: true }, { ...release, published_at: null }, preview,
      { ...release, id: 3, published_at: '2026-12-26T21:43:24Z' }],
    [preview, release],
  ]
  let calls = 0
  const results = await listReleases(since, async (url, options) => {
    assert.equal(url, api + '?per_page=100&page=' + ++calls)
    assert.equal(options.redirect, 'error')
    const headers = calls === 1 ? { Link: '<https://other.invalid/>; rel="next"' } : {}
    return Response.json(pages[calls - 1], { headers })
  })
  assert.deepEqual(results, [preview, release])
  assert.equal(calls, 2)
})

test('latest release stays stable and API failures are visible', async () => {
  assert.deepEqual(await latestRelease(async url => {
    assert.equal(url, api + '/latest')
    return Response.json(release)
  }), release)
  await assert.rejects(latestRelease(async () => Response.json({ ...release, prerelease: true })), /stable/)
  await assert.rejects(listReleases(since, async () => new Response(null, { status: 403 })), /403/)
  await assert.rejects(listReleases('not a date', assert.fail), /cutoff/)
})

test('verifies GitHub metadata and SHA256SUMS.txt before returning the exact bytes', async () => {
  const { entry, fetcher } = fixture(declaration + hash(program) + '  ThirdPartyNotices.txt\n')
  assert.deepEqual(await verifyAsset(entry, fetcher), { hash: hash(program), size: 4, bytes: program })
})

test('only follows an HTTPS GitHub release asset redirect', async () => {
  const { entry, exe, fetcher } = fixture()
  const download = location => verifyAsset(entry, async (url, options) => {
    if (url === exe.browser_download_url) {
      assert.equal(options.redirect, 'manual')
      return Response.redirect(location)
    }
    if (url === location) {
      assert.equal(options.redirect, 'error')
      return new Response(program)
    }
    return fetcher(url)
  })
  assert.equal((await download('https://release-assets.githubusercontent.com/asset')).hash, hash(program))
  await assert.rejects(download('https://github.com.other.invalid/file'), /redirect/)
  await assert.rejects(download('http://release-assets.githubusercontent.com/file'), /redirect/)
})

test('rejects a draft, foreign release or invalid asset metadata before downloading', async () => {
  for (const corrupt of [
    ({ entry }) => { entry.draft = true },
    ({ entry }) => { entry.published_at = null },
    ({ entry }) => { entry.html_url = 'https://github.com/other/repo/releases/tag/v0.4.1' },
    ({ entry }) => { entry.tag_name = '../v0.4.1' },
    ({ entry }) => { entry.assets.pop() },
    ({ entry, exe }) => { entry.assets.push({ ...exe, name: 'unlatch.exe' }) },
    ({ entry, sums }) => { entry.assets.push(sums) },
    ({ exe }) => { exe.browser_download_url = exe.browser_download_url.replace('https:', 'http:') },
    ({ sums }) => { sums.state = 'new' },
    ({ exe }) => { exe.size = 32 * 1024 * 1024 + 1 },
    ({ sums }) => { delete sums.digest },
  ]) {
    const data = fixture()
    corrupt(data)
    await assert.rejects(verifyAsset(data.entry, assert.fail), /release/i)
  }
})

test('rejects malformed, missing, ambiguous and conflicting checksum declarations', async () => {
  for (const text of [
    'malformed\n' + declaration, declaration.replace('Unlatch.exe', 'Other.exe'),
    declaration.repeat(2), declaration + declaration.replace('Unlatch.exe', 'unlatch.exe'),
    declaration.replace(hash(program), '0'.repeat(64)),
  ]) {
    const { entry, fetcher } = fixture(text)
    await assert.rejects(verifyAsset(entry, fetcher), /checksum|SHA256SUMS/)
  }
})

test('rejects mismatched bytes, truncation and oversize for both downloads', async () => {
  for (const key of ['sums', 'exe']) {
    const data = fixture()
    const url = data[key].browser_download_url
    const original = data.files.get(url)
    for (const [bytes, reason] of [
      [original.slice(1), /Truncated/],
      [new Uint8Array(original.length + 1), /Oversized/],
      [new Uint8Array(original.length), /digest mismatch/],
    ]) {
      data.files.set(url, bytes)
      await assert.rejects(verifyAsset(data.entry, data.fetcher), reason)
    }
  }
})
