const BASE = 'https://www.virustotal.com/api/v3'
const CATEGORIES = [
  'malicious', 'suspicious', 'harmless', 'undetected',
  'timeout', 'confirmed-timeout', 'failure', 'type-unsupported',
]
const record = value => value !== null && typeof value === 'object' && !Array.isArray(value)

function checkHash(hash) {
  if (typeof hash !== 'string' || !/^[a-f0-9]{64}$/.test(hash)) throw new Error('Invalid SHA-256')
}

function checkId(id) {
  if (typeof id !== 'string' || !/^[A-Za-z0-9_-]{1,256}={0,2}$/.test(id)) {
    throw new Error('Invalid VirusTotal analysis ID')
  }
}

function summarize(data, hash) {
  const attrs = data.attributes
  if (data.type !== 'file' || data.id !== hash || !record(attrs) ||
      (attrs.sha256 !== undefined && attrs.sha256 !== hash)) {
    throw new Error('VirusTotal file identity mismatch')
  }
  const { last_analysis_date: date, last_analysis_stats: stats, last_analysis_results: results } = attrs
  if (date == null || date === 0 || (stats == null && results == null)) return null
  if (!Number.isSafeInteger(date) || date < 0 || date > 253402300799 ||
      !record(stats) || !record(results) || Object.keys(stats).some(key => !CATEGORIES.includes(key))) {
    throw new Error('Invalid VirusTotal report')
  }

  const counts = Object.fromEntries(CATEGORIES.map(key => [key, 0]))
  const vendors = []
  for (const [name, result] of Object.entries(results)) {
    const category = result?.category
    if (!CATEGORIES.includes(category) || !name.trim() || /[\x00-\x1f\x7f]/.test(name)) {
      throw new Error('Invalid VirusTotal engine result')
    }
    counts[category]++
    if (category === 'malicious' || category === 'suspicious') vendors.push(name)
  }
  for (const category of CATEGORIES) {
    const reported = Object.hasOwn(stats, category) ? stats[category] : 0
    if (reported !== counts[category]) throw new Error('Inconsistent VirusTotal counts')
  }
  // Unsupported engines, failures and timeouts did not return a verdict.
  const { malicious, suspicious, harmless, undetected } = counts
  const total = malicious + suspicious + harmless + undetected
  if (!total) return null
  return { hash, date, malicious, suspicious, total, vendors: vendors.sort() }
}

export function createVT(key, fetcher = fetch) {
  if (typeof key !== 'string' || !/^[!-~]+$/.test(key)) throw new Error('Invalid VirusTotal API key')

  async function request(path, method = 'GET', body) {
    let response
    try {
      response = await fetcher(BASE + path, {
        method,
        headers: { 'x-apikey': key, Accept: 'application/json' },
        redirect: 'error',
        signal: AbortSignal.timeout(60000),
        body,
      })
    } catch {
      // Avoid surfacing credentials, multipart data or server error details.
      throw new Error('VirusTotal request failed')
    }
    if (method === 'GET' && response.status === 404) return null
    if (response.status !== 200) {
      const status = Number.isInteger(response.status) ? response.status : 'unknown'
      throw new Error(`VirusTotal returned HTTP ${status}`)
    }
    let doc
    try {
      doc = await response.json()
    } catch {
      throw new Error('Invalid VirusTotal JSON')
    }
    if (!record(doc?.data)) throw new Error('Invalid VirusTotal response')
    return doc
  }

  async function startAnalysis(path, body) {
    const { data } = await request(path, 'POST', body)
    if (data.type !== 'analysis') throw new Error('Expected VirusTotal analysis')
    checkId(data.id)
    return data.id
  }

  return {
    async lookup(hash) {
      checkHash(hash)
      const doc = await request('/files/' + hash)
      return doc ? summarize(doc.data, hash) : null
    },

    async upload(bytes) {
      if (!(bytes instanceof Uint8Array) || !bytes.length || bytes.length > 32 * 1024 * 1024) {
        throw new Error('Expected a nonempty executable of at most 32 MiB')
      }
      const form = new FormData()
      form.append('file', new Blob([bytes], { type: 'application/octet-stream' }), 'Unlatch.exe')
      return startAnalysis('/files', form)
    },

    async reanalyze(hash) {
      checkHash(hash)
      return startAnalysis('/files/' + hash + '/analyse')
    },

    async poll(id, hash) {
      checkId(id)
      checkHash(hash)
      const doc = await request('/analyses/' + encodeURIComponent(id))
      if (!doc) return 'missing'
      const { data, meta } = doc
      const fileHash = meta?.file_info?.sha256
      if (data.type !== 'analysis' || data.id !== id || (fileHash !== undefined && fileHash !== hash)) {
        throw new Error('VirusTotal analysis identity mismatch')
      }
      switch (data.attributes?.status) {
        case 'queued':
        case 'in-progress': return 'pending'
        case 'completed': return 'complete'
        default: throw new Error('Invalid VirusTotal analysis status')
      }
    },
  }
}
