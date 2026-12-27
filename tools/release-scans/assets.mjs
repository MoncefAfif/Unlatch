export const REPO = 'MoncefAfif/Unlatch'

const API = `https://api.github.com/repos/${REPO}/releases`
const WEB = `https://github.com/${REPO}/releases`
const UA = 'Unlatch-release-verifier'
const MAX_BYTES = 32 * 1024 * 1024

async function github(path, fetcher) {
  const response = await fetcher(API + path, {
    headers: { 'User-Agent': UA, Accept: 'application/vnd.github+json' },
    redirect: 'error',
    signal: AbortSignal.timeout(15000),
  })
  if (response.status !== 200) throw new Error(`GitHub releases API returned ${response.status}`)
  return response
}

function checkRelease(release) {
  const tag = release?.tag_name
  if (typeof tag !== 'string' || !/^[a-zA-Z0-9][a-zA-Z0-9._+-]*$/.test(tag) ||
      tag.includes('..') || release.html_url !== `${WEB}/tag/${tag}` ||
      !Number.isSafeInteger(release.id) || release.id <= 0 ||
      release.draft !== false || typeof release.prerelease !== 'boolean' ||
      typeof release.published_at !== 'string' || !Number.isFinite(Date.parse(release.published_at))) {
    throw new Error('Invalid or unpublished Unlatch release')
  }
}

export async function listReleases(since, fetcher = fetch) {
  const cutoff = Date.parse(since)
  if (!Number.isFinite(cutoff)) throw new Error('Invalid release date cutoff')
  const releases = new Map()
  // Creation order and publication order can differ when a draft gets published later.
  for (let page = 1; ; page++) {
    const response = await github(`?per_page=100&page=${page}`, fetcher)
    const entries = await response.json()
    if (!Array.isArray(entries)) throw new Error('Invalid GitHub release list')
    for (const entry of entries) {
      if (entry.draft || !entry.published_at || Date.parse(entry.published_at) < cutoff) continue
      checkRelease(entry)
      releases.set(entry.id, entry)
    }
    const links = response.headers.get('link')
    if (!entries.length || (links ? !/rel="next"/.test(links) : entries.length < 100)) break
  }
  return [...releases.values()]
}

export async function latestRelease(fetcher = fetch) {
  const release = await (await github('/latest', fetcher)).json()
  checkRelease(release)
  if (release.prerelease) throw new Error('Expected the latest stable release')
  return release
}

function selectAsset(release, name) {
  const matches = release.assets.filter(a => a?.name?.toLowerCase() === name.toLowerCase())
  const asset = matches[0]
  if (matches.length !== 1 || asset.name !== name || asset.state !== 'uploaded' ||
      asset.browser_download_url !== `${WEB}/download/${release.tag_name}/${name}` ||
      !Number.isSafeInteger(asset.size) || asset.size <= 0 || asset.size > MAX_BYTES ||
      !/^sha256:[a-f0-9]{64}$/.test(asset.digest)) {
    throw new Error(`Missing, ambiguous or invalid release asset: ${name}`)
  }
  return asset
}

async function download(asset, fetcher) {
  const options = { headers: { 'User-Agent': UA }, redirect: 'manual', signal: AbortSignal.timeout(60000) }
  let response = await fetcher(asset.browser_download_url, options)
  // GitHub serves the bytes from a short-lived, signed release asset URL.
  if ([301, 302, 303, 307, 308].includes(response.status)) {
    const target = new URL(response.headers.get('location'))
    if (!['https://release-assets.githubusercontent.com', 'https://objects.githubusercontent.com'].includes(target.origin) ||
        target.username || target.password) throw new Error('Unexpected release asset redirect')
    response = await fetcher(target.href, { ...options, redirect: 'error' })
  }
  if (response.status !== 200 || !response.body) throw new Error(`Asset download returned ${response.status}`)
  const bytes = new Uint8Array(asset.size)
  let offset = 0
  for await (const chunk of response.body) {
    if (offset + chunk.length > bytes.length) throw new Error('Oversized release asset')
    bytes.set(chunk, offset)
    offset += chunk.length
  }
  if (offset !== bytes.length) throw new Error('Truncated release asset')
  const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes))
  const hash = Array.from(digest, byte => byte.toString(16).padStart(2, '0')).join('')
  if (asset.digest !== 'sha256:' + hash) throw new Error(`GitHub digest mismatch for ${asset.name}`)
  return { hash, size: bytes.length, bytes }
}

export async function verifyAsset(release, fetcher = fetch) {
  checkRelease(release)
  if (!Array.isArray(release.assets)) throw new Error('Missing release assets')
  const exe = selectAsset(release, 'Unlatch.exe')
  const sums = selectAsset(release, 'SHA256SUMS.txt')
  const checksum = await download(sums, fetcher)
  const text = new TextDecoder('utf-8', { fatal: true }).decode(checksum.bytes)
  let expected
  for (const line of text.split(/\r?\n/)) {
    if (!line) continue
    const match = /^([a-f0-9]{64}) [ *]([a-zA-Z0-9._+-]+)$/.exec(line)
    if (!match) throw new Error('Malformed SHA256SUMS.txt entry')
    if (match[2].toLowerCase() !== 'unlatch.exe') continue
    if (expected || match[2] !== exe.name) throw new Error('Ambiguous executable checksum')
    expected = match[1]
  }
  if (!expected || exe.digest !== 'sha256:' + expected) {
    throw new Error('Missing, ambiguous or incorrect Unlatch.exe checksum')
  }
  return download(exe, fetcher)
}
