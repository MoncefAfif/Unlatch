import { REPO } from './assets.mjs'

const API = `https://api.github.com/repos/${REPO}`
const RELEASES = API + '/releases'
const README = '/contents/README.md'
const DOWNLOAD = `https://github.com/${REPO}/releases/download/`
const CDN = ['https://release-assets.githubusercontent.com', 'https://objects.githubusercontent.com']
const TAG = /^[A-Za-z0-9][A-Za-z0-9._+-]*$/
const validTag = tag => typeof tag === 'string' && TAG.test(tag) && !tag.includes('..')
const validSha = sha => typeof sha === 'string' && /^[a-f0-9]{40}$/.test(sha)

function encode(text) {
  const bytes = new TextEncoder().encode(text)
  let binary = ''
  for (let i = 0; i < bytes.length; i += 8192) {
    binary += String.fromCharCode(...bytes.subarray(i, i + 8192))
  }
  return btoa(binary)
}

function decode(content) {
  try {
    const base64 = content.replace(/[\r\n]/g, '')
    const binary = atob(base64)
    if (!binary || btoa(binary) !== base64) throw new Error()
    const bytes = Uint8Array.from(binary, c => c.charCodeAt(0))
    return new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes)
  } catch {
    throw new Error('Invalid GitHub README encoding')
  }
}

export function createGitHub(token, fetcher = fetch) {
  if (typeof token !== 'string' || !/^[!-~]+$/.test(token)) throw new Error('Invalid GitHub token')

  async function send(url, { authenticated = false, redirect = 'error', signal, body } = {}) {
    const headers = { 'User-Agent': 'Unlatch-release-verifier' }
    if (authenticated) {
      headers.Accept = 'application/vnd.github+json'
      headers.Authorization = 'Bearer ' + token
    }
    if (body) headers['Content-Type'] = 'application/json'
    try {
      return await fetcher(url, {
        method: body ? 'PUT' : 'GET', headers, redirect, body,
        signal: signal ?? AbortSignal.timeout(15000),
      })
    } catch {
      throw new Error('GitHub request failed')
    }
  }

  async function api(path, body) {
    const response = await send(API + path, { authenticated: true, body })
    if (response.status !== 200) {
      const status = Number.isInteger(response.status) ? response.status : 'unknown'
      throw new Error(`GitHub returned HTTP ${status}`)
    }
    if (body) return
    try {
      return await response.json()
    } catch {
      throw new Error('Invalid GitHub JSON')
    }
  }

  return {
    // Only the release metadata requests in assets.mjs may carry credentials.
    // It handles one manual redirect for each public binary or checksum.
    async fetch(url, { signal, method = 'GET' } = {}) {
      if (typeof url !== 'string' || method !== 'GET') throw new Error('Invalid release request')
      if (url.startsWith(RELEASES)) {
        const suffix = url.slice(RELEASES.length)
        if (!suffix || suffix === '/latest' || /^\/[1-9]\d*$/.test(suffix) ||
            /^\?per_page=100&page=[1-9]\d*$/.test(suffix) ||
            (suffix.startsWith('/tags/') && validTag(suffix.slice(6)))) {
          const response = await send(url, { authenticated: true, signal })
          if (response.status >= 300 && response.status < 400) throw new Error('GitHub API redirect refused')
          return response
        }
      }
      if (url.startsWith(DOWNLOAD)) {
        const [tag, name, ...rest] = url.slice(DOWNLOAD.length).split('/')
        if (validTag(tag) && !rest.length && ['Unlatch.exe', 'SHA256SUMS.txt'].includes(name)) {
          return send(url, { redirect: 'manual', signal })
        }
      }
      let target
      try {
        target = new URL(url)
      } catch {
        throw new Error('Invalid GitHub release URL')
      }
      if (target.protocol === 'https:' && CDN.includes(target.origin) &&
          !target.username && !target.password && target.href === url) {
        return send(url, { signal })
      }
      throw new Error('Unexpected GitHub release URL')
    },

    async assertPublic() {
      const repo = await api('')
      if (repo?.full_name !== REPO || repo.private !== false || repo.archived !== false ||
          repo.default_branch !== 'main' || repo.disabled ||
          (repo.visibility !== undefined && repo.visibility !== 'public')) {
        throw new Error('Expected public, active Unlatch repository on main')
      }
    },

    async read() {
      const doc = await api(README + '?ref=main')
      if (doc?.type !== 'file' || doc.path !== 'README.md' || doc.encoding !== 'base64' ||
          !validSha(doc.sha) || typeof doc.content !== 'string') {
        throw new Error('Invalid GitHub README')
      }
      return { text: decode(doc.content), sha: doc.sha }
    },

    async write(sha, text, tag) {
      if (!validSha(sha) || typeof text !== 'string' || !text.trim() || !validTag(tag)) {
        throw new Error('Invalid README update')
      }
      await api(README, JSON.stringify({
        branch: 'main', sha, content: encode(text),
        message: `Update VirusTotal report for Unlatch ${tag}`,
      }))
    },
  }
}
